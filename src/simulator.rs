//! A pretend mouse for `--simulate` and the tests. It answers packets like the real one, so
//! everything above the USB connection runs for real.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::device::{self, Result};
use crate::protocol::{self as p, Report};
use crate::watcher::News;

/// What the mouse has stored.
#[derive(Clone, PartialEq, Eq)]
pub struct Memory {
    pub dpi: Vec<u8>,
    pub polling: Vec<u8>,
    pub power: Vec<u8>,
    pub debounce: Vec<u8>,
    pub light: Vec<u8>,
    pub buttons: Vec<u8>,
    pub wheel: Vec<u8>,
}

impl Memory {
    fn factory() -> Self {
        let dpi = p::Dpi { presets: vec![400, 800, 1600, 3200], active: 2 };
        Self {
            dpi: dpi.encode()[1..].into(),
            polling: vec![0],
            power: p::Power::default().encode()[1..].into(),
            debounce: p::Debounce::default().encode()[1..].into(),
            light: vec![],
            buttons: vec![],
            wheel: vec![],
        }
    }
}

pub struct Hardware {
    pub current: Memory,
    pub saved: Memory,
    pub battery: u8,
    pub asleep: bool,
    /// Ignore this many settings, as if the link was down.
    pub lose: u32,
    /// Late replies that arrive before the next answer.
    pub late: Vec<Vec<u8>>,
    pub reconnects: u32,
    /// So that trying things out doesn't touch the real settings.
    pub config: Config,
    away_until: Option<Instant>,
    events: Vec<Report>,
    upload: [u8; 92],
}

pub type Shared = Arc<Mutex<Hardware>>;

/// How long a reconnect takes.
const AWAY: Duration = Duration::from_millis(60);

fn report(bytes: &[u8]) -> Report {
    let mut report = [0; p::REPORT];
    report[..bytes.len()].copy_from_slice(bytes);
    report
}

impl Hardware {
    pub fn shared() -> Shared {
        let memory = Memory::factory();
        Arc::new(Mutex::new(Self {
            current: memory.clone(),
            saved: memory,
            battery: 72,
            asleep: false,
            lose: 0,
            late: vec![],
            reconnects: 0,
            config: Config::default(),
            away_until: None,
            events: vec![],
            upload: [0; 92],
        }))
    }

    fn up(&mut self) -> bool {
        if self.away_until.is_some_and(|back| Instant::now() >= back) {
            self.away_until = None;
            self.events.push(report(&[0x28, 1]));
            self.events.push(report(&[0x16, self.current.dpi[1]]));
        }
        !self.asleep && self.away_until.is_none()
    }

    fn reconnect(&mut self) {
        self.reconnects += 1;
        self.away_until = Some(Instant::now() + AWAY);
        self.events.push(report(&[0x28, 0]));
    }

    fn answer(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        let up = self.up();
        match packet {
            p::ASK_LINK => return Some(vec![if up { 4 } else { 1 }]),
            p::ASK_RECEIVER_FIRMWARE => return Some(vec![1, 4]),
            _ if !up => return None,
            p::ASK_BATTERY => return Some(vec![self.battery]),
            p::ASK_FIRMWARE => return Some(vec![1, 4]),
            p::ASK_DPI => return Some(self.current.dpi.clone()),
            p::ASK_POLLING if self.current.power[0] == 1 => return Some(vec![3]), // 125 Hz
            p::ASK_POLLING => return Some(self.current.polling.clone()),
            p::ASK_POWER => return Some(self.current.power.clone()),
            p::ASK_DEBOUNCE => return Some(self.current.debounce.clone()),
            _ => {}
        }
        if self.lose > 0 {
            self.lose -= 1;
            return None;
        }
        let value = packet[1..].to_vec();
        match packet[0] {
            0x20 => self.current.dpi = value,
            0x1e => self.current.debounce = value,
            0x19 => self.current.buttons = value,
            0x1a => self.current.wheel = value,
            0x03 => {
                let (start, length) = (usize::from(packet[2]), usize::from(packet[4]));
                self.upload[start..start + length].copy_from_slice(&packet[6..]);
            }
            0x05 => self.current.light = self.upload.into(),
            0x09 => self.saved = self.current.clone(),
            0x17 => {
                self.current.polling = value;
                self.reconnect();
            }
            0x2b => {
                self.current.power = value;
                // The real link holds for another second, long enough for a polling rate.
                if packet[1] == 1 {
                    self.reconnect();
                }
            }
            0x1b => {
                self.current = Memory::factory();
                self.reconnect();
            }
            _ => {}
        }
        None
    }
}

pub(crate) fn locked(hardware: &Shared) -> MutexGuard<'_, Hardware> {
    hardware.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct Link {
    hardware: Shared,
    replies: VecDeque<Report>,
    seen: usize,
}

impl Link {
    pub fn new(hardware: Shared) -> Self {
        let seen = locked(&hardware).events.len();
        Self { hardware, replies: VecDeque::new(), seen }
    }
}

impl device::Link for Link {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        let mut hardware = locked(&self.hardware);
        if let Some(answer) = hardware.answer(packet) {
            let late = std::mem::take(&mut hardware.late);
            self.replies.extend(late.iter().chain([&answer]).map(|bytes| report(bytes)));
        }
        Ok(())
    }

    fn reply(&mut self, timeout: Duration) -> Result<Option<Report>> {
        let reply = self.replies.pop_front();
        if reply.is_none() {
            sleep(timeout.min(Duration::from_millis(2))); // it answers at once or never
        }
        Ok(reply)
    }

    fn event(&mut self, timeout: Duration) -> Result<Option<Report>> {
        let end = Instant::now() + timeout;
        loop {
            let mut hardware = locked(&self.hardware);
            hardware.up();
            if let Some(event) = hardware.events.get(self.seen).copied() {
                self.seen += 1;
                return Ok(Some(event));
            }
            drop(hardware);
            if Instant::now() >= end {
                return Ok(None);
            }
            sleep(Duration::from_millis(5));
        }
    }
}

/// Passes on the pretend mouse's events, and its rate as if it was always moving.
pub fn watch(hardware: &Shared, measuring: Option<&AtomicBool>, mut tell: impl FnMut(News) -> bool) {
    let mut open = tell(News::Receiver(Ok(())));
    let mut seen = 0;
    while open {
        sleep(Duration::from_millis(200));
        let mut mouse = locked(hardware);
        let up = mouse.up();
        let events = mouse.events[seen..].to_vec();
        seen += events.len();
        let rate = if mouse.current.power[0] == 1 { 3 } else { mouse.current.polling[0] };
        drop(mouse);
        open = events.iter().filter_map(p::decode_event).all(|event| tell(News::Mouse(event)));
        if up && measuring.is_some_and(|m| m.load(Ordering::Relaxed)) {
            open = open && tell(News::Rate(Some(p::POLLING[usize::from(rate)])));
        }
    }
}

static SHARED: OnceLock<Shared> = OnceLock::new();

/// From here on, this process uses a pretend mouse.
pub fn simulate() {
    let _ = SHARED.set(Hardware::shared());
}

pub fn shared() -> Option<Shared> {
    SHARED.get().cloned()
}

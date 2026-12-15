//! Talking to the mouse through its 2.4 GHz receiver (/dev/hidraw*).

use std::fmt;
use std::fs;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{FlockOperation, Mode, OFlags};
use rustix::io::Errno;

use crate::battery;
use crate::protocol::{self as p, Event, Invalid, Packet, Report};
use crate::simulator;

/// USB interfaces of the receiver.
pub const MOVEMENT: u8 = 0;
pub const EVENTS: u8 = 2;
pub const COMMANDS: u8 = 3;

/// Between packets, as SteelSeries GG does.
const PACE: Duration = Duration::from_millis(30);
const REPLY: Duration = Duration::from_millis(400);
/// How long to wait for a sleeping mouse.
const WAKE: Duration = Duration::from_secs(6);
/// Normally 0.5 to 5 seconds; over 25 were seen once.
const RELINK: Duration = Duration::from_secs(60);
/// A setting that drops the link does so within 1.2 seconds.
const DROP: Duration = Duration::from_millis(1500);
/// The link can come up and drop again two or three times before it stays.
const SETTLE: Duration = Duration::from_secs(4);

/// Something the user can act on. The text says what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NoReceiver,
    Bluetooth,
    NoAccess,
    Asleep,
    Refused,
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Error::NoReceiver => "The USB receiver isn't plugged in.",
            Error::Bluetooth => {
                "The mouse is connected over Bluetooth, which has no settings. Plug in the USB \
                 receiver and set the switch under the mouse to 2.4 GHz."
            }
            Error::NoAccess => "You don't have access to the mouse yet. Run: fieldmouse allow-access",
            Error::Asleep => "The mouse is asleep or switched off. Move it and try again.",
            Error::Refused => "The mouse didn't accept the change. Keep it moving and try again.",
            Error::Other(text) => text,
        })
    }
}

impl std::error::Error for Error {}

impl From<Invalid> for Error {
    fn from(error: Invalid) -> Self {
        Error::Other(error.0)
    }
}

// ---- finding and opening the receiver

/// /dev/hidrawN of one interface of the receiver.
fn find(interface: u8) -> Option<PathBuf> {
    let id = format!("HID_ID=0003:{:08X}:{:08X}", p::VENDOR, p::PRODUCT);
    let matches = |node: &Path| -> Option<()> {
        let device = fs::canonicalize(node.join("device")).ok()?;
        let uevent = fs::read_to_string(device.join("uevent")).ok()?;
        let number = fs::read_to_string(device.parent()?.join("bInterfaceNumber")).ok()?;
        let number = u8::from_str_radix(number.trim(), 16).ok()?;
        (uevent.contains(&id) && number == interface).then_some(())
    };
    let nodes = fs::read_dir("/sys/class/hidraw").ok()?.flatten();
    let node = nodes.map(|entry| entry.path()).find(|node| matches(node).is_some())?;
    Some(Path::new("/dev").join(node.file_name()?))
}

/// The same mouse, connected over Bluetooth.
fn bluetooth() -> bool {
    let id = format!("0005:0111:{:04X}", p::PRODUCT);
    let devices = fs::read_dir("/sys/bus/hid/devices").into_iter().flatten().flatten();
    devices.into_iter().any(|entry| entry.file_name().to_string_lossy().to_uppercase().starts_with(&id))
}

pub fn open_interface(interface: u8, access: OFlags) -> Result<OwnedFd> {
    let missing = || if bluetooth() { Error::Bluetooth } else { Error::NoReceiver };
    let path = find(interface).ok_or_else(missing)?;
    rustix::fs::open(path, access | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).map_err(|error| {
        match error {
            Errno::ACCESS | Errno::PERM => Error::NoAccess,
            _ => missing(),
        }
    })
}

/// Wait until one of the files has something to read. No timeout waits forever.
pub fn wait(files: &[BorrowedFd], timeout: Option<Duration>) -> Vec<bool> {
    let mut polled: Vec<PollFd> =
        files.iter().map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN)).collect();
    let timeout = timeout.map(|t| Timespec { tv_sec: t.as_secs() as _, tv_nsec: t.subsec_nanos() as _ });
    // An interrupted wait looks like a timeout; every caller simply waits again.
    let _ = poll(&mut polled, timeout.as_ref());
    polled.iter().map(|fd| !fd.revents().is_empty()).collect()
}

/// One report, or None if there is none. An error means that the receiver is gone.
pub fn read(file: &OwnedFd) -> Result<Option<Report>> {
    let mut report = [0; p::REPORT];
    match rustix::io::read(file, &mut report[..]) {
        Ok(0) => Err(Error::NoReceiver),
        Ok(_) => Ok(Some(report)),
        Err(Errno::AGAIN | Errno::INTR) => Ok(None),
        Err(_) => Err(Error::NoReceiver),
    }
}

// ---- the link

/// Raw reports to and from the receiver. The simulator has its own.
pub trait Link: Send {
    fn send(&mut self, packet: &[u8]) -> Result<()>;
    fn reply(&mut self, timeout: Duration) -> Result<Option<Report>>;
    fn event(&mut self, timeout: Duration) -> Result<Option<Report>>;
}

/// Replies don't say which request they answer, and every open file sees all of them. The lock keeps
/// the window, the command line and the tray from reading each other's replies.
struct Receiver {
    commands: OwnedFd,
    events: OwnedFd,
    _lock: OwnedFd,
}

impl Receiver {
    fn open() -> Result<Self> {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let lock_error = |error: Errno| Error::Other(format!("Can't lock the mouse: {error}."));
        let flags = OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC;
        let lock = rustix::fs::open(folder.join("fieldmouse.lock"), flags, Mode::RUSR | Mode::WUSR)
            .map_err(lock_error)?;
        rustix::fs::flock(&lock, FlockOperation::LockExclusive).map_err(lock_error)?;
        Ok(Self {
            commands: open_interface(COMMANDS, OFlags::RDWR)?,
            events: open_interface(EVENTS, OFlags::RDONLY)?,
            _lock: lock,
        })
    }

    fn receive(file: &OwnedFd, timeout: Duration) -> Result<Option<Report>> {
        use std::os::fd::AsFd;
        if wait(&[file.as_fd()], Some(timeout))[0] { read(file) } else { Ok(None) }
    }
}

impl Link for Receiver {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        let mut report = [0; p::REPORT + 1]; // report ID 0 comes first
        report[1..=packet.len()].copy_from_slice(packet);
        rustix::io::write(&self.commands, &report).map_err(|_| Error::NoReceiver)?;
        sleep(PACE);
        Ok(())
    }

    fn reply(&mut self, timeout: Duration) -> Result<Option<Report>> {
        Self::receive(&self.commands, timeout)
    }

    fn event(&mut self, timeout: Duration) -> Result<Option<Report>> {
        Self::receive(&self.events, timeout)
    }
}

// ---- the mouse

/// What the mouse reports about itself. It can't report its light and its buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The level to show, see battery.rs.
    pub battery: u8,
    /// The mouse's own last measurement.
    pub battery_now: u8,
    pub dpi: p::Dpi,
    pub polling: u16,
    pub power: p::Power,
    pub debounce: p::Debounce,
    pub firmware: String,
    pub receiver_firmware: String,
}

/// Every change is read back where the mouse allows it. `save` keeps it after switching off.
pub struct Mouse {
    link: Box<dyn Link>,
    /// Where the battery readings are kept.
    readings: Option<PathBuf>,
}

impl Mouse {
    /// Waits until no other Fieldmouse process is using the mouse.
    pub fn open() -> Result<Self> {
        Ok(match simulator::shared() {
            Some(hardware) => Self::with(simulator::Link::new(hardware)),
            None => Self { readings: Some(battery::file()), ..Self::with(Receiver::open()?) },
        })
    }

    pub fn with(link: impl Link + 'static) -> Self {
        Self { link: Box::new(link), readings: None }
    }

    /// The decoded reply to a request. Late replies to earlier requests are skipped.
    pub fn ask<T>(&mut self, request: &[u8], decode: impl Fn(&Report) -> Option<T>) -> Result<T> {
        for _ in 0..3 {
            while self.link.reply(Duration::ZERO)?.is_some() {}
            self.link.send(request)?;
            let end = Instant::now() + REPLY;
            while let Some(left) = end.checked_duration_since(Instant::now()) {
                if let Some(value) = self.link.reply(left)?.as_ref().and_then(&decode) {
                    return Ok(value);
                }
            }
        }
        Err(Error::Asleep)
    }

    pub fn linked(&mut self) -> Result<bool> {
        self.ask(p::ASK_LINK, p::decode_link)
    }

    fn wait_linked(&mut self) -> Result<()> {
        let end = Instant::now() + WAKE;
        while !self.linked()? {
            if Instant::now() > end {
                return Err(Error::Asleep);
            }
            sleep(Duration::from_millis(150));
        }
        Ok(())
    }

    fn battery(&mut self) -> Result<u8> {
        self.ask(p::ASK_BATTERY, p::decode_battery)
    }

    pub fn dpi(&mut self) -> Result<p::Dpi> {
        self.ask(p::ASK_DPI, p::Dpi::decode)
    }

    pub fn polling(&mut self) -> Result<u16> {
        self.ask(p::ASK_POLLING, p::decode_polling)
    }

    pub fn power(&mut self) -> Result<p::Power> {
        self.ask(p::ASK_POWER, p::Power::decode)
    }

    pub fn state(&mut self) -> Result<State> {
        if !self.linked()? {
            return Err(Error::Asleep);
        }
        let battery = self.battery()?;
        Ok(State {
            battery: self.readings.as_deref().map_or(battery, |file| battery::settle(file, battery)),
            battery_now: battery,
            dpi: self.dpi()?,
            polling: self.polling()?,
            power: self.power()?,
            debounce: self.ask(p::ASK_DEBOUNCE, p::Debounce::decode)?,
            firmware: self.ask(p::ASK_FIRMWARE, p::decode_firmware)?,
            receiver_firmware: self.ask(p::ASK_RECEIVER_FIRMWARE, p::decode_firmware)?,
        })
    }

    /// Send settings that make the mouse reconnect, and return as soon as it is back.
    fn relink(&mut self, packets: &[Packet]) -> Result<()> {
        while self.link.event(Duration::ZERO)?.is_some() {}
        for packet in packets {
            self.link.send(packet)?;
        }
        let end = Instant::now() + RELINK;
        let mut check = Instant::now() + DROP;
        while Instant::now() < end {
            match self.link.event(check.saturating_duration_since(Instant::now()))? {
                Some(report) => match p::decode_event(&report) {
                    // It reports its DPI preset once it is back for good.
                    Some(Event::Dpi(_)) => return Ok(()),
                    Some(Event::Link(_)) => check = Instant::now() + SETTLE,
                    _ => {}
                },
                None if Instant::now() < check => {}
                // It never dropped, or the event was missed.
                None if self.linked()? => return Ok(()),
                None => check = Instant::now() + Duration::from_secs(1),
            }
        }
        Err(Error::Asleep)
    }

    /// Send, then read back. Packets sent while the link is down are lost, so try again.
    fn change(
        &mut self,
        packets: &[Packet],
        relinks: bool,
        done: impl Fn(&mut Self) -> Result<bool>,
    ) -> Result<()> {
        // Reconnecting takes seconds and battery, so don't do it for nothing.
        if relinks {
            self.wait_linked()?;
            if done(self) == Ok(true) {
                return Ok(());
            }
        }
        for _ in 0..3 {
            self.wait_linked()?;
            if relinks {
                self.relink(packets)?;
                self.wait_linked()?;
            } else {
                for packet in packets {
                    self.link.send(packet)?;
                }
            }
            match done(self) {
                Ok(true) => return Ok(()),
                Ok(false) | Err(Error::Asleep) => {}
                Err(error) => return Err(error),
            }
        }
        Err(Error::Refused)
    }

    pub fn set_dpi(&mut self, dpi: &p::Dpi) -> Result<()> {
        dpi.check()?;
        self.change(&[dpi.encode()], false, |mouse| Ok(mouse.dpi()? == *dpi))
    }

    pub fn set_polling(&mut self, hz: u16) -> Result<()> {
        p::check_polling(hz)?;
        self.change(&[p::encode_polling(hz)], true, |mouse| Ok(mouse.polling()? == hz))
    }

    /// `polling` is the rate to use unless this turns High Efficiency Mode on.
    pub fn set_power(&mut self, power: &p::Power, polling: u16) -> Result<()> {
        power.check()?;
        p::check_polling(polling)?;
        let mut packets = vec![power.encode()];
        if !power.high_efficiency {
            // A polling rate right behind it makes the mouse reconnect in 0.5 s instead of 6 s.
            packets.push(p::encode_polling(polling));
        }
        self.change(&packets, true, |mouse| {
            Ok(mouse.power()? == *power && (power.high_efficiency || mouse.polling()? == polling))
        })
    }

    pub fn set_debounce(&mut self, debounce: &p::Debounce) -> Result<()> {
        debounce.check()?;
        self.change(&[debounce.encode()], false, |mouse| {
            Ok(mouse.ask(p::ASK_DEBOUNCE, p::Debounce::decode)? == *debounce)
        })
    }

    pub fn set_light(&mut self, light: &p::Light) -> Result<()> {
        light.check()?;
        self.change(&light.encode(), false, Self::linked)
    }

    pub fn set_buttons(&mut self, buttons: &p::Buttons) -> Result<()> {
        self.change(&buttons.encode(), false, Self::linked)
    }

    /// Everything in one go, with a single reconnect at the end.
    pub fn apply(&mut self, settings: &p::Settings) -> Result<()> {
        settings.check()?;
        self.set_dpi(&settings.dpi)?;
        self.set_debounce(&settings.debounce)?;
        self.set_buttons(&settings.buttons)?;
        self.set_light(&settings.light)?;
        self.set_power(&settings.power, settings.polling)
    }

    /// Store everything in the mouse. An answer right after it shows that the link was up.
    pub fn save(&mut self) -> Result<()> {
        self.change(&[p::SAVE.into()], false, |mouse| mouse.battery().map(|_| true))
    }

    pub fn factory_reset(&mut self) -> Result<()> {
        self.wait_linked()?;
        self.relink(&[p::FACTORY_RESET.into()])?;
        self.save()
    }

    // ---- the receiver

    /// Accept a mouse that is switched on while this runs. True if one connected.
    pub fn pair(&mut self, timeout: Duration) -> Result<bool> {
        self.link.send(p::PAIR)?;
        let end = Instant::now() + timeout;
        // A mouse that was connected all along doesn't count. Three times in a row means that it stays.
        let (mut missing, mut streak) = (false, 0);
        while Instant::now() < end && streak < 3 {
            sleep(Duration::from_millis(300));
            let linked = self.linked().unwrap_or(false);
            missing |= !linked;
            streak = if linked && missing { streak + 1 } else { 0 };
        }
        self.link.send(p::STOP_PAIRING)?;
        Ok(streak == 3)
    }

    /// Like replugging it.
    pub fn restart_receiver(&mut self) -> Result<()> {
        self.link.send(p::RESTART_RECEIVER)
    }
}

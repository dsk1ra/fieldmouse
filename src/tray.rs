//! The tray icon: a small mouse that empties with its battery, and a warning when it runs low.
//! It sleeps until the mouse reports something.

use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use fieldmouse::change::Change;
use fieldmouse::config::Config;
use fieldmouse::device::{Error, Mouse, Result, State};
use fieldmouse::protocol::Event;
use fieldmouse::watcher::{News, watch};
use fieldmouse::{APP_ID, simulator, startup};
use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem, SubMenu};
use zbus::zvariant::Value;

const LOW: u8 = 15;
const CRITICAL: u8 = 5;
/// The same battery can read 10 points higher after a rest. Only a level this far above the limit means a
/// new one.
const RISE: u8 = 20;
/// In case a report was missed.
const REFRESH: Duration = Duration::from_secs(15 * 60);

/// Decides when to warn, once for each limit.
#[derive(Default)]
struct Warnings {
    /// The lowest limit already warned about.
    given: Option<u8>,
}

impl Warnings {
    fn check(&mut self, level: u8) -> bool {
        if self.given.is_some_and(|limit| level >= limit + RISE) {
            self.given = None;
        }
        let limit = [CRITICAL, LOW].into_iter().find(|limit| level <= *limit);
        let new = limit.is_some_and(|limit| self.given.is_none_or(|given| limit < given));
        if new {
            self.given = limit;
        }
        new
    }
}

enum Message {
    News(News),
    Change(Change),
}

struct Tray {
    state: std::result::Result<State, Error>,
    /// The last level, shown in grey while the mouse sleeps.
    battery: Option<u8>,
    profiles: Vec<String>,
    sender: mpsc::Sender<Message>,
}

fn open_window() {
    let mut command = Command::new(startup::program("fieldmouse-app"));
    if simulator::shared().is_some() {
        command.arg("--simulate");
    }
    if let Ok(mut window) = command.spawn() {
        std::thread::spawn(move || window.wait());
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        "Fieldmouse".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [22, 32, 48].map(|size| draw(size, self.battery, self.state.is_ok())).into()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let description = match &self.state {
            Ok(state) => {
                format!("Battery {}%\n{} DPI, {} Hz", state.battery, state.dpi.current(), state.polling)
            }
            Err(Error::Asleep) => match self.battery {
                Some(level) => format!("Asleep, battery {level}%"),
                None => "Asleep".into(),
            },
            Err(error) => error.to_string(),
        };
        ksni::ToolTip { title: "Rival 3 Wireless".into(), description, ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        open_window();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let label = match (&self.state, self.battery) {
            (Ok(state), _) => format!("Battery {}%, {} DPI", state.battery, state.dpi.current()),
            (Err(Error::Asleep), Some(level)) => format!("Asleep, battery {level}%"),
            (Err(Error::Asleep), None) => "Asleep".into(),
            (Err(_), _) => "Not connected".into(),
        };
        let efficiency = self.state.as_ref().is_ok_and(|state| state.power.high_efficiency);
        let profiles = self.profiles.iter().map(|name| {
            let wanted = name.clone();
            StandardItem {
                label: name.replace('_', "__"),
                activate: Box::new(move |tray: &mut Self| {
                    if let Some(settings) = Config::load().ok().and_then(|mut c| c.profiles.remove(&wanted)) {
                        let _ = tray.sender.send(Message::Change(Change::Everything(Box::new(settings))));
                    }
                }),
                ..Default::default()
            }
            .into()
        });
        vec![
            StandardItem { label, enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
            CheckmarkItem {
                label: "High Efficiency Mode".into(),
                enabled: self.state.is_ok(),
                checked: efficiency,
                activate: Box::new(move |tray: &mut Self| {
                    let _ = tray.sender.send(Message::Change(Change::HighEfficiency(!efficiency)));
                }),
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: "Apply profile".into(),
                enabled: self.state.is_ok() && !self.profiles.is_empty(),
                submenu: profiles.collect(),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Open Fieldmouse".into(),
                activate: Box::new(|_: &mut Self| open_window()),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_: &mut Self| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// A mouse seen from above, filled up to the battery level. Light with a dark edge, so that it can be
/// seen on light and dark panels.
fn draw(size: i32, battery: Option<u8>, awake: bool) -> ksni::Icon {
    const SAMPLES: i32 = 4;
    let unit = f64::from(size) / 22.0;
    let (middle, half_width, half_height) = (f64::from(size) / 2.0, 6.5 * unit, 9.5 * unit);
    let fill_top = middle + half_height - 2.0 * half_height * f64::from(battery.unwrap_or(0)) / 100.0;
    let color = match battery {
        _ if !awake => [170.0; 3],
        Some(level) if level <= CRITICAL => [237.0, 51.0, 59.0],
        Some(level) if level <= LOW => [255.0, 120.0, 0.0],
        _ => [255.0; 3],
    };
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut alpha, mut sum) = (0.0, [0.0; 3]);
            for sample in 0..SAMPLES * SAMPLES {
                let at =
                    |pixel: i32, part: i32| f64::from(pixel) + (f64::from(part) + 0.5) / f64::from(SAMPLES);
                let (px, py) = (at(x, sample % SAMPLES), at(y, sample / SAMPLES));
                let (dx, dy) = ((px - middle).abs(), (py - middle).abs());
                // A rounded shape between an ellipse and a rectangle.
                let inside = |grow: f64| {
                    (dx / (half_width + grow)).powf(2.8) + (dy / (half_height + grow)).powf(2.8) <= 1.0
                };
                let wheel = dx < 0.9 * unit && (py - middle + 4.0 * unit).abs() < 2.4 * unit;
                let (a, rgb) = match () {
                    () if !inside(unit) => continue,
                    () if !inside(0.0) || wheel => (0.85, [36.0, 31.0, 49.0]),
                    () if py >= fill_top => (1.0, color),
                    () => (0.6, [110.0, 106.0, 118.0]),
                };
                alpha += a;
                for (total, part) in sum.iter_mut().zip(rgb) {
                    *total += part * a;
                }
            }
            data.push((alpha / f64::from(SAMPLES * SAMPLES) * 255.0) as u8);
            data.extend(sum.map(|total| if alpha > 0.0 { (total / alpha) as u8 } else { 0 }));
        }
    }
    ksni::Icon { width: size, height: size, data }
}

fn notify(title: &str, text: &str, urgent: bool) {
    let send = || -> zbus::Result<()> {
        let hints = HashMap::from([
            ("urgency", Value::U8(if urgent { 2 } else { 1 })),
            ("desktop-entry", Value::from(APP_ID)),
        ]);
        zbus::blocking::Connection::session()?.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &("Fieldmouse", 0u32, "battery-caution-symbolic", title, text, Vec::<&str>::new(), hints, -1i32),
        )?;
        Ok(())
    };
    if let Err(error) = send() {
        eprintln!("fieldmouse: can't show a notification: {error}");
    }
}

pub fn run() -> Result<()> {
    let lock =
        startup::lock_tray().map_err(|error| Error::Other(format!("Can't start the tray: {error}.")))?;
    let Some(_lock) = lock else {
        return Err(Error::Other("The tray icon is already running.".into()));
    };
    let (sender, receiver) = mpsc::channel();
    let tray = Tray { state: Err(Error::Asleep), battery: None, profiles: vec![], sender: sender.clone() };
    let handle = tray
        .assume_sni_available(true) // also wait for a panel that starts later
        .spawn()
        .map_err(|error| Error::Other(format!("Can't show a tray icon: {error}.")))?;
    watch(None, move |news| sender.send(Message::News(news)).is_ok());
    let mut warnings = Warnings::default();
    loop {
        match receiver.recv_timeout(REFRESH) {
            Ok(Message::News(News::Mouse(Event::Link(false)))) => {
                // Settings make it reconnect within seconds. Only then is it asleep.
                if let Ok(Message::Change(change)) = receiver.recv_timeout(Duration::from_secs(8)) {
                    apply(change);
                }
            }
            Ok(Message::Change(change)) => apply(change),
            Ok(Message::News(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        let state = Mouse::open().and_then(|mut mouse| mouse.state());
        let profiles = Config::load().map(|config| config.profiles.into_keys().collect()).unwrap_or_default();
        if let Some(level) =
            state.as_ref().ok().map(|state| state.battery).filter(|level| warnings.check(*level))
        {
            let text = format!("{level}% left. Replace the battery soon.");
            notify("Mouse battery low", &text, level <= CRITICAL);
        }
        let open = handle.update(|tray| {
            tray.battery = state.as_ref().map(|state| state.battery).ok().or(tray.battery);
            tray.state = state;
            tray.profiles = profiles;
        });
        if open.is_none() {
            return Ok(());
        }
    }
}

fn apply(change: Change) {
    if let Err(error) = Mouse::open().and_then(|mut mouse| change.apply(&mut mouse)) {
        notify("The mouse settings didn't change", &error.to_string(), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_once_for_each_limit() {
        let mut warnings = Warnings::default();
        let warned: Vec<u8> = [40, 16, 15, 12, 22, 14, 5, 4, 13, 5, 26, 15, 80, 15, 3]
            .into_iter()
            .filter(|l| warnings.check(*l))
            .collect();
        // 22 after 12 is only a different measurement; 26 after 5 and 80 after 15 are a new battery.
        assert_eq!(warned, [15, 5, 15, 15, 3]);
    }

    #[test]
    fn draws_the_level() {
        let white = |level| {
            let icon = draw(48, Some(level), true);
            assert_eq!(icon.data.len(), 48 * 48 * 4);
            icon.data.chunks(4).filter(|pixel| *pixel == [255, 255, 255, 255]).count()
        };
        assert!(white(100) > white(50) && white(50) > white(20));
        assert!(draw(22, None, false).data.iter().any(|byte| *byte > 0));
    }
}

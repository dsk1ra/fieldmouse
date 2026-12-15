//! Changing settings, with everything that belongs to it: what else has to be sent, saving in the
//! mouse, and remembering what the mouse can't report. The command line and the window both use this.

use crate::config::Config;
use crate::device::{Error, Mouse, Result, State};
use crate::protocol::{Buttons, Debounce, Dpi, Light, Power, Settings};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Dpi(Dpi),
    Polling(u16),
    HighEfficiency(bool),
    SmartLight(bool),
    SleepMinutes(u16),
    Debounce(Debounce),
    Light(Light),
    Buttons(Buttons),
    Everything(Box<Settings>),
    FactoryReset,
}

impl Change {
    pub fn apply(self, mouse: &mut Mouse) -> Result<()> {
        match &self {
            Change::Dpi(dpi) => mouse.set_dpi(dpi)?,
            Change::Debounce(debounce) => mouse.set_debounce(debounce)?,
            Change::Light(light) => mouse.set_light(light)?,
            Change::Buttons(buttons) => mouse.set_buttons(buttons)?,
            Change::Everything(settings) => mouse.apply(settings)?,
            Change::FactoryReset => mouse.factory_reset()?,
            Change::Polling(hz) => {
                if mouse.power()?.high_efficiency {
                    return Err(Error::Other(
                        "High Efficiency Mode holds the polling rate at 125 Hz. Turn it off first.".into(),
                    ));
                }
                mouse.set_polling(*hz)?;
            }
            Change::HighEfficiency(on) => Self::set_power(mouse, |power| power.high_efficiency = *on)?,
            Change::SmartLight(on) => {
                Self::set_power(mouse, |power| power.smart_light = if *on { 100 } else { 0 })?
            }
            Change::SleepMinutes(minutes) => {
                Self::set_power(mouse, |power| power.sleep = minutes.saturating_mul(60))?
            }
        }
        if self != Change::FactoryReset {
            mouse.save()?;
        }
        self.remember()
    }

    fn set_power(mouse: &mut Mouse, edit: impl FnOnce(&mut Power)) -> Result<()> {
        let before = mouse.power()?;
        let mut power = before;
        edit(&mut power);
        // In High Efficiency Mode the mouse always reports 125 Hz, so note the real rate before.
        let polling = if before.high_efficiency {
            Config::load()?.polling.unwrap_or(1000)
        } else {
            let polling = mouse.polling()?;
            if power.high_efficiency {
                Config::update(|config| config.polling = Some(polling))?;
            }
            polling
        };
        mouse.set_power(&power, polling)
    }

    fn remember(self) -> Result<()> {
        match self {
            Change::Light(light) => Config::update(|config| config.light = Some(light)),
            Change::Buttons(buttons) => Config::update(|config| config.buttons = Some(buttons)),
            Change::Everything(settings) => Config::update(|config| {
                config.light = Some(settings.light);
                config.buttons = Some(settings.buttons);
                config.polling = Some(settings.polling);
            }),
            Change::FactoryReset => Config::update(|config| {
                config.light = None;
                config.buttons = Some(Buttons::default());
                config.polling = None;
            }),
            _ => Ok(()),
        }
    }
}

/// The mouse's settings as a profile, completed with what this computer remembers.
pub fn snapshot(state: &State, config: &Config) -> Settings {
    Settings {
        dpi: state.dpi.clone(),
        polling: if state.power.high_efficiency { config.polling.unwrap_or(1000) } else { state.polling },
        power: state.power,
        debounce: state.debounce,
        light: config.light.clone().unwrap_or_default(),
        buttons: config.buttons.clone().unwrap_or_default(),
    }
}

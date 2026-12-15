//! fieldmouse, the command line and the tray.

#[cfg(feature = "tray")]
mod tray;

use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use fieldmouse::change::{Change, snapshot};
use fieldmouse::config::Config;
use fieldmouse::device::{Error, Mouse, Result, State};
use fieldmouse::protocol::{
    self as p, BUTTONS, Buttons, Debounce, Dpi, Effect, Event, Invalid, Light, Settings,
};
use fieldmouse::watcher::{News, watch};
use fieldmouse::{simulator, startup};

const HELP: &str = "\
Settings for the SteelSeries Rival 3 Wireless.

Usage: fieldmouse [--simulate] COMMAND

  status [--json | --waybar]        everything the mouse reports (the default)
  battery                           battery level in percent
  app                               open the window
  tray [on|off]                     tray icon and low battery warning, now or at every login
  allow-access                      let your account open the mouse (asks for the password)

  dpi 400,800,1600 [--active 2]     set 1 to 5 presets, 100 to 18000
  dpi --active 3                    switch to a preset
  polling 1000                      125, 250, 500 or 1000 Hz
  debounce 6 20                     press and release, 1 to 50 ms
  light steady red                  also: breathe, shift, reactive, off, rainbow
        [--seconds 5]               one cycle of breathe or shift
        [--flash white --fade 500]  reactive: color of a click, and ms to fade
  button [back media:mute]          show the buttons, or set one
  button reset                      back to the normal buttons
  high-efficiency on|off            125 Hz and no light, for the longest battery life
  smart-light on|off                turn the light off while the mouse moves
  sleep 5                           sleep after 1 to 20 minutes

  profile                           list the profiles
  profile save|apply|delete NAME
  profile export NAME [FILE]
  profile import NAME [FILE]

  measure                           measure the real report rate
  events                            print what the mouse does until Ctrl+C
  pair                              connect a mouse to this receiver
  restart-receiver                  like replugging it
  factory-reset --yes               erase all settings on the mouse

Colors are names (red, orange, yellow, green, cyan, blue, purple, pink, white) or
#rrggbb. Changes are saved in the mouse. --simulate uses a pretend mouse.
";

/// Like println!, but ends quietly when nobody reads the output any more, as in `fieldmouse events | head -1`.
macro_rules! out {
    ($($text:tt)*) => {
        if writeln!(std::io::stdout(), $($text)*).is_err() {
            std::process::exit(0);
        }
    };
}

fn usage<T>(text: &str) -> Result<T> {
    Err(Error::Other(format!("{text}\nRun fieldmouse --help for all commands.")))
}

/// Takes `--name value` out of the arguments.
fn option<T: FromStr>(args: &mut Vec<String>, name: &str) -> Result<Option<T>> {
    let Some(at) = args.iter().position(|arg| arg == name) else { return Ok(None) };
    args.remove(at);
    if at == args.len() {
        return usage(&format!("{name} needs a value."));
    }
    let value = args.remove(at);
    value.parse().map(Some).or_else(|_| usage(&format!("{value:?} isn't a valid value for {name}.")))
}

/// Takes `--name` out of the arguments.
fn flag(args: &mut Vec<String>, name: &str) -> bool {
    let at = args.iter().position(|arg| arg == name);
    at.map(|at| args.remove(at)).is_some()
}

fn number<T: FromStr>(text: &str) -> Result<T> {
    text.parse().or_else(|_| usage(&format!("{text:?} isn't a number this command can use.")))
}

fn on_off(text: &str) -> Result<bool> {
    match text {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => usage(&format!("Use on or off, not {text:?}.")),
    }
}

fn change(change: Change) -> Result<()> {
    change.apply(&mut Mouse::open()?)
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if flag(&mut args, "--simulate") {
        simulator::simulate();
    }
    if flag(&mut args, "--help") || flag(&mut args, "-h") {
        out!("{}", HELP.trim_end());
        return ExitCode::SUCCESS;
    }
    if flag(&mut args, "--version") {
        out!("fieldmouse {}", fieldmouse::VERSION);
        return ExitCode::SUCCESS;
    }
    let command = if args.is_empty() { "status".into() } else { args.remove(0) };
    match run(&command, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fieldmouse: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: &str, mut args: Vec<String>) -> Result<()> {
    if command == "status" {
        let (json, waybar) = (flag(&mut args, "--json"), flag(&mut args, "--waybar"));
        if !args.is_empty() {
            return usage("status only takes --json or --waybar.");
        }
        return status(json, waybar);
    }
    if command == "dpi" {
        return dpi(args);
    }
    if command == "light" {
        return light(args);
    }
    if command == "factory-reset" {
        if !flag(&mut args, "--yes") {
            return usage("This erases all settings on the mouse. Add --yes to do it.");
        }
        return change(Change::FactoryReset);
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match (command, &words[..]) {
        ("battery", []) => {
            out!("{}", Mouse::open()?.state()?.battery);
            Ok(())
        }
        ("app", []) => open_app(),
        #[cfg(feature = "tray")]
        ("tray", []) => tray::run(),
        ("tray", [value]) => startup::enable_tray(on_off(value)?),
        ("polling", [hz]) => change(Change::Polling(number(hz)?)),
        ("debounce", [press, release]) => {
            change(Change::Debounce(Debounce { press: number(press)?, release: number(release)? }))
        }
        ("high-efficiency", [value]) => change(Change::HighEfficiency(on_off(value)?)),
        ("smart-light", [value]) => change(Change::SmartLight(on_off(value)?)),
        ("sleep", [minutes]) => {
            let minutes = number(minutes)?;
            if !p::SLEEP_MINUTES.contains(&minutes) {
                return usage("The mouse can sleep after 1 to 20 minutes.");
            }
            change(Change::SleepMinutes(minutes))
        }
        ("button", _) => button(&words),
        ("profile", _) => profile(&words),
        ("measure", []) => measure(),
        ("events", []) => events(),
        ("allow-access", []) => startup::allow_access(),
        ("pair", []) => pair(),
        ("restart-receiver", []) => Mouse::open()?.restart_receiver(),
        _ => usage(&format!("Unknown command: {}", [&[command], &words[..]].concat().join(" "))),
    }
}

// ---- reading

fn connection(result: &Result<State>) -> &'static str {
    match result {
        Ok(_) => "connected",
        Err(Error::Asleep) => "asleep",
        Err(Error::Bluetooth) => "bluetooth",
        Err(Error::NoReceiver) => "no-receiver",
        Err(Error::NoAccess) => "no-access",
        Err(_) => "error",
    }
}

fn status(json: bool, waybar: bool) -> Result<()> {
    let result = Mouse::open().and_then(|mut mouse| mouse.state());
    let config = Config::load()?;
    if waybar {
        let value = match &result {
            Ok(state) => serde_json::json!({
                "text": format!("{}%", state.battery),
                "tooltip": format!("Rival 3 Wireless\n{} DPI, {} Hz", state.dpi.current(), state.polling),
                "class": if state.battery <= 15 { "low" } else { "connected" },
                "percentage": state.battery,
            }),
            Err(error) => serde_json::json!({
                "text": "", "tooltip": error.to_string(), "class": connection(&result),
            }),
        };
        out!("{value}");
        return Ok(());
    }
    if json {
        let mut value = serde_json::json!({
            "connection": connection(&result),
            "light": config.light,
            "buttons": config.buttons,
            "profiles": config.profiles.keys().collect::<Vec<_>>(),
        });
        match &result {
            Ok(state) => {
                value["battery"] = state.battery.into();
                value["battery_now"] = state.battery_now.into();
                value["dpi"] = serde_json::json!(state.dpi);
                value["polling"] = state.polling.into();
                value["power"] = serde_json::json!(state.power);
                value["debounce"] = serde_json::json!(state.debounce);
                value["firmware"] =
                    serde_json::json!({ "mouse": state.firmware, "receiver": state.receiver_firmware });
            }
            Err(error) => value["error"] = error.to_string().into(),
        }
        out!("{value:#}");
        return Ok(());
    }
    let state = result?;
    let battery = match state.battery_now {
        now if now == state.battery => format!("{now}%"),
        now => format!("{}%, reads {now}% under load", state.battery),
    };
    let presets: Vec<String> = state.dpi.presets.iter().map(u16::to_string).collect();
    let on = |value: bool| if value { "on" } else { "off" };
    let light = match &config.light {
        _ if state.power.high_efficiency => "off, because of High Efficiency Mode".into(),
        Some(light) => describe(light) + ", as last set here",
        None => "unknown, not set from this computer yet".into(),
    };
    for (name, value) in [
        ("Battery", battery),
        ("DPI", format!("{}, preset {} of {}", state.dpi.current(), state.dpi.active, presets.join(", "))),
        ("Polling rate", format!("{} Hz", state.polling)),
        ("Debounce", format!("{} ms press, {} ms release", state.debounce.press, state.debounce.release)),
        ("High Efficiency", on(state.power.high_efficiency).into()),
        ("Smart light", on(state.power.smart_light > 0).into()),
        ("Sleeps after", format!("{} min", state.power.sleep / 60)),
        ("Wheel light", light),
        ("Firmware", format!("{}, receiver {}", state.firmware, state.receiver_firmware)),
    ] {
        out!("{name:<16} {value}");
    }
    Ok(())
}

fn describe(light: &Light) -> String {
    let name = Effect::ALL.iter().find(|(effect, _)| *effect == light.effect).unwrap().1;
    let colors = light.colors.iter().take(light.effect.colors()).map(|color| format!(" {color}"));
    [name.to_string()].into_iter().chain(colors).collect()
}

fn measure() -> Result<()> {
    let (sender, receiver) = mpsc::channel();
    watch(Some(Arc::new(AtomicBool::new(true))), move |news| sender.send(news).is_ok());
    eprintln!("Move the mouse in quick circles for 5 seconds...");
    let mut best = None;
    let end = Instant::now() + Duration::from_secs(6);
    while let Ok(news) = receiver.recv_timeout(end.saturating_duration_since(Instant::now())) {
        match news {
            News::Receiver(Err(error)) => return Err(error),
            News::Rate(rate) => best = best.max(rate),
            _ => {}
        }
    }
    match best {
        Some(hz) => out!("{hz} Hz"),
        None => return Err(Error::Other("The mouse didn't move enough to measure it.".into())),
    }
    Ok(())
}

fn events() -> Result<()> {
    let (sender, receiver) = mpsc::channel();
    watch(None, move |news| sender.send(news).is_ok());
    for news in receiver {
        out!(
            "{}",
            match news {
                News::Receiver(Ok(())) => "receiver ready".into(),
                News::Receiver(Err(error)) => format!("receiver unavailable: {error}"),
                News::Mouse(Event::Link(up)) => format!("link {}", if up { "up" } else { "down" }),
                News::Mouse(Event::Dpi(preset)) => format!("dpi preset {preset}"),
                News::Mouse(Event::Battery(level)) => format!("battery about {level}%"),
                News::Rate(_) => continue,
            }
        );
    }
    Ok(())
}

// ---- changing

fn dpi(mut args: Vec<String>) -> Result<()> {
    let active: Option<u8> = option(&mut args, "--active")?;
    let mut mouse = Mouse::open()?;
    let dpi = match (&args[..], active) {
        ([list], _) => {
            let presets = list.split(',').map(|dpi| number(dpi.trim())).collect::<Result<_>>()?;
            Dpi { presets, active: active.unwrap_or(1) }
        }
        ([], Some(active)) => {
            if !mouse.linked()? {
                return Err(Error::Asleep);
            }
            Dpi { active, ..mouse.dpi()? }
        }
        _ => return usage("Write the presets like 400,800,1600."),
    };
    dpi.check()?;
    Change::Dpi(dpi).apply(&mut mouse)
}

fn light(mut args: Vec<String>) -> Result<()> {
    let mut light = Light { colors: vec![], ..Light::default() };
    light.seconds = option(&mut args, "--seconds")?.unwrap_or(light.seconds);
    light.fade = option(&mut args, "--fade")?.unwrap_or(light.fade);
    if let Some(flash) = option::<String>(&mut args, "--flash")? {
        light.flash = flash.parse()?;
    }
    let Some(name) = args.first() else { return usage("Name an effect, like: light steady red") };
    if name == "rainbow" && args.len() == 1 {
        light.effect = Effect::Shift;
        light.colors = p::RAINBOW.into();
    } else {
        let Some((effect, _)) = Effect::ALL.iter().find(|(_, effect)| effect == name) else {
            return usage(&format!(
                "Unknown effect {name:?}. Use steady, breathe, shift, reactive, rainbow or off."
            ));
        };
        light.effect = *effect;
        light.colors =
            args[1..].iter().map(|color| color.parse()).collect::<std::result::Result<_, Invalid>>()?;
    }
    light.check()?;
    let mut mouse = Mouse::open()?;
    Change::Light(light).apply(&mut mouse)?;
    if mouse.power()?.high_efficiency {
        eprintln!(
            "Saved, but High Efficiency Mode keeps the light off. Turn it off with: fieldmouse high-efficiency off"
        );
    }
    Ok(())
}

fn button(words: &[&str]) -> Result<()> {
    let buttons = Config::load()?.buttons.unwrap_or_default();
    match words {
        [] => {
            out!("As last set from this computer (the mouse can't report them):");
            for (index, (name, ..)) in BUTTONS.iter().enumerate() {
                out!("{name:<12} {}", buttons.get(index).as_str());
            }
            Ok(())
        }
        ["reset"] => change(Change::Buttons(Buttons::default())),
        [name, action] => change(Change::Buttons(buttons.with(Buttons::index(name)?, action.parse()?)?)),
        _ => usage("Name a button and what it should do, like: button back media:mute"),
    }
}

fn profile(words: &[&str]) -> Result<()> {
    let mut config = Config::load()?;
    let mut find = |name: &str| {
        config
            .profiles
            .remove(name)
            .ok_or_else(|| Error::Other(format!("There is no profile named {name:?}.")))
    };
    let store = |name: &str, settings: Settings| {
        if name.trim().is_empty() {
            return usage("The profile needs a name.");
        }
        Config::update(|config| drop(config.profiles.insert(name.into(), settings)))
    };
    let file_error = |error: std::io::Error| Error::Other(error.to_string());
    match words {
        [] => {
            for name in config.profiles.keys() {
                out!("{name}");
            }
            Ok(())
        }
        ["save", name] => {
            let state = Mouse::open()?.state()?;
            store(name, snapshot(&state, &config))
        }
        ["apply", name] => change(Change::Everything(Box::new(find(name)?))),
        ["delete", name] => {
            find(name)?;
            Config::update(|config| drop(config.profiles.remove(*name)))
        }
        ["export", name] => {
            out!("{}", find(name)?.to_json().trim_end());
            Ok(())
        }
        ["export", name, file] => fs::write(file, find(name)?.to_json()).map_err(file_error),
        ["import", name, rest @ ..] if rest.len() <= 1 => {
            let text = match rest {
                [file] => fs::read_to_string(file).map_err(file_error)?,
                _ if std::io::stdin().is_terminal() => return usage("Name the file to import."),
                _ => {
                    let mut text = String::new();
                    std::io::stdin().read_to_string(&mut text).map_err(file_error)?;
                    text
                }
            };
            store(name, Settings::from_json(&text)?)
        }
        _ => usage("Use profile save, apply, delete, export or import with a name."),
    }
}

fn pair() -> Result<()> {
    eprintln!("Switch the mouse off, hold its DPI button and switch it to 2.4 GHz within 20 seconds...");
    if Mouse::open()?.pair(Duration::from_secs(20))? {
        out!("Connected.");
        return Ok(());
    }
    Err(Error::Other("No mouse connected.".into()))
}

fn open_app() -> Result<()> {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(startup::program("fieldmouse-app"));
    if simulator::shared().is_some() {
        command.arg("--simulate");
    }
    Err(Error::Other(format!("Can't open the window: {}", command.exec())))
}

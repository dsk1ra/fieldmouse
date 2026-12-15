//! The real code against the pretend mouse.

use std::process::Command;
use std::time::Duration;

use fieldmouse::change::{Change, snapshot};
use fieldmouse::config::Config;
use fieldmouse::device::{Error, Mouse};
use fieldmouse::protocol::*;
use fieldmouse::simulator::{Hardware, Link, Shared};

fn mouse() -> (Shared, Mouse) {
    let hardware = Hardware::shared();
    let mouse = Mouse::with(Link::new(hardware.clone()));
    (hardware, mouse)
}

#[test]
fn reads_everything() {
    let state = mouse().1.state().unwrap();
    assert_eq!((state.battery, state.polling, state.dpi.current()), (72, 1000, 800));
    assert_eq!((state.firmware.as_str(), state.receiver_firmware.as_str()), ("1.04", "1.04"));
}

#[test]
fn late_replies_are_skipped() {
    let (hardware, mut mouse) = mouse();
    hardware.lock().unwrap().late = vec![vec![0x48], vec![1, 4]];
    assert_eq!(mouse.dpi().unwrap().current(), 800);
}

#[test]
fn lost_settings_are_sent_again() {
    let (hardware, mut mouse) = mouse();
    let dpi = Dpi { presets: vec![1600], active: 1 };
    hardware.lock().unwrap().lose = 2;
    mouse.set_dpi(&dpi).unwrap();
    assert_eq!(mouse.dpi().unwrap(), dpi);
    hardware.lock().unwrap().lose = 99;
    assert_eq!(mouse.set_dpi(&Dpi::default()), Err(Error::Refused));
}

#[test]
fn a_sleeping_mouse_is_reported() {
    let (hardware, mut mouse) = mouse();
    hardware.lock().unwrap().asleep = true;
    assert_eq!(mouse.state(), Err(Error::Asleep));
}

#[test]
fn pairing_waits_for_a_new_connection() {
    let (hardware, mut mouse) = mouse();
    assert_eq!(mouse.pair(Duration::from_millis(1500)), Ok(false)); // connected all along
    hardware.lock().unwrap().asleep = true;
    let switch = hardware.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        switch.lock().unwrap().asleep = false;
    });
    assert_eq!(mouse.pair(Duration::from_secs(5)), Ok(true));
}

#[test]
fn unchanged_settings_dont_reconnect() {
    let (hardware, mut mouse) = mouse();
    mouse.set_polling(1000).unwrap();
    mouse.set_power(&Power::default(), 1000).unwrap();
    assert_eq!(hardware.lock().unwrap().reconnects, 0);
}

#[test]
fn a_profile_reconnects_once() {
    let (hardware, mut mouse) = mouse();
    let light = Light { effect: Effect::Breathe, ..Light::default() };
    let settings = Settings { polling: 500, light, ..Settings::default() };
    mouse.apply(&settings).unwrap();
    mouse.save().unwrap();
    let hardware = hardware.lock().unwrap();
    assert_eq!(hardware.reconnects, 1);
    assert_eq!(hardware.saved.polling, [1]);
    assert!(hardware.saved == hardware.current && hardware.saved.light.len() == 92);
}

/// One test, because the folder for the config is shared by the whole process.
#[test]
fn changes_are_saved_and_remembered() {
    let folder = std::env::temp_dir().join(format!("fieldmouse-test-{}", std::process::id()));
    // SAFETY: no other test in this file reads the environment.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", &folder) };
    let (hardware, mut mouse) = mouse();

    // High Efficiency Mode reports 125 Hz whatever was set, and the rate comes back afterwards.
    Change::Polling(500).apply(&mut mouse).unwrap();
    Change::HighEfficiency(true).apply(&mut mouse).unwrap();
    assert_eq!(mouse.polling().unwrap(), 125);
    assert!(matches!(Change::Polling(1000).apply(&mut mouse), Err(Error::Other(_))));
    let state = mouse.state().unwrap();
    assert_eq!(snapshot(&state, &Config::load().unwrap()).polling, 500);
    Change::SleepMinutes(7).apply(&mut mouse).unwrap();
    Change::HighEfficiency(false).apply(&mut mouse).unwrap();
    let state = mouse.state().unwrap();
    assert_eq!((state.polling, state.power.sleep), (500, 420));
    Change::SmartLight(false).apply(&mut mouse).unwrap();
    assert_eq!(mouse.state().unwrap().polling, 500);

    // What the mouse can't report is remembered here, but only once it is set.
    assert_eq!(Config::load().unwrap().light, None);
    let light = Light { effect: Effect::Off, ..Light::default() };
    Change::Light(light.clone()).apply(&mut mouse).unwrap();
    assert_eq!(Config::load().unwrap().light, Some(light));
    {
        let hardware = hardware.lock().unwrap();
        assert!(hardware.saved == hardware.current);
    }

    let settings = Settings { polling: 250, ..Settings::default() };
    Change::Everything(Box::new(settings.clone())).apply(&mut mouse).unwrap();
    assert_eq!(snapshot(&mouse.state().unwrap(), &Config::load().unwrap()), settings);
    Change::FactoryReset.apply(&mut mouse).unwrap();
    assert_eq!(mouse.state().unwrap().polling, 1000);
    assert_eq!(Config::load().unwrap().light, None);

    // A damaged file is an error, not silently replaced.
    std::fs::write(folder.join("fieldmouse/config.json"), "{ damaged").unwrap();
    assert!(Config::load().is_err() && Config::update(|_| ()).is_err());
    std::fs::remove_dir_all(folder).unwrap();
}

fn run(args: &[&str]) -> (bool, String, String) {
    let folder = std::env::temp_dir().join(format!(
        "fieldmouse-cli-{}-{}",
        std::process::id(),
        args.join("-").replace('/', "_")
    ));
    let output = Command::new(env!("CARGO_BIN_EXE_fieldmouse"))
        .arg("--simulate")
        .args(args)
        .env("XDG_CONFIG_HOME", &folder)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(folder);
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (output.status.success(), text(output.stdout), text(output.stderr))
}

#[test]
fn command_line() {
    let (ok, text, _) = run(&[]);
    assert!(ok && text.contains("72%") && text.contains("800, preset 2"), "{text}");
    let json: serde_json::Value = serde_json::from_str(&run(&["status", "--json"]).1).unwrap();
    assert_eq!((json["battery"].as_u64(), json["connection"].as_str()), (Some(72), Some("connected")));
    let waybar: serde_json::Value = serde_json::from_str(&run(&["status", "--waybar"]).1).unwrap();
    assert_eq!(waybar["text"], "72%");
    for good in [
        &["battery"][..],
        &["dpi", "400,800,1600", "--active", "2"],
        &["dpi", "--active", "3"],
        &["polling", "500"],
        &["debounce", "8", "20"],
        &["light", "breathe", "red", "#00ff00", "--seconds", "4"],
        &["light", "reactive", "blue", "--flash", "white", "--fade", "300"],
        &["light", "rainbow"],
        &["light", "off"],
        &["button"],
        &["button", "back", "key:ctrl+c"],
        &["button", "reset"],
        &["high-efficiency", "on"],
        &["smart-light", "off"],
        &["sleep", "10"],
        &["profile", "save", "Work"],
        &["profile"],
        &["factory-reset", "--yes"],
        &["--help"],
        &["--version"],
    ] {
        let (ok, _, error) = run(good);
        assert!(ok, "{good:?}: {error}");
    }
    for bad in [
        &["dance"][..],
        &["dpi"],
        &["dpi", "850"],
        &["dpi", "800", "--active", "2"],
        &["dpi", "800", "--active"],
        &["polling", "333"],
        &["polling", "fast"],
        &["debounce", "0", "20"],
        &["light"],
        &["light", "steady"],
        &["light", "steady", "reddish"],
        &["light", "off", "--seconds", "99"],
        &["button", "left", "off"],
        &["button", "thumb", "off"],
        &["high-efficiency", "maybe"],
        &["sleep", "90"],
        &["profile", "apply", "Missing"],
        &["factory-reset"],
        &["status", "now"],
    ] {
        let (ok, _, error) = run(bad);
        assert!(!ok && error.starts_with("fieldmouse: "), "{bad:?}: {error}");
        assert!(!error.contains("panicked"), "{bad:?}: {error}");
    }
}

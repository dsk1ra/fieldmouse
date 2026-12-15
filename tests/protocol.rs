//! Packets and replies, checked against captures from real mice.

use fieldmouse::protocol::*;

fn report(bytes: &[u8]) -> Report {
    let mut report = [0; REPORT];
    report[..bytes.len()].copy_from_slice(bytes);
    report
}

#[test]
fn decodes_real_replies() {
    assert_eq!(decode_battery(&report(&[0x1a])), Some(26));
    assert_eq!(decode_link(&report(&[4])), Some(true));
    assert_eq!(decode_link(&report(&[1])), Some(false));
    assert_eq!(decode_firmware(&report(&[1, 4])).as_deref(), Some("1.04"));
    assert_eq!(decode_polling(&report(&[3])), Some(125));
    assert_eq!(Debounce::decode(&report(&[6, 20])), Some(Debounce { press: 6, release: 20 }));
    let dpi = Dpi::decode(&report(&[5, 4, 4, 0, 9, 0, 0x0d, 0, 0x12, 0, 0x17, 0])).unwrap();
    assert_eq!((dpi.presets.as_slice(), dpi.current()), (&[400, 800, 1200, 1600, 2000][..], 1600));
    let power = Power { high_efficiency: true, smart_light: 100, light_timeout: 300, sleep: 300 };
    assert_eq!(Power::decode(&report(&[1, 0x64, 0x2c, 1, 0x2c, 1])), Some(power));
}

#[test]
fn skips_replies_to_other_requests() {
    let (battery, link, firmware) = (report(&[0x48]), report(&[1]), report(&[1, 4]));
    let dpi = report(&[5, 4, 4, 0, 9, 0, 0x0d, 0, 0x12, 0, 0x17, 0]);
    assert_eq!(decode_link(&battery), None);
    assert_eq!(decode_polling(&battery), None);
    assert_eq!(Dpi::decode(&battery), None);
    assert_eq!(Power::decode(&link), None);
    assert_eq!(Power::decode(&firmware), None);
    assert_eq!(decode_battery(&dpi), None);
    assert_eq!(decode_battery(&firmware), None);
    assert_eq!(Dpi::decode(&[0; REPORT]), None);
}

#[test]
fn every_setting_survives_a_round_trip() {
    for dpi in (DPI_MIN..=DPI_MAX).step_by(DPI_STEP.into()) {
        let dpi = Dpi { presets: vec![800, dpi], active: 2 };
        assert_eq!(Dpi::decode(&report(&dpi.encode()[1..])), Some(dpi));
    }
    for hz in POLLING {
        assert_eq!(decode_polling(&report(&encode_polling(hz)[1..])), Some(hz));
    }
    for minutes in SLEEP_MINUTES {
        let power = Power { high_efficiency: false, sleep: minutes * 60, ..Power::default() };
        assert_eq!(Power::decode(&report(&power.encode()[1..])), Some(power));
    }
}

#[test]
fn light_matches_steelseries_gg() {
    // Captured while GG set a steady #ff0000 (rivalcfg issue 146).
    let red = Light { colors: vec!["red".parse().unwrap()], ..Light::default() };
    let packets = red.encode();
    let mut expected = vec![0x03, 0, 0, 0, 0x30, 0, 0x88, 0x13];
    expected.extend([0; 14]);
    expected.push(1);
    expected.extend([0; 7]);
    expected.extend([1, 0xff, 0, 0, 0xff, 0, 0, 0]);
    expected.extend([0; 16]);
    assert_eq!(packets[0], expected);
    assert_eq!(packets[1][..6], [0x03, 0, 0x30, 0, 0x2c, 0]);
    assert_eq!(packets[2], [0x05, 0, 0x10, 0xff, 0, 0, 0, 0, 0x5c, 0]);
    assert_eq!(packets[3], [0x1c, 0, 0x55, 0, 0x0e, 1, 1]);
}

#[test]
fn every_effect_fills_exactly_one_cycle() {
    for (effect, _) in Effect::ALL {
        for count in 1..=effect.colors() {
            let light = Light {
                effect,
                colors: RAINBOW.into_iter().cycle().take(count).collect(),
                ..Light::default()
            };
            light.check().unwrap();
            let packets = light.encode();
            assert!(packets.iter().all(|packet| packet.len() <= REPORT));
            let data = [&packets[0][6..], &packets[1][6..]].concat();
            assert_eq!(data.len(), 92);
            let used = usize::from(data[24]);
            let cycle: u32 = data[28..].chunks(4).take(used).map(|step| u32::from(step[3])).sum();
            assert_eq!(cycle, if used == 1 { 0 } else { 255 }, "{effect:?} with {count}");
            assert_eq!(data[16] == 0, effect.loops());
        }
    }
    let too_many = Light { effect: Effect::Breathe, colors: vec![RAINBOW[0]; 8], ..Light::default() };
    assert!(too_many.check().is_err() && Light { colors: vec![], ..Light::default() }.check().is_err());
}

#[test]
fn preview_follows_the_effect() {
    let colors = vec!["red".parse().unwrap(), "blue".parse().unwrap()];
    let light = Light { effect: Effect::Shift, colors, seconds: 10, ..Light::default() };
    let near = |seconds, wanted: [f32; 3]| {
        let color = light.at(seconds);
        assert!(color.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.02), "{seconds}: {color:?}");
    };
    near(0.0, [1.0, 0.0, 0.0]);
    near(2.5, [0.5, 0.0, 0.5]);
    near(5.0, [0.0, 0.0, 1.0]);
    near(10.0, [1.0, 0.0, 0.0]);
    assert_eq!(Light { effect: Effect::Off, ..light }.at(3.0), [0.0; 3]);
}

#[test]
fn buttons_match_captures() {
    let action = |text: &str| text.parse::<Action>().unwrap();
    let packets = Buttons::default().encode();
    let normal =
        [1, 0, 0, 0, 0, 2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 4, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0x30, 0, 0, 0, 0];
    assert_eq!(packets[0], [&[0x19][..], &normal, &[0; 5]].concat());
    assert_eq!(packets[1], [0x1a, 0x31, 0, 0, 0, 0, 0x32, 0, 0, 0, 0]);
    let packets = Buttons::default()
        .with(Buttons::index("back").unwrap(), action("key:shift+f13"))
        .and_then(|buttons| buttons.with(Buttons::index("wheel-up").unwrap(), action("media:volume-up")))
        .unwrap()
        .encode();
    assert_eq!(packets[0][16..21], [0x51, 0xe1, 0x68, 0, 0]);
    assert_eq!(packets[1][1..6], [0x61, 0xe9, 0, 0, 0]);
    assert_eq!(action("key:ctrl+shift+t").label(), "Ctrl + Shift + T");
    for bad in [
        "",
        "jump",
        "key:",
        "key:ctrl+",
        "key:hyper+x",
        "key:ctrl+ctrl+x",
        "key:ctrl+alt+shift+super+x",
        "media:louder",
    ] {
        assert!(bad.parse::<Action>().is_err(), "{bad:?}");
    }
}

#[test]
fn a_left_click_always_stays() {
    let off: Action = "off".parse().unwrap();
    let left: Action = "left".parse().unwrap();
    assert!(Buttons::default().with(0, off.clone()).is_err());
    assert!(Buttons::default().with(3, left).unwrap().with(0, off).is_ok());
}

#[test]
fn profiles_are_checked() {
    let settings = Settings::default();
    let text = settings.to_json();
    assert_eq!(Settings::from_json(&text), Ok(settings));
    for (old, new) in [
        ("\"polling\": 1000", "\"polling\": 999"),
        ("\"polling\": 1000", "\"polling\": -1"),
        ("2000", "2050"),
        ("\"active\": 1", "\"active\": 9"),
        ("\"sleep\": 300", "\"sleep\": 0"),
        ("\"press\": 6", "\"press\": 0"),
        ("#ff5000", "#ff50"),
        ("\"steady\"", "\"disco\""),
        ("\"left\": \"left\"", "\"left\": \"off\""),
        ("\"left\": \"left\"", "\"thumb\": \"left\""),
    ] {
        assert!(text.contains(old), "{old}");
        assert!(Settings::from_json(&text.replacen(old, new, 1)).is_err(), "{new}");
    }
    assert!(Settings::from_json("{}").is_err() && Settings::from_json("").is_err());
}

#[test]
fn measures_the_rate() {
    for hz in POLLING {
        let times: Vec<f64> = (0..600).map(|i| f64::from(i) / f64::from(hz)).filter(|t| *t < 0.6).collect();
        assert_eq!(measured_rate(&times, 0.6), Some(hz));
    }
    assert_eq!(measured_rate(&[0.1, 0.2, 0.3], 0.5), None);
}

//! What the mouse understands: packets out, replies in. No input or output here.
//!
//! PROTOCOL.md describes the format and where each fact comes from.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub const VENDOR: u16 = 0x1038;
pub const PRODUCT: u16 = 0x1830;
pub const REPORT: usize = 64;

pub type Report = [u8; REPORT];
pub type Packet = Vec<u8>;

/// A setting outside of what the mouse can do. The text says what is possible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid(pub String);

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Invalid {}

fn invalid<T>(text: impl Into<String>) -> Result<T, Invalid> {
    Err(Invalid(text.into()))
}

// ---- requests and simple replies

// Replies don't name the request they answer, so every decoder accepts only a reply of exactly its
// own shape and returns None for anything else.
pub const ASK_BATTERY: &[u8] = &[0xaa, 0x01];
pub const ASK_DPI: &[u8] = &[0xa0];
pub const ASK_POLLING: &[u8] = &[0x97];
pub const ASK_POWER: &[u8] = &[0xab];
pub const ASK_DEBOUNCE: &[u8] = &[0x9e];
pub const ASK_FIRMWARE: &[u8] = &[0x90];
pub const ASK_RECEIVER_FIRMWARE: &[u8] = &[0xd0];
/// Answered by the receiver, even while the mouse sleeps.
pub const ASK_LINK: &[u8] = &[0xe8];

pub const SAVE: &[u8] = &[0x09];
pub const FACTORY_RESET: &[u8] = &[0x1b];
pub const RESTART_RECEIVER: &[u8] = &[0x41];
pub const PAIR: &[u8] = &[0x71, 0x00];
pub const STOP_PAIRING: &[u8] = &[0x73];

/// The first N bytes, if the rest is zero.
fn fields<const N: usize>(reply: &Report) -> Option<[u8; N]> {
    let (data, rest) = reply.split_at(N);
    rest.iter().all(|b| *b == 0).then(|| data.try_into().unwrap())
}

pub fn decode_battery(reply: &Report) -> Option<u8> {
    let [low, high, charging] = fields(reply)?;
    (low <= 100 && high == 0 && charging == 0).then_some(low)
}

pub fn decode_link(reply: &Report) -> Option<bool> {
    let [status] = fields(reply)?;
    (status <= 5).then_some(status == 4)
}

pub fn decode_firmware(reply: &Report) -> Option<String> {
    let [major, minor] = fields(reply)?;
    (1..=9).contains(&major).then(|| format!("{major}.{minor:02}"))
}

/// What the receiver reports by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Link(bool),
    /// The active DPI preset. Also sent whenever the mouse has reconnected and is ready.
    Dpi(u8),
    /// Rounded to tens. The exact level has to be asked for.
    Battery(u8),
}

pub fn decode_event(report: &Report) -> Option<Event> {
    match (report[0], report[1]) {
        (0x28, up @ 0..=1) => Some(Event::Link(up == 1)),
        (0x16, preset) if (1..=DPI_PRESETS).contains(&preset.into()) => Some(Event::Dpi(preset)),
        (0x2a, level @ 0..=100) => Some(Event::Battery(level)),
        _ => None,
    }
}

// ---- sensitivity

pub const DPI_MIN: u16 = 100;
pub const DPI_MAX: u16 = 18000;
pub const DPI_STEP: u16 = 100;
pub const DPI_PRESETS: usize = 5;

/// The sensor's own code for 100, 200, ... 18000 DPI.
#[rustfmt::skip]
const DPI_CODES: [u8; 180] = [
    0x00, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x10, 0x11, 0x12, 0x13, 0x14,
    0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x23, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a,
    0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x32, 0x33, 0x34, 0x35, 0x36, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3e, 0x3f, 0x40,
    0x41, 0x42, 0x44, 0x45, 0x46, 0x47, 0x48, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x50, 0x51, 0x52, 0x53, 0x54, 0x56,
    0x57, 0x58, 0x59, 0x5a, 0x5c, 0x5d, 0x5e, 0x5f, 0x60, 0x62, 0x63, 0x64, 0x65, 0x66, 0x68, 0x69, 0x6a, 0x6b,
    0x6c, 0x6e, 0x6f, 0x70, 0x71, 0x72, 0x74, 0x75, 0x76, 0x77, 0x78, 0x7a, 0x7b, 0x7c, 0x7d, 0x7e, 0x80, 0x81,
    0x82, 0x83, 0x84, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8c, 0x8d, 0x8e, 0x8f, 0x90, 0x92, 0x93, 0x94, 0x95, 0x96,
    0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9e, 0x9f, 0xa0, 0xa1, 0xa2, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xaa, 0xab, 0xac,
    0xad, 0xae, 0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xbb, 0xbc, 0xbd, 0xbf, 0xc0,
    0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcc, 0xcd, 0xcf, 0xd0, 0xd1, 0xd2, 0xd3, 0xd5, 0xd6,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dpi {
    pub presets: Vec<u16>,
    /// 1 is the first preset.
    pub active: u8,
}

impl Default for Dpi {
    fn default() -> Self {
        Self { presets: vec![400, 800, 1200, 1600, 2000], active: 1 }
    }
}

impl Dpi {
    pub fn check(&self) -> Result<(), Invalid> {
        if !(1..=DPI_PRESETS).contains(&self.presets.len()) {
            return invalid(format!("Use 1 to {DPI_PRESETS} DPI presets."));
        }
        if self.presets.iter().any(|dpi| dpi % DPI_STEP != 0 || !(DPI_MIN..=DPI_MAX).contains(dpi)) {
            return invalid(format!("DPI must be {DPI_MIN} to {DPI_MAX} in steps of {DPI_STEP}."));
        }
        if !(1..=self.presets.len()).contains(&self.active.into()) {
            return invalid(format!("The active preset must be 1 to {}.", self.presets.len()));
        }
        Ok(())
    }

    pub fn current(&self) -> u16 {
        self.presets[usize::from(self.active) - 1]
    }

    pub fn encode(&self) -> Packet {
        let mut packet = vec![0x20, self.presets.len() as u8, self.active];
        for i in 0..DPI_PRESETS {
            let code = self.presets.get(i).map_or(0, |dpi| DPI_CODES[usize::from(dpi / DPI_STEP) - 1]);
            packet.extend([code, 0]);
        }
        packet
    }

    pub fn decode(reply: &Report) -> Option<Self> {
        let [count, active, codes @ ..]: [u8; 12] = fields(reply)?;
        let used = usize::from(count);
        if !(1..=DPI_PRESETS).contains(&used) || !(1..=count).contains(&active) {
            return None;
        }
        let codes: Vec<u16> = codes.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let highest = u16::from(*DPI_CODES.last().unwrap());
        if codes[used..].iter().any(|c| *c != 0) || codes[..used].iter().any(|c| *c > highest) {
            return None;
        }
        // A code between two steps can only come from other software; take the nearest step.
        let nearest = |code: &u16| {
            let step = (0..DPI_CODES.len()).min_by_key(|i| u16::from(DPI_CODES[*i]).abs_diff(*code));
            (step.unwrap() as u16 + 1) * DPI_STEP
        };
        Some(Self { presets: codes[..used].iter().map(nearest).collect(), active })
    }
}

// ---- report rate

pub const POLLING: [u16; 4] = [1000, 500, 250, 125];

pub fn check_polling(hz: u16) -> Result<(), Invalid> {
    if POLLING.contains(&hz) {
        return Ok(());
    }
    invalid("The polling rate must be 125, 250, 500 or 1000 Hz.")
}

pub fn encode_polling(hz: u16) -> Packet {
    vec![0x17, POLLING.iter().position(|rate| *rate == hz).unwrap_or(0) as u8]
}

pub fn decode_polling(reply: &Report) -> Option<u16> {
    let [code] = fields(reply)?;
    POLLING.get(usize::from(code)).copied()
}

// ---- power

pub const SLEEP_MINUTES: std::ops::RangeInclusive<u16> = 1..=20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Power {
    /// 125 Hz and no light.
    pub high_efficiency: bool,
    /// 0 is off; SteelSeries GG writes 100 for on.
    pub smart_light: u8,
    /// Seconds. GG never shows this one, so it is only passed on.
    pub light_timeout: u16,
    /// Seconds.
    pub sleep: u16,
}

impl Default for Power {
    fn default() -> Self {
        Self { high_efficiency: false, smart_light: 100, light_timeout: 300, sleep: 300 }
    }
}

impl Power {
    pub fn check(&self) -> Result<(), Invalid> {
        if self.smart_light > 100 {
            return invalid("Smart illumination must be 0 to 100.");
        }
        if !(60..=3600).contains(&self.sleep) {
            return invalid("The mouse can sleep after 1 to 20 minutes.");
        }
        Ok(())
    }

    pub fn encode(&self) -> Packet {
        let mut packet = vec![0x2b, self.high_efficiency.into(), self.smart_light];
        packet.extend(self.light_timeout.to_le_bytes());
        packet.extend(self.sleep.to_le_bytes());
        packet
    }

    pub fn decode(reply: &Report) -> Option<Self> {
        let [efficiency @ 0..=1, smart_light, l0, l1, s0, s1] = fields(reply)? else { return None };
        let power = Self {
            high_efficiency: efficiency == 1,
            smart_light,
            light_timeout: u16::from_le_bytes([l0, l1]),
            sleep: u16::from_le_bytes([s0, s1]),
        };
        power.check().is_ok().then_some(power)
    }
}

// ---- click response

pub const DEBOUNCE_MS: std::ops::RangeInclusive<u8> = 1..=50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Debounce {
    pub press: u8,
    pub release: u8,
}

impl Default for Debounce {
    fn default() -> Self {
        Self { press: 6, release: 20 }
    }
}

impl Debounce {
    pub fn check(&self) -> Result<(), Invalid> {
        if DEBOUNCE_MS.contains(&self.press) && DEBOUNCE_MS.contains(&self.release) {
            return Ok(());
        }
        invalid(format!("Debounce times must be {} to {} ms.", DEBOUNCE_MS.start(), DEBOUNCE_MS.end()))
    }

    pub fn encode(&self) -> Packet {
        vec![0x1e, self.press, self.release]
    }

    pub fn decode(reply: &Report) -> Option<Self> {
        let [press, release] = fields(reply)?;
        (press > 0 && release > 0).then_some(Self { press, release })
    }
}

// ---- wheel light

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Color(pub [u8; 3]);

const COLORS: [(&str, Color); 9] = [
    ("red", Color([255, 0, 0])),
    ("orange", Color([255, 80, 0])),
    ("yellow", Color([255, 255, 0])),
    ("green", Color([0, 255, 0])),
    ("cyan", Color([0, 255, 255])),
    ("blue", Color([0, 0, 255])),
    ("purple", Color([128, 0, 255])),
    ("pink", Color([255, 71, 246])),
    ("white", Color([255, 255, 255])),
];
const BLACK: Color = Color([0; 3]);

pub const RAINBOW: [Color; 6] = [
    Color([255, 0, 0]),
    Color([255, 255, 0]),
    Color([0, 255, 0]),
    Color([0, 255, 255]),
    Color([0, 0, 255]),
    Color([255, 0, 255]),
];

impl FromStr for Color {
    type Err = Invalid;

    fn from_str(text: &str) -> Result<Self, Invalid> {
        let lower = text.to_lowercase();
        if let Some((_, color)) = COLORS.iter().find(|(name, _)| *name == lower) {
            return Ok(*color);
        }
        let hex = lower.strip_prefix('#').unwrap_or(&lower);
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let value = u32::from_str_radix(hex, 16).unwrap().to_be_bytes();
            return Ok(Self([value[1], value[2], value[3]]));
        }
        let names: Vec<&str> = COLORS.iter().map(|(name, _)| *name).collect();
        invalid(format!("Unknown color {text:?}. Use a hex value like #ff0000, or {}.", names.join(", ")))
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

impl From<Color> for String {
    fn from(color: Color) -> Self {
        color.to_string()
    }
}

impl TryFrom<String> for Color {
    type Error = Invalid;

    fn try_from(text: String) -> Result<Self, Invalid> {
        text.parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Off,
    Steady,
    Breathe,
    Shift,
    Reactive,
}

impl Effect {
    pub const ALL: [(Effect, &str); 5] = [
        (Effect::Off, "off"),
        (Effect::Steady, "steady"),
        (Effect::Breathe, "breathe"),
        (Effect::Shift, "shift"),
        (Effect::Reactive, "reactive"),
    ];

    /// The most colors an effect can hold.
    pub fn colors(self) -> usize {
        match self {
            Effect::Off => 0,
            Effect::Steady | Effect::Reactive => 1,
            Effect::Breathe => 7,
            Effect::Shift => 14,
        }
    }

    pub fn loops(self) -> bool {
        matches!(self, Effect::Breathe | Effect::Shift)
    }
}

pub const CYCLE_SECONDS: std::ops::RangeInclusive<u16> = 1..=30;
pub const FADE_MS: std::ops::RangeInclusive<u16> = 100..=5000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Light {
    pub effect: Effect,
    pub colors: Vec<Color>,
    /// One cycle of breathe or shift.
    pub seconds: u16,
    /// Reactive: the color of a click.
    pub flash: Color,
    /// Reactive: milliseconds back to the resting color.
    pub fade: u16,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            effect: Effect::Steady,
            colors: vec![Color([255, 80, 0])],
            seconds: 5,
            flash: Color([255, 255, 255]),
            fade: 500,
        }
    }
}

/// An effect as the mouse runs it: colors, each with the share of the cycle (out of 255) it takes
/// to get there from the one before.
struct Steps {
    ms: u32,
    loops: bool,
    colors: Vec<(Color, u8)>,
}

impl Light {
    pub fn check(&self) -> Result<(), Invalid> {
        let most = self.effect.colors();
        if most > 0 && !(1..=most).contains(&self.colors.len()) {
            let colors = if most == 1 { "1 color".into() } else { format!("1 to {most} colors") };
            return invalid(format!("This effect takes {colors}."));
        }
        if !CYCLE_SECONDS.contains(&self.seconds) {
            return invalid("A cycle takes 1 to 30 seconds.");
        }
        if !FADE_MS.contains(&self.fade) {
            return invalid("The fade takes 100 to 5000 ms.");
        }
        Ok(())
    }

    fn steps(&self) -> Steps {
        let first = self.colors.first().copied().unwrap_or(BLACK);
        let still = |color| Steps { ms: 5000, loops: false, colors: vec![(color, 0)] };
        let mut colors: Vec<Color> = match self.effect {
            Effect::Off => return still(BLACK),
            Effect::Steady => return still(first),
            Effect::Reactive => {
                let colors = vec![(self.flash, 0), (first, 255)];
                return Steps { ms: self.fade.into(), loops: false, colors };
            }
            Effect::Breathe => self.colors.iter().flat_map(|color| [*color, BLACK]).collect(),
            Effect::Shift => self.colors.clone(),
        };
        colors.push(first);
        let parts = colors.len() - 1;
        let end = |i: usize| 255 * i / parts;
        let share = |i: usize| if i == 0 { 0 } else { (end(i) - end(i - 1)) as u8 };
        Steps {
            ms: (u32::from(self.seconds) * 1000).max(330 * colors.len() as u32),
            loops: true,
            colors: colors.into_iter().enumerate().map(|(i, color)| (color, share(i))).collect(),
        }
    }

    /// The packets SteelSeries GG sends: upload the effect in two parts, show it, bind the LED.
    pub fn encode(&self) -> Vec<Packet> {
        let Steps { ms, loops, colors } = self.steps();
        let mut data = [0u8; 92];
        data[..4].copy_from_slice(&ms.to_le_bytes());
        data[16] = (!loops).into();
        data[20] = if self.effect == Effect::Reactive { 7 } else { 0 }; // left, right, middle click
        data[24] = colors.len() as u8;
        data[25..28].copy_from_slice(&colors[0].0.0);
        for (slot, (color, share)) in data[28..].chunks_mut(4).zip(&colors) {
            slot[..3].copy_from_slice(&color.0);
            slot[3] = *share;
        }
        vec![
            [&[0x03, 0, 0, 0, 48, 0], &data[..48]].concat(),
            [&[0x03, 0, 48, 0, 44, 0], &data[48..]].concat(),
            vec![0x05, 0, 0x10, 0xff, 0, 0, 0, 0, 92, 0],
            vec![0x1c, 0, 85, 0, 0x0e, 0x01, 1],
        ]
    }

    /// The color at a moment of the effect, each part from 0 to 1, for drawing a preview.
    /// Reactive is shown as a click every two seconds.
    pub fn at(&self, seconds: f64) -> [f32; 3] {
        let Steps { ms, loops, colors } = self.steps();
        let ms = f64::from(ms);
        let period = if loops { ms } else { ms.max(2000.0) };
        let now = (seconds * 1000.0 % period / ms).min(1.0) * 255.0;
        let (mut before, mut start) = (colors[0].0, 0.0);
        for (color, share) in colors.iter().skip(1) {
            let share = f64::from(*share);
            if now <= start + share {
                let part = ((now - start) / share) as f32;
                return std::array::from_fn(|i| {
                    let (a, b) = (f32::from(before.0[i]), f32::from(color.0[i]));
                    (a + (b - a) * part) / 255.0
                });
            }
            (before, start) = (*color, start + share);
        }
        before.0.map(|v| f32::from(v) / 255.0)
    }
}

// ---- buttons

/// (name, label, what it does by default), in the order the mouse stores them.
pub const BUTTONS: [(&str, &str, &str); 8] = [
    ("left", "Left button", "left"),
    ("right", "Right button", "right"),
    ("middle", "Wheel click", "middle"),
    ("back", "Side button, back", "back"),
    ("forward", "Side button, forward", "forward"),
    ("dpi", "DPI button", "dpi"),
    ("wheel-up", "Wheel up", "scroll-up"),
    ("wheel-down", "Wheel down", "scroll-down"),
];

/// (name, label, code)
pub const ACTIONS: [(&str, &str, u8); 9] = [
    ("left", "Left click", 0x01),
    ("right", "Right click", 0x02),
    ("middle", "Middle click", 0x03),
    ("back", "Back", 0x04),
    ("forward", "Forward", 0x05),
    ("dpi", "Next DPI preset", 0x30),
    ("scroll-up", "Scroll up", 0x31),
    ("scroll-down", "Scroll down", 0x32),
    ("off", "Nothing", 0x00),
];

pub const MEDIA: [(&str, &str, u8); 6] = [
    ("media:play-pause", "Play or pause", 0xcd),
    ("media:next", "Next track", 0xb5),
    ("media:previous", "Previous track", 0xb6),
    ("media:mute", "Mute", 0xe2),
    ("media:volume-up", "Volume up", 0xe9),
    ("media:volume-down", "Volume down", 0xea),
];

const MODIFIERS: [(&str, u8); 4] = [("ctrl", 0xe0), ("shift", 0xe1), ("alt", 0xe2), ("super", 0xe3)];

/// (name, USB code the mouse sends, Linux code of the same key). Both mean the key's place on the
/// keyboard, not its letter, so a recorded shortcut is right in every layout.
#[rustfmt::skip]
const KEYS: [(&str, u8, u16); 91] = [
    ("a", 0x04, 30), ("b", 0x05, 48), ("c", 0x06, 46), ("d", 0x07, 32), ("e", 0x08, 18),
    ("f", 0x09, 33), ("g", 0x0a, 34), ("h", 0x0b, 35), ("i", 0x0c, 23), ("j", 0x0d, 36),
    ("k", 0x0e, 37), ("l", 0x0f, 38), ("m", 0x10, 50), ("n", 0x11, 49), ("o", 0x12, 24),
    ("p", 0x13, 25), ("q", 0x14, 16), ("r", 0x15, 19), ("s", 0x16, 31), ("t", 0x17, 20),
    ("u", 0x18, 22), ("v", 0x19, 47), ("w", 0x1a, 17), ("x", 0x1b, 45), ("y", 0x1c, 21),
    ("z", 0x1d, 44), ("1", 0x1e, 2), ("2", 0x1f, 3), ("3", 0x20, 4), ("4", 0x21, 5),
    ("5", 0x22, 6), ("6", 0x23, 7), ("7", 0x24, 8), ("8", 0x25, 9), ("9", 0x26, 10),
    ("0", 0x27, 11), ("enter", 0x28, 28), ("esc", 0x29, 1), ("backspace", 0x2a, 14),
    ("tab", 0x2b, 15), ("space", 0x2c, 57), ("minus", 0x2d, 12), ("equal", 0x2e, 13),
    ("leftbracket", 0x2f, 26), ("rightbracket", 0x30, 27), ("backslash", 0x31, 43),
    ("semicolon", 0x33, 39), ("apostrophe", 0x34, 40), ("grave", 0x35, 41), ("comma", 0x36, 51),
    ("period", 0x37, 52), ("slash", 0x38, 53), ("capslock", 0x39, 58), ("printscreen", 0x46, 99),
    ("scrolllock", 0x47, 70), ("pause", 0x48, 119), ("insert", 0x49, 110), ("home", 0x4a, 102),
    ("pageup", 0x4b, 104), ("delete", 0x4c, 111), ("end", 0x4d, 107), ("pagedown", 0x4e, 109),
    ("right", 0x4f, 106), ("left", 0x50, 105), ("down", 0x51, 108), ("up", 0x52, 103),
    ("menu", 0x65, 127), ("f1", 0x3a, 59), ("f2", 0x3b, 60), ("f3", 0x3c, 61), ("f4", 0x3d, 62),
    ("f5", 0x3e, 63), ("f6", 0x3f, 64), ("f7", 0x40, 65), ("f8", 0x41, 66), ("f9", 0x42, 67),
    ("f10", 0x43, 68), ("f11", 0x44, 87), ("f12", 0x45, 88), ("f13", 0x68, 183),
    ("f14", 0x69, 184), ("f15", 0x6a, 185), ("f16", 0x6b, 186), ("f17", 0x6c, 187),
    ("f18", 0x6d, 188), ("f19", 0x6e, 189), ("f20", 0x6f, 190), ("f21", 0x70, 191),
    ("f22", 0x71, 192), ("f23", 0x72, 193), ("f24", 0x73, 194),
];

/// The name of the key with this Linux code.
pub fn key_name(code: u16) -> Option<&'static str> {
    KEYS.iter().find(|key| key.2 == code).map(|key| key.0)
}

/// What a button does: "back", "media:mute" or "key:ctrl+shift+t". Always valid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Action(String);

impl Action {
    fn codes(text: &str) -> Result<[u8; 5], Invalid> {
        if let Some((.., code)) = ACTIONS.iter().find(|(name, ..)| *name == text) {
            return Ok([*code, 0, 0, 0, 0]);
        }
        if let Some((.., code)) = MEDIA.iter().find(|(name, ..)| *name == text) {
            return Ok([0x61, *code, 0, 0, 0]);
        }
        let Some(shortcut) = text.strip_prefix("key:") else {
            let names: Vec<&str> = ACTIONS.iter().chain(&MEDIA).map(|(name, ..)| *name).collect();
            return invalid(format!("Unknown action {text:?}. Use {}, or key:ctrl+c.", names.join(", ")));
        };
        let modifier = |name: &str| MODIFIERS.iter().find(|m| m.0 == name).map(|m| m.1);
        let key = |name: &str| KEYS.iter().find(|k| k.0 == name).map(|k| k.1);
        let names: Vec<&str> = shortcut.split('+').collect();
        let (last, modifiers) = names.split_last().unwrap();
        let codes: Option<Vec<u8>> = modifiers
            .iter()
            .map(|name| modifier(name))
            .chain([key(last).or_else(|| modifier(last))])
            .collect();
        match codes {
            Some(codes) if codes.len() <= 4 && (1..codes.len()).all(|i| !codes[..i].contains(&codes[i])) => {
                let mut bytes = [0x51, 0, 0, 0, 0];
                bytes[1..=codes.len()].copy_from_slice(&codes);
                Ok(bytes)
            }
            _ => invalid(format!(
                "Unknown shortcut {shortcut:?}. Write it like key:ctrl+shift+t, with up to 3 of \
                 ctrl, shift, alt and super."
            )),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// For people: "Volume up", "Ctrl + Shift + T".
    pub fn label(&self) -> String {
        if let Some((_, label, _)) = ACTIONS.iter().chain(&MEDIA).find(|(name, ..)| *name == self.0) {
            return (*label).into();
        }
        let keys = self.0.trim_start_matches("key:").split('+');
        keys.map(|key| key[..1].to_uppercase() + &key[1..]).collect::<Vec<_>>().join(" + ")
    }
}

impl FromStr for Action {
    type Err = Invalid;

    fn from_str(text: &str) -> Result<Self, Invalid> {
        let text = text.to_lowercase();
        Self::codes(&text).map(|_| Self(text))
    }
}

impl From<Action> for String {
    fn from(action: Action) -> Self {
        action.0
    }
}

impl TryFrom<String> for Action {
    type Error = Invalid;

    fn try_from(text: String) -> Result<Self, Invalid> {
        text.parse()
    }
}

/// One action for each of BUTTONS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "ButtonNames", try_from = "ButtonNames")]
pub struct Buttons([Action; 8]);

type ButtonNames = std::collections::BTreeMap<String, Action>;

impl Default for Buttons {
    fn default() -> Self {
        Self(BUTTONS.map(|(.., action)| Action(action.into())))
    }
}

impl Buttons {
    pub fn index(name: &str) -> Result<usize, Invalid> {
        BUTTONS.iter().position(|(button, ..)| *button == name).ok_or_else(|| {
            let names: Vec<&str> = BUTTONS.iter().map(|(button, ..)| *button).collect();
            Invalid(format!("Unknown button {name:?}. Use {}.", names.join(", ")))
        })
    }

    pub fn get(&self, index: usize) -> &Action {
        &self.0[index]
    }

    pub fn with(mut self, index: usize, action: Action) -> Result<Self, Invalid> {
        self.0[index] = action;
        self.check().map(|()| self)
    }

    fn check(&self) -> Result<(), Invalid> {
        if self.0.iter().any(|action| action.0 == "left") {
            return Ok(());
        }
        invalid("Keep a left click on one of the buttons, or you can't click any more.")
    }

    pub fn encode(&self) -> Vec<Packet> {
        // Cannot fail: an Action is only made from text that codes() accepts.
        let codes = |actions: &[Action]| -> Vec<u8> {
            actions.iter().flat_map(|action| Action::codes(&action.0).unwrap()).collect()
        };
        // The mouse has room for a seventh button.
        vec![
            [&[0x19], &codes(&self.0[..6])[..], &[0; 5]].concat(),
            [&[0x1a], &codes(&self.0[6..])[..]].concat(),
        ]
    }
}

impl From<Buttons> for ButtonNames {
    fn from(buttons: Buttons) -> Self {
        BUTTONS.iter().map(|(name, ..)| (*name).to_string()).zip(buttons.0).collect()
    }
}

impl TryFrom<ButtonNames> for Buttons {
    type Error = Invalid;

    fn try_from(names: ButtonNames) -> Result<Self, Invalid> {
        let mut buttons = Self::default();
        for (name, action) in names {
            buttons.0[Self::index(&name)?] = action;
        }
        buttons.check().map(|()| buttons)
    }
}

// ---- everything together

/// All settings. This is what a profile holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub dpi: Dpi,
    pub polling: u16,
    pub power: Power,
    pub debounce: Debounce,
    pub light: Light,
    pub buttons: Buttons,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dpi: Dpi::default(),
            polling: 1000,
            power: Power::default(),
            debounce: Debounce::default(),
            light: Light::default(),
            buttons: Buttons::default(),
        }
    }
}

impl Settings {
    pub fn check(&self) -> Result<(), Invalid> {
        self.dpi.check()?;
        check_polling(self.polling)?;
        self.power.check()?;
        self.debounce.check()?;
        self.light.check()
    }

    pub fn from_json(text: &str) -> Result<Self, Invalid> {
        let settings: Self = serde_json::from_str(text)
            .map_err(|error| Invalid(format!("This isn't a Fieldmouse profile: {error}.")))?;
        settings.check().map(|()| settings)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap() + "\n"
    }
}

/// Reports per second while the mouse moves, from the times (in seconds) at which they arrived.
/// None if it barely moves.
pub fn measured_rate(times: &[f64], now: f64) -> Option<u16> {
    let recent: Vec<f64> = times.iter().copied().filter(|t| now - t < 0.6).collect();
    let mut gaps: Vec<f64> = recent.windows(2).map(|w| w[1] - w[0]).filter(|gap| *gap < 0.02).collect();
    if gaps.len() < 30 {
        return None;
    }
    gaps.sort_by(f64::total_cmp);
    let hz = 1.0 / gaps[gaps.len() / 2].max(1e-4);
    let near = |rate: &&u16| (hz - f64::from(**rate)).abs() <= f64::from(**rate) * 0.05;
    Some(POLLING.iter().find(near).copied().unwrap_or((hz / 10.0).round() as u16 * 10))
}

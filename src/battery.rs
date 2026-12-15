//! A steadier battery level.
//!
//! The mouse works out its level from the voltage, only around the moment it connects, and repeats that
//! number until the next time. The voltage drops while the radio is busy, so the same battery can read 33%
//! after a rest and 4% after a few reconnects. Load only ever lowers it, so the highest reading of the last
//! day is the closest to the truth.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 60 * 60;

type Reading = (u64, u8);

/// Adds a reading. What stays is in falling order: an old reading below a newer one can never be the
/// highest again.
fn add(mut readings: Vec<Reading>, now: u64, level: u8) -> Vec<Reading> {
    // A time in the future means that the clock was changed.
    readings.retain(|(time, old)| *old > level && *time <= now && now - time < DAY);
    readings.push((now, level));
    readings
}

pub fn file() -> PathBuf {
    let set = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    let home = || std::env::home_dir().unwrap_or_default().join(".local/state");
    set.unwrap_or_else(home).join("fieldmouse/battery")
}

/// Notes the level that the mouse just gave and returns the one to show. Without a working file that is
/// the same.
pub fn settle(file: &Path, level: u8) -> u8 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let text = fs::read_to_string(file).unwrap_or_default();
    let parse = |line: &str| {
        let (time, level) = line.split_once(' ')?;
        Some((time.parse().ok()?, level.parse().ok().filter(|level| *level <= 100)?))
    };
    let readings = add(text.lines().filter_map(parse).collect(), now, level);
    let text: String = readings.iter().map(|(time, level)| format!("{time} {level}\n")).collect();
    let new = file.with_extension(std::process::id().to_string());
    let _ = file.parent().map(fs::create_dir_all);
    let _ = fs::write(&new, text).and_then(|()| fs::rename(&new, file));
    readings[0].1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_highest_of_a_day() {
        let hour = 3600;
        let mut readings = vec![];
        let mut shown = vec![];
        // Rested, busy, busier, a little rested, a day later, and a new battery.
        for (time, level) in
            [(0, 35), (hour, 22), (2 * hour, 4), (3 * hour, 21), (25 * hour, 20), (26 * hour, 98)]
        {
            readings = add(readings, time, level);
            shown.push(readings[0].1);
        }
        assert_eq!(shown, [35, 35, 35, 35, 21, 98]);
        assert_eq!(add(vec![(99 * hour, 90)], hour, 10), [(hour, 10)]);
    }
}

//! Settings for the SteelSeries Rival 3 Wireless. The command line, the tray and the window are
//! all built on this.

pub mod battery;
pub mod change;
pub mod config;
pub mod device;
pub mod protocol;
pub mod simulator;
pub mod startup;
pub mod watcher;

pub const APP_ID: &str = "io.github.dsk1ra.Fieldmouse";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

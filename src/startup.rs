//! Switching the tray on and off, now and at login.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use rustix::fs::{FlockOperation, Mode, OFlags};
use rustix::process::{Pid, Signal, kill_process};

use crate::config::config_home;
use crate::device::{Error, Result};
use crate::simulator;

fn autostart() -> PathBuf {
    config_home().join("autostart").join(format!("{}.Tray.desktop", crate::APP_ID))
}

fn lock_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("fieldmouse-tray.lock")
}

pub struct TrayLock(#[allow(dead_code)] std::os::fd::OwnedFd);

/// Held by the tray while it runs. None if another one does.
pub fn lock_tray() -> io::Result<Option<TrayLock>> {
    let flags = OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC;
    let file = rustix::fs::open(lock_path(), flags, Mode::RUSR | Mode::WUSR)?;
    if rustix::fs::flock(&file, FlockOperation::NonBlockingLockExclusive).is_err() {
        return Ok(None);
    }
    fs::write(lock_path(), std::process::id().to_string())?;
    Ok(Some(TrayLock(file)))
}

pub fn tray_enabled() -> bool {
    autostart().exists()
}

/// The program next to this one, or else the one in $PATH.
pub fn program(name: &str) -> PathBuf {
    let beside =
        std::env::current_exe().ok().map(|path| path.with_file_name(name)).filter(|path| path.exists());
    beside.unwrap_or_else(|| name.into())
}

pub fn enable_tray(on: bool) -> Result<()> {
    if simulator::shared().is_some() {
        return Err(Error::Other("The tray icon can't be switched with a pretend mouse.".into()));
    }
    let failed = |what: &str, error: io::Error| Error::Other(format!("Can't {what} the tray icon: {error}"));
    let file = autostart();
    if on {
        let program = program("fieldmouse");
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Fieldmouse tray\nComment=Battery level of the mouse\n\
             Exec=\"{}\" tray\nIcon={}\nNoDisplay=true\n",
            program.display(),
            crate::APP_ID
        );
        fs::create_dir_all(file.parent().unwrap())
            .and_then(|()| fs::write(&file, entry))
            .and_then(|()| {
                Command::new(program)
                    .arg("tray")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            })
            .map(drop)
            .map_err(|error| failed("start", error))
    } else {
        // The lock tells a running tray from a number left over by an old one.
        if matches!(lock_tray(), Ok(None)) {
            let pid = fs::read_to_string(lock_path())
                .ok()
                .and_then(|text| text.parse().ok())
                .and_then(Pid::from_raw);
            if let Some(pid) = pid {
                let _ = kill_process(pid, Signal::TERM);
            }
        }
        match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed("remove", error)),
            _ => Ok(()),
        }
    }
}

const UDEV_RULE: &str = include_str!("../data/70-fieldmouse.rules");

/// Installs the udev rule, after the system has asked for the password.
pub fn allow_access() -> Result<()> {
    let script = "printf %s \"$1\" > /etc/udev/rules.d/70-fieldmouse.rules && udevadm control --reload \
                  && udevadm trigger --settle --subsystem-match=hidraw";
    let result = Command::new("pkexec").args(["sh", "-c", script, "sh", UDEV_RULE]).status();
    match result {
        Ok(status) if status.success() => Ok(()),
        Ok(status) if status.code() == Some(126) => Err(Error::Other("Access wasn't allowed.".into())),
        _ => Err(Error::Other(
            "Can't ask for permission. Install the udev rule by hand, see the README.".into(),
        )),
    }
}

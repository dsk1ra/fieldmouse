//! The thread that talks to the mouse, so that the window never waits for it.

use std::collections::VecDeque;
use std::mem::discriminant;
use std::sync::mpsc;
use std::time::Duration;

use fieldmouse::change::{Change, snapshot};
use fieldmouse::config::Config;
use fieldmouse::device::{Error, Mouse, Result, State};
use fieldmouse::startup;
use fieldmouse::watcher::News;

pub enum Request {
    Refresh,
    Change(Change),
    /// Changes to the profiles happen here too, so that they can't cross a setting being remembered.
    Config(Box<dyn FnOnce(&mut Config) + Send>),
    SaveProfile(String),
    Tray(bool),
    Pair,
    RestartReceiver,
    AllowAccess,
}

pub enum Update {
    /// How things are after `done` requests.
    Now {
        done: u32,
        state: Result<State>,
        config: Box<Result<Config>>,
    },
    Failed(Error),
    Message(&'static str),
    News(News),
}

pub type Updates = async_channel::Sender<Update>;

fn handle(request: Request, updates: &Updates) -> Result<()> {
    let say = |text| drop(updates.send_blocking(Update::Message(text)));
    match request {
        Request::Refresh => {}
        Request::Change(change) => change.apply(&mut Mouse::open()?)?,
        Request::Config(edit) => Config::update(edit)?,
        Request::SaveProfile(name) => {
            let state = Mouse::open()?.state()?;
            Config::update(|config| drop(config.profiles.insert(name, snapshot(&state, config))))?;
        }
        Request::Tray(on) => startup::enable_tray(on)?,
        Request::Pair => {
            let found = Mouse::open()?.pair(Duration::from_secs(20))?;
            say(if found { "Mouse connected" } else { "No mouse connected" });
        }
        Request::RestartReceiver => {
            Mouse::open()?.restart_receiver()?;
            std::thread::sleep(Duration::from_secs(3)); // it disappears from USB for a moment
            say("Receiver restarted");
        }
        Request::AllowAccess => startup::allow_access()?,
    }
    Ok(())
}

pub fn start(updates: Updates) -> mpsc::Sender<Request> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut queue = VecDeque::new();
        let mut done = 0;
        while let Ok(request) = receiver.recv() {
            queue.push_back(request);
            loop {
                queue.extend(receiver.try_iter());
                let Some(request) = queue.pop_front() else { break };
                done += 1;
                let newer = |change: &Change| {
                    queue
                        .iter()
                        .any(|r| matches!(r, Request::Change(c) if discriminant(c) == discriminant(change)))
                };
                if matches!(&request, Request::Change(change) if newer(change)) {
                    continue;
                }
                if let Err(error) = handle(request, &updates) {
                    let _ = updates.send_blocking(Update::Failed(error));
                }
            }
            let state = Mouse::open().and_then(|mut mouse| mouse.state());
            if updates.send_blocking(Update::Now { done, state, config: Box::new(Config::load()) }).is_err() {
                return;
            }
        }
    });
    sender
}

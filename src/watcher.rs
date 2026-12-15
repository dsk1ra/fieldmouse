//! Listening to what the mouse does. It only listens, so it costs the mouse nothing.

use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::OFlags;

use crate::device::{self, Error};
use crate::protocol::{self as p, Event};
use crate::simulator;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// The receiver was plugged in, or why it can't be used.
    Receiver(Result<(), Error>),
    Mouse(Event),
    /// Reports per second, or None once the mouse stops moving.
    Rate(Option<u16>),
}

/// Calls `tell` from a new thread until it returns false. With `measuring`, also measures the report
/// rate while that is true; without it, the thread sleeps until something happens.
pub fn watch(measuring: Option<Arc<AtomicBool>>, mut tell: impl FnMut(News) -> bool + Send + 'static) {
    thread::spawn(move || {
        if let Some(hardware) = simulator::shared() {
            return simulator::watch(&hardware, measuring.as_deref(), tell);
        }
        let mut last = None;
        loop {
            let open = |interface| device::open_interface(interface, OFlags::RDONLY);
            let receiver = open(device::EVENTS).and_then(|events| Ok((events, open(device::MOVEMENT)?)));
            let news = receiver.as_ref().map(|_| ()).map_err(Clone::clone);
            if last.as_ref() != Some(&news) && !tell(News::Receiver(news.clone())) {
                return;
            }
            last = Some(news);
            if let Ok((events, movement)) = receiver {
                if !listen(&events, &movement, measuring.as_deref(), &mut tell) {
                    return;
                }
                last = None; // unplugged
            }
            thread::sleep(Duration::from_secs(2));
        }
    });
}

/// Returns false once `tell` does, and true when the receiver is unplugged.
fn listen(
    events: &OwnedFd,
    movement: &OwnedFd,
    measuring: Option<&AtomicBool>,
    tell: &mut impl FnMut(News) -> bool,
) -> bool {
    let start = Instant::now();
    let mut times: Vec<f64> = Vec::new();
    let mut moving = false;
    let mut next = 0.0;
    loop {
        let measure = measuring.is_some_and(|m| m.load(Ordering::Relaxed));
        let mut files = vec![events.as_fd()];
        if measure {
            files.push(movement.as_fd());
        }
        // One second, so that `measuring` being switched on is noticed.
        let timeout = measuring.map(|_| Duration::from_millis(if moving { 200 } else { 1000 }));
        let ready = device::wait(&files, timeout);
        let now = start.elapsed().as_secs_f64();
        if ready[0] {
            match device::read(events) {
                Ok(Some(report)) => {
                    if p::decode_event(&report).is_some_and(|event| !tell(News::Mouse(event))) {
                        return false;
                    }
                }
                Ok(None) => {}
                Err(_) => return true,
            }
        }
        if ready.get(1) == Some(&true) {
            match device::read(movement) {
                Ok(_) => times.push(now),
                Err(_) => return true,
            }
        }
        if now < next {
            continue;
        }
        next = now + 0.2;
        times.retain(|t| now - t < 0.6);
        let rate = if measure { p::measured_rate(&times, now) } else { None };
        if rate.is_some() || (moving && times.last().is_none_or(|t| now - t > 0.5)) {
            moving = rate.is_some();
            if !tell(News::Rate(rate)) {
                return false;
            }
        }
    }
}

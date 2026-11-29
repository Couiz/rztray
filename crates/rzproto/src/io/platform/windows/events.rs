//! Waiting for a device's input reports ([`crate::io::events`]): one
//! overlapped `ReadFile` per collection and one wait on all of them.

use std::io;
use std::sync::Arc;

use rzsys::dev::{Event, ReadPort};
use windows_sys::Win32::Foundation::{GENERIC_READ, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
use windows_sys::Win32::System::Threading::INFINITE;

use super::hid::{caps, open_path_flags};

/// The most collections one listener takes: far below what one wait can
/// hold (`MAXIMUM_WAIT_OBJECTS`, 64).
const MAX_PORTS: usize = 8;

/// Ends a [`Listener`]'s wait from another thread.
#[derive(Clone)]
pub struct Stopper(Arc<Event>);

impl Stopper {
    pub fn new() -> io::Result<Stopper> {
        Ok(Stopper(Arc::new(Event::new()?)))
    }

    /// The listener's [`Listener::wait`] returns `None`, now and from
    /// now on.
    pub fn stop(&self) {
        self.0.set();
    }
}

fn open_port(path: &str) -> io::Result<ReadPort> {
    let handle = open_path_flags(path, GENERIC_READ, FILE_FLAG_OVERLAPPED)
        .ok_or_else(io::Error::last_os_error)?;
    let len = caps(&handle).map_or(0, |c| c.InputReportByteLength as usize);
    ReadPort::new(handle, len)
}

/// Collections of one device, waited on for their input reports. Used
/// by the thread that opened it.
pub struct Listener {
    stop: Stopper,
    ports: Vec<ReadPort>,
}

impl Listener {
    /// Opens the collections at `paths` for reading; those that do not
    /// open are left out. An error when none does.
    pub fn open(paths: &[String], stop: &Stopper) -> io::Result<Listener> {
        let mut ports = Vec::new();
        let mut last = io::Error::new(io::ErrorKind::NotFound, "no collection to listen on");
        for path in paths.iter().take(MAX_PORTS) {
            match open_port(path) {
                Ok(p) => ports.push(p),
                Err(e) => last = e,
            }
        }
        if ports.is_empty() {
            return Err(last);
        }
        Ok(Listener {
            stop: stop.clone(),
            ports,
        })
    }

    /// Waits for the next input report of any collection (`report[0]` is
    /// its id), for as long as it takes. `None` once the [`Stopper`]
    /// stopped it; an error once no collection can be read any more (the
    /// device was unplugged).
    pub fn wait(&mut self) -> io::Result<Option<Vec<u8>>> {
        loop {
            let mut failed = None;
            self.ports.retain_mut(|p| match p.start() {
                Ok(()) => true,
                Err(e) => {
                    failed = Some(e);
                    false
                }
            });
            if self.ports.is_empty() {
                return Err(failed.unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::NotConnected, "the device is gone")
                }));
            }
            let hit = ReadPort::wait_any(&self.stop.0, &self.ports, INFINITE);
            let i = hit.wrapping_sub(WAIT_OBJECT_0) as usize;
            if i > self.ports.len() {
                return Err(io::Error::last_os_error());
            }
            if i == 0 {
                return Ok(None);
            }
            match self.ports[i - 1].finish() {
                Ok(report) => return Ok(Some(report)),
                // That collection is gone; the others go on.
                Err(_) => drop(self.ports.remove(i - 1)),
            }
        }
    }
}

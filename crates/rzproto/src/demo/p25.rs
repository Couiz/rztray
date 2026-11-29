//! A simulated 90-byte report device: every request is answered OK; a write
//! is kept and answers the matching read (the same class, the id with
//! bit 7 set) of the same key; a read nothing was written for gets the
//! entry's plausible value ([`defaults`]), else its request back, the way
//! the fake device of the tests answers.
//!
//! A read's key is the start of its arguments that names what it reads
//! (a profile, a button, an LED...): [`key_len`] for the commands that
//! have one, else every argument up to the last one that is not zero.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::catalog::{DeviceInfo, P25Frame};
use crate::io::FeatureIo;
use crate::proto::p25::{Report, Status, ARGS_LEN};

mod defaults;

/// Writes kept per read command, at most this many keys each.
const KEPT: usize = 256;

struct State {
    info: &'static DeviceInfo,
    frame: P25Frame,
    /// By (class, read id): the arguments of each write, newest last.
    kept: HashMap<(u8, u8), Vec<[u8; ARGS_LEN]>>,
    pending: Option<Report>,
}

/// A simulated 90-byte report collection. Clones share one device.
#[derive(Clone)]
pub struct SimP25(Arc<Mutex<State>>);

impl SimP25 {
    pub fn new(info: &'static DeviceInfo, frame: P25Frame) -> SimP25 {
        SimP25(Arc::new(Mutex::new(State {
            info,
            frame,
            kept: HashMap::new(),
            pending: None,
        })))
    }

    fn s(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

/// How many leading arguments of a read name what it reads, for the
/// reads whose key may end in a zero (layer 0, LED 0...).
fn key_len(class: u8, id: u8) -> Option<usize> {
    Some(match (class, id) {
        // Buttons and keys: profile, id, layer.
        (0x02, 0x8c) | (0x02, 0x8d) => 3,
        // Lighting: storage, LED.
        (0x0f, 0x82) | (0x0f, 0x84) => 2,
        (0x03, 0x80..=0x83) => 2,
        // DPI stages: storage.
        (0x04, 0x86) | (0x04, 0x85) => 1,
        _ => return None,
    })
}

/// The size an answer declares when it is longer than its request (the
/// class 18 audio reads: `18/80` asks with 2 bytes and answers with 4).
/// Other answers declare the request's size.
fn answer_len(class: u8, id: u8) -> Option<u8> {
    Some(match (class, id) {
        (0x18, 0x80) => 4,
        (0x18, 0x81) => 12,
        (0x18, 0x90) => 3,
        _ => return None,
    })
}

impl State {
    /// The kept write that answers `req`, newest first.
    fn kept_for(&self, req: &Report) -> Option<[u8; ARGS_LEN]> {
        let list = self.kept.get(&(req.class, req.id))?;
        let k = key_len(req.class, req.id)
            .unwrap_or_else(|| req.args.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1));
        list.iter().rev().find(|a| a[..k] == req.args[..k]).copied()
    }

    fn keep(&mut self, req: &Report) {
        let key = (req.class, req.id | 0x80);
        let list = self.kept.entry(key).or_default();
        if let Some(k) = key_len(key.0, key.1) {
            list.retain(|a| a[..k] != req.args[..k]);
        }
        list.push(req.args);
        if list.len() > KEPT {
            list.remove(0);
        }
    }

    fn answer(&self, req: &Report) -> Report {
        let mut r = req.clone();
        r.status = Status::Ok;
        if req.id & 0x80 != 0 {
            if let Some(n) = answer_len(req.class, req.id) {
                r.size = r.size.max(n);
            }
            if let Some(a) = self.kept_for(req) {
                r.args = a;
            } else if let Some(d) = defaults::answer(self.info, req) {
                let n = d.len().min(ARGS_LEN);
                r.args[..n].copy_from_slice(&d[..n]);
            }
        }
        r
    }
}

impl FeatureIo for SimP25 {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        let mut s = self.s();
        let req = s
            .frame
            .decode(buf)
            .map_err(|e| invalid(format!("bad request: {e}")))?;
        if req.id & 0x80 == 0 {
            s.keep(&req);
        }
        s.pending = Some(req);
        Ok(())
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        let s = self.s();
        let req = s
            .pending
            .as_ref()
            .ok_or_else(|| invalid("read without a request".into()))?;
        let out = s
            .frame
            .encode(&s.answer(req))
            .map_err(|e| invalid(format!("bad answer: {e}")))?;
        if buf.len() != out.len() {
            return Err(invalid(format!(
                "read of {} bytes, the report has {}",
                buf.len(),
                out.len()
            )));
        }
        buf.copy_from_slice(&out);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::SimP25;
    use crate::cap::audio::{self, Switch};
    use crate::catalog::by_pid;
    use crate::Session;

    /// The class 18 reads answer longer than they ask: the simulated
    /// headset declares the whole answer, so its EQ preset and voice
    /// prompt read, and a write reads back.
    #[test]
    fn class_18_answers_declare_their_length() {
        let info = by_pid(0x057c).unwrap();
        let (frame, _, _) = info.p25().unwrap();
        let sim = SimP25::new(info, frame);
        let mut s = Session::with_io(info, info.link, Box::new(sim)).unwrap();
        audio::eq_preset(&mut s).unwrap();
        audio::switch(&mut s, Switch::VoicePrompts).unwrap();
        audio::set_eq_preset(&mut s, 2).unwrap();
        assert_eq!(audio::eq_preset(&mut s).unwrap(), 2);
    }
}

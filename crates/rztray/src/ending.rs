//! How the tray window ends: on Exit, on `WM_CLOSE` and when Windows ends
//! the session. rztray stops taking work, waits (a bounded time) for the
//! writes it accepted, then destroys the window. `tools/build.sh
//! --install` closes the running tray with `WM_CLOSE`; left to
//! `DefWindowProc`, that destroyed the window at once and dropped writes
//! still running.
//!
//! "Remove rztray from this PC" ends it the same way ([`Ending::Remove`]),
//! saving stopped first, and removes what rztray left once the writes are
//! done, just before the window goes. When the session ends first, the
//! removal runs there, after that wait, without a message box.
//!
//! Once the ending began, nothing opens UI again ([`admits`]): not a
//! click on the icon, not a menu command, not the "open settings" another
//! rztray sends when it is started again.
//!
//! The window procedure asks [`ending_of`] which messages are an ending
//! and hands them to [`handle`], which does the rest through [`Host`]: the
//! decisions are plain code, tested on any host.

use std::time::Duration;

/// Window messages, as Windows numbers them (checked against windows-sys
/// there).
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_QUERYENDSESSION: u32 = 0x0011;
pub const WM_ENDSESSION: u32 = 0x0016;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_COMMAND: u32 = 0x0111;
/// The tray icon's clicks (`WM_APP + 1`).
pub const WM_TRAY: u32 = 0x8001;
/// The update check's answer arrived (`WM_APP + 6`, [`crate::update`]).
pub const WM_UPDATE_CHECKED: u32 = 0x8006;
/// An install's outcome arrived (`WM_APP + 7`, [`crate::update`]).
pub const WM_UPDATE_INSTALLED: u32 = 0x8007;

#[cfg(windows)]
const _: () = {
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    assert!(WM_CLOSE == wm::WM_CLOSE);
    assert!(WM_QUERYENDSESSION == wm::WM_QUERYENDSESSION);
    assert!(WM_ENDSESSION == wm::WM_ENDSESSION);
    assert!(WM_TIMER == wm::WM_TIMER);
    assert!(WM_COMMAND == wm::WM_COMMAND);
    assert!(WM_TRAY == wm::WM_APP + 1);
    assert!(WM_UPDATE_CHECKED == wm::WM_APP + 6);
    assert!(WM_UPDATE_INSTALLED == wm::WM_APP + 7);
};

/// Exiting: looks this often whether the accepted writes are done, and
/// quits after [`EXIT_WAIT`] whatever they do.
pub const EXIT_TIMER_ID: usize = 4;
pub const EXIT_POLL: Duration = Duration::from_millis(50);
pub const EXIT_WAIT: Duration = Duration::from_secs(3);
/// Windows is ending the session: it may end the process as soon as
/// `WM_ENDSESSION` returns, so the wait is shorter and blocks.
pub const END_SESSION_WAIT: Duration = Duration::from_secs(1);
/// How often the end of the session looks at the writes.
const END_SESSION_POLL: Duration = Duration::from_millis(20);

/// What ends the tray, or moves its ending on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// `WM_CLOSE`, from outside: as Exit.
    Close,
    /// Exit in the tray menu.
    Exit,
    /// Exit that removes rztray's settings, autostart value and data
    /// folder before the window goes; confirmed in the settings window.
    Remove,
    /// The exit timer: quit now?
    Tick,
    /// `WM_QUERYENDSESSION`: the session may end.
    QueryEnd,
    /// `WM_ENDSESSION`; `ending` when it does end.
    End { ending: bool },
}

/// Which ending the message `msg` is; `None` for the others, which the
/// window procedure handles itself.
pub fn ending_of(msg: u32, wparam: usize) -> Option<Ending> {
    match msg {
        WM_CLOSE => Some(Ending::Close),
        WM_TIMER if wparam == EXIT_TIMER_ID => Some(Ending::Tick),
        WM_QUERYENDSESSION => Some(Ending::QueryEnd),
        WM_ENDSESSION => Some(Ending::End {
            ending: wparam != 0,
        }),
        _ => None,
    }
}

/// Whether the tray window still acts on `msg`. Once the ending began
/// (Exit, `WM_CLOSE`, the end of the session, a confirmed removal), the
/// icon's clicks (flyout, menu) and the commands (settings, among them a
/// second rztray's activation, refresh, autostart, Exit) are dropped: the
/// last message box still pumps messages, and the settings window would
/// open again with saving off. The update check's answer is dropped too:
/// nothing stores it once saving may have stopped. So is an install's
/// outcome: nothing is stored and no restart is asked for. That is enough
/// when the files were swapped: rztray is exiting anyway, the next start
/// runs the new `rztray.exe` and cleans up the `.old` files. A swap does
/// not start once the ending began, and one in progress is waited for
/// ([`Host::committing`]); one that broke is still reported, by the
/// ending itself ([`Host::report_broken`]). The ending's own messages go
/// on.
pub fn admits(msg: u32, h: &impl Host) -> bool {
    let ui = matches!(
        msg,
        WM_COMMAND | WM_TRAY | WM_UPDATE_CHECKED | WM_UPDATE_INSTALLED
    );
    !(ui && h.exiting_since().is_some())
}

/// What the tray window does for an ending.
pub trait Host {
    /// Stops taking work (the flyout and the settings window close, no
    /// new reads or writes start, the icon goes) and remembers when; true
    /// the first time.
    fn stop_work(&mut self) -> bool;
    /// When [`Host::stop_work`] first ran, in [`Host::now`]'s milliseconds.
    fn exiting_since(&self) -> Option<u32>;
    /// A millisecond clock that wraps (`GetTickCount`).
    fn now(&self) -> u32;
    /// Writes accepted before the work stopped that have not finished.
    fn writes_pending(&self) -> usize;
    /// The wait for the accepted writes is over, done or not: nothing is
    /// stored from here on. What the battery history handed to a worker
    /// when the work stopped and that has not been written yet is
    /// dropped. Runs before a broken swap is reported, before the
    /// removal and before the window goes.
    fn seal(&mut self);
    /// Whether an update's swap (the renames, or their roll-back) is in
    /// progress: waited for as a write is. [`Host::stop_work`] keeps a new
    /// one from starting.
    fn committing(&self) -> bool;
    /// Says what to do by hand after an update's swap that broke and was
    /// not reported yet: a message box when `boxed`, else (the session is
    /// ending) a crash-log line. Nothing is saved, nothing restarts.
    fn report_broken(&mut self, boxed: bool);
    /// Starts or stops the exit timer ([`EXIT_TIMER_ID`], every
    /// [`EXIT_POLL`]).
    fn exit_timer(&mut self, on: bool);
    /// Nothing may save rztray's settings, autostart value or crash log
    /// any more, and [`Host::remove`] runs before [`Host::destroy`].
    fn begin_removal(&mut self);
    /// Whether the user confirmed a removal whose [`Ending::Remove`] is
    /// still on its way (posted, not handled yet); true only once, and
    /// that ending then does nothing when it arrives.
    fn take_confirmation(&mut self) -> bool;
    /// Whether [`Host::begin_removal`] ran and the removal has not run
    /// yet; true only once, so that it runs once.
    fn take_removal(&mut self) -> bool;
    /// Removes what rztray left ([`crate::removal::remove`]); then says
    /// what it did when `report`.
    fn remove(&mut self, report: bool);
    /// Destroys the window: the process quits.
    fn destroy(&mut self);
    fn sleep(&mut self, d: Duration);
}

/// Whether Exit may quit `waited` ms after it began: no accepted write
/// left and no swap in progress, or waited long enough.
fn may_quit(waited: u32, busy: bool) -> bool {
    !busy || waited >= EXIT_WAIT.as_millis() as u32
}

/// Accepted writes or a swap still running.
fn busy(h: &impl Host) -> bool {
    h.writes_pending() > 0 || h.committing()
}

/// Handles an ending; returns what the window procedure returns.
pub fn handle(e: Ending, h: &mut impl Host) -> isize {
    match e {
        // The window goes once the accepted writes are written (a change
        // of several commands is not cut in half), or after EXIT_WAIT.
        Ending::Close | Ending::Exit | Ending::Remove => {
            // Saving stops before anything else, so that nothing on the
            // way out writes again what the removal deletes.
            if e == Ending::Remove {
                h.begin_removal();
            }
            if h.stop_work() {
                h.exit_timer(true);
            }
            0
        }
        Ending::Tick => {
            let now = h.now();
            let quit = h
                .exiting_since()
                .is_none_or(|t| may_quit(now.wrapping_sub(t), busy(h)));
            if quit {
                h.exit_timer(false);
                h.seal();
                h.report_broken(true);
                if h.take_removal() {
                    h.remove(true);
                }
                h.destroy();
            }
            0
        }
        Ending::QueryEnd => 1,
        // As Exit, but waiting here: the process may end when this returns.
        // A confirmed removal still to run runs here, after the wait and
        // without a message box: nothing may hold up the end of the session.
        // The session can end between the user's confirmation and its
        // `Ending::Remove` (a sent message overtakes a posted one): the
        // removal begins here then, or the process would end with
        // everything still there and autostart would bring rztray back.
        Ending::End { ending } => {
            if ending {
                if h.take_confirmation() {
                    h.begin_removal();
                }
                h.stop_work();
                let start = h.now();
                let wait = END_SESSION_WAIT.as_millis() as u32;
                while busy(h) && h.now().wrapping_sub(start) < wait {
                    h.sleep(END_SESSION_POLL);
                }
                h.seal();
                h.report_broken(false);
                if h.take_removal() {
                    h.remove(false);
                }
            }
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{Gate, WriteGuard};

    /// The tray window, with rztray's write gate and a clock of its own.
    struct Fake {
        gate: &'static Gate,
        /// The update's swaps ([`crate::update::installer::Commits`]).
        commits: &'static Gate,
        /// A broken swap not reported yet.
        broken: bool,
        since: Option<u32>,
        now: u32,
        timer: bool,
        destroyed: bool,
        removing: bool,
        /// Confirmed, its `Ending::Remove` not handled yet.
        confirmed: bool,
        /// When nothing may be stored any more, and the writes still
        /// running then.
        sealed: Option<(u32, usize)>,
        /// What happened, in order.
        log: Vec<&'static str>,
    }

    impl Host for Fake {
        fn stop_work(&mut self) -> bool {
            self.log.push("stop work");
            self.gate.close();
            self.commits.close();
            let first = self.since.is_none();
            self.since.get_or_insert(self.now);
            first
        }
        fn exiting_since(&self) -> Option<u32> {
            self.since
        }
        fn now(&self) -> u32 {
            self.now
        }
        fn writes_pending(&self) -> usize {
            self.gate.pending()
        }
        fn committing(&self) -> bool {
            self.commits.pending() > 0
        }
        fn seal(&mut self) {
            assert!(self.since.is_some(), "sealed while taking work");
            assert!(self.gate.closed(), "sealed with the gate open");
            self.sealed.get_or_insert((self.now, self.gate.pending()));
        }
        fn report_broken(&mut self, boxed: bool) {
            if std::mem::take(&mut self.broken) {
                assert!(!self.committing(), "reported with a swap running");
                self.log
                    .push(if boxed { "broken box" } else { "broken log" });
            }
        }
        fn exit_timer(&mut self, on: bool) {
            self.timer = on;
        }
        fn begin_removal(&mut self) {
            self.log.push("stop saving");
            self.removing = true;
        }
        fn take_confirmation(&mut self) -> bool {
            std::mem::take(&mut self.confirmed)
        }
        fn take_removal(&mut self) -> bool {
            std::mem::take(&mut self.removing)
        }
        fn remove(&mut self, report: bool) {
            assert!(self.sealed.is_some(), "removed before the seal");
            self.log.push("remove");
            if report {
                assert_eq!(self.gate.pending(), 0, "removed with a write running");
                self.log.push("report");
            }
        }
        fn destroy(&mut self) {
            assert!(self.sealed.is_some(), "destroyed before the seal");
            self.log.push("destroy");
            self.destroyed = true;
        }
        fn sleep(&mut self, d: Duration) {
            if self.log.last() != Some(&"wait") {
                self.log.push("wait");
            }
            self.now = self.now.wrapping_add(d.as_millis() as u32);
        }
    }

    /// A tray window just before it ends, with one accepted write
    /// running; the clock near its wrap.
    fn tray() -> (Fake, WriteGuard) {
        let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
        let write = gate.accept().unwrap();
        let fake = Fake {
            gate,
            commits: Box::leak(Box::new(Gate::new())),
            broken: false,
            since: None,
            now: u32::MAX - 500,
            timer: false,
            destroyed: false,
            removing: false,
            confirmed: false,
            sealed: None,
            log: Vec::new(),
        };
        (fake, write)
    }

    fn tick(h: &mut Fake, ms: u32) {
        h.now = h.now.wrapping_add(ms);
        let e = ending_of(WM_TIMER, EXIT_TIMER_ID).expect("the exit timer");
        assert_eq!(handle(e, h), 0);
    }

    #[test]
    fn closing_the_tray_window_drains_like_exit() {
        // Once WM_CLOSE went to DefWindowProc: the window was destroyed
        // and the process quit before accepted writes finished.
        let close = ending_of(WM_CLOSE, 0).expect("WM_CLOSE ends the tray as Exit does");
        for how in [close, Ending::Exit] {
            let (mut h, write) = tray();
            assert_eq!(handle(how, &mut h), 0);
            // No new work is taken, and the window waits.
            assert!(h.gate.accept().is_none(), "{how:?}: still taking work");
            assert!(h.timer && !h.destroyed, "{how:?}");
            // Closed again meanwhile: nothing more starts.
            h.timer = false;
            handle(how, &mut h);
            assert!(!h.timer);
            h.timer = true;
            tick(&mut h, 1000);
            assert!(!h.destroyed, "{how:?}: destroyed with a write running");
            // The write is done: the next tick ends it.
            drop(write);
            tick(&mut h, 50);
            assert!(h.destroyed && !h.timer, "{how:?}");
        }
        // A write that never finishes: the window goes at the deadline.
        let (mut h, _write) = tray();
        handle(close, &mut h);
        tick(&mut h, EXIT_WAIT.as_millis() as u32 - 1);
        assert!(!h.destroyed);
        tick(&mut h, 1);
        assert!(h.destroyed);
        // Other timers are not the ending's.
        assert_eq!(ending_of(WM_TIMER, 1), None);
        assert_eq!(ending_of(0x0002, 0), None); // WM_DESTROY: the end itself
    }

    #[test]
    fn nothing_is_stored_once_the_wait_is_over() {
        // The battery history's last write is an accepted write like any
        // other: waited for, and what is not written when the wait ends
        // is dropped. The seal comes when the wait ends, not before, and
        // before the removal and the window's end (the fake refuses
        // those unsealed).
        let since = |h: &Fake| h.now.wrapping_sub(h.since.unwrap());
        for how in [Ending::Exit, Ending::Close, Ending::Remove] {
            // Written in time: sealed with nothing running.
            let (mut h, write) = tray();
            handle(how, &mut h);
            tick(&mut h, 1000);
            assert_eq!(h.sealed, None, "{how:?}: sealed with a write running");
            drop(write);
            tick(&mut h, 50);
            assert_eq!(h.sealed, Some((h.now, 0)), "{how:?}");
            assert!(h.destroyed);
            // (The fake's removal box refuses a write still running.)
            if how == Ending::Remove {
                continue;
            }
            // Not in time: sealed at the deadline, the write cut off.
            let (mut h, _write) = tray();
            handle(how, &mut h);
            tick(&mut h, EXIT_WAIT.as_millis() as u32 - 1);
            assert_eq!(h.sealed, None, "{how:?}: sealed before the deadline");
            tick(&mut h, 1);
            assert_eq!(h.sealed, Some((h.now, 1)), "{how:?}");
            assert_eq!(since(&h), EXIT_WAIT.as_millis() as u32);
            assert!(h.destroyed);
        }
        // The end of the session: after its shorter wait, before it
        // returns.
        let end = Ending::End { ending: true };
        let (mut h, _write) = tray();
        h.confirmed = true;
        handle(end, &mut h);
        let (at, running) = h.sealed.expect("not sealed when the session ended");
        assert_eq!(running, 1);
        assert_eq!(at, h.now);
        assert!(since(&h) >= END_SESSION_WAIT.as_millis() as u32);
        assert_eq!(h.log, ["stop saving", "stop work", "wait", "remove"]);
        let (mut h, write) = tray();
        drop(write);
        handle(end, &mut h);
        assert_eq!(h.sealed, Some((h.now, 0)));
        // Only asked, or called off: nothing is sealed, work goes on.
        let (mut h, _write) = tray();
        handle(Ending::QueryEnd, &mut h);
        handle(Ending::End { ending: false }, &mut h);
        assert_eq!(h.sealed, None);
    }

    #[test]
    fn removing_stops_saving_then_drains_then_removes() {
        let (mut h, write) = tray();
        assert_eq!(handle(Ending::Remove, &mut h), 0);
        assert!(h.gate.accept().is_none() && h.timer && !h.destroyed);
        // A write still running: nothing is removed yet.
        tick(&mut h, 1000);
        assert_eq!(h.log, ["stop saving", "stop work"]);
        drop(write);
        tick(&mut h, 50);
        assert_eq!(
            h.log,
            ["stop saving", "stop work", "remove", "report", "destroy"]
        );
        assert!(!h.timer);
        // Exit and WM_CLOSE remove nothing.
        for how in [Ending::Exit, Ending::Close] {
            let (mut h, write) = tray();
            handle(how, &mut h);
            drop(write);
            tick(&mut h, 50);
            assert_eq!(h.log, ["stop work", "destroy"], "{how:?}");
        }
    }

    #[test]
    fn the_end_of_the_session_removes_once_if_confirmed() {
        let end = Ending::End { ending: true };
        // Confirmed, then the session ends before the drain is done: the
        // removal runs after the bounded wait, with no message box.
        let (mut h, _write) = tray();
        handle(Ending::Remove, &mut h);
        tick(&mut h, 1000);
        let start = h.now;
        handle(end, &mut h);
        assert_eq!(
            h.log,
            ["stop saving", "stop work", "stop work", "wait", "remove"]
        );
        let waited = h.now.wrapping_sub(start);
        assert!(waited >= END_SESSION_WAIT.as_millis() as u32, "{waited}");
        // At most once: not again at a later tick, nor a second end.
        handle(end, &mut h);
        tick(&mut h, EXIT_WAIT.as_millis() as u32);
        assert_eq!(h.log.iter().filter(|&&l| l == "remove").count(), 1);
        assert!(h.destroyed && !h.log.contains(&"report"));
        // Removed by the exit timer first (its message box up): the end of
        // the session does not remove again.
        let (mut h, write) = tray();
        handle(Ending::Remove, &mut h);
        drop(write);
        tick(&mut h, 50);
        handle(end, &mut h);
        assert_eq!(
            h.log,
            [
                "stop saving",
                "stop work",
                "remove",
                "report",
                "destroy",
                "stop work"
            ]
        );
        // Confirmed, and the session ends before the confirmation's own
        // ending was handled: saving stops first and the removal runs,
        // once; the ending that arrives later finds nothing to do.
        let (mut h, _write) = tray();
        h.confirmed = true;
        handle(end, &mut h);
        assert_eq!(h.log, ["stop saving", "stop work", "wait", "remove"]);
        assert!(!h.take_confirmation());
        handle(end, &mut h);
        assert_eq!(h.log.iter().filter(|&&l| l == "remove").count(), 1);
        // A session end that is called off takes no confirmation: the
        // removal still runs the ordinary way.
        let (mut h, _write) = tray();
        h.confirmed = true;
        handle(Ending::End { ending: false }, &mut h);
        assert!(h.log.is_empty() && h.confirmed);
        // No removal confirmed: as before, nothing removed.
        let (mut h, _write) = tray();
        handle(end, &mut h);
        assert_eq!(h.log, ["stop work", "wait"]);
        let (mut h, _write) = tray();
        handle(Ending::Exit, &mut h);
        handle(end, &mut h);
        assert_eq!(h.log, ["stop work", "stop work", "wait"]);
    }

    #[test]
    fn nothing_opens_ui_once_the_ending_began() {
        // What opens UI: the icon's clicks and the commands, among them
        // the "open settings" a second rztray posts.
        let ui = [WM_TRAY, WM_COMMAND, WM_UPDATE_CHECKED, WM_UPDATE_INSTALLED];
        // What the ending itself needs.
        let ending = [
            WM_TIMER,
            WM_CLOSE,
            WM_QUERYENDSESSION,
            WM_ENDSESSION,
            0x0002,
        ];
        let ends = [
            Ending::Exit,
            Ending::Close,
            Ending::Remove,
            Ending::End { ending: true },
        ];
        for how in ends {
            let (mut h, _write) = tray();
            for m in ui.iter().chain(&ending) {
                assert!(admits(*m, &h), "{how:?}: {m:#x} refused while running");
            }
            handle(how, &mut h);
            for m in ui {
                assert!(!admits(m, &h), "{how:?}: {m:#x} still opens UI");
            }
            for m in ending {
                assert!(admits(m, &h), "{how:?}: {m:#x} refused while ending");
            }
        }
        // Only asked whether the session may end: still running.
        let (mut h, _write) = tray();
        handle(Ending::QueryEnd, &mut h);
        handle(Ending::End { ending: false }, &mut h);
        assert!(ui.iter().all(|&m| admits(m, &h)));
    }

    #[test]
    fn no_swap_starts_once_the_ending_began() {
        use crate::update::installer::Commits;
        use crate::update::swap::Swapped;
        let v = crate::update::parse_version("9.0.0").unwrap();
        for how in [
            Ending::Exit,
            Ending::Close,
            Ending::Remove,
            Ending::End { ending: true },
        ] {
            let (mut h, write) = tray();
            drop(write);
            let c = Commits {
                gate: h.commits,
                broken: Box::leak(Box::new(std::sync::Mutex::new(None))),
            };
            // Still running: the swap runs.
            assert!(c.commit(&v, "F", &mut || Swapped::Done(vec![])).is_some());
            handle(how, &mut h);
            let mut ran = false;
            let r = c.commit(&v, "F", &mut || {
                ran = true;
                Swapped::Done(vec![])
            });
            assert!(r.is_none() && !ran, "{how:?}: swapped while ending");
        }
    }

    #[test]
    fn the_ending_waits_for_a_swap_in_progress() {
        for how in [Ending::Exit, Ending::Close, Ending::Remove] {
            let (mut h, write) = tray();
            drop(write);
            let swap = h.commits.accept().unwrap();
            handle(how, &mut h);
            tick(&mut h, 1000);
            assert!(!h.destroyed, "{how:?}: destroyed between two renames");
            assert!(!h.log.contains(&"remove"), "{how:?}");
            drop(swap);
            tick(&mut h, 50);
            assert!(h.destroyed, "{how:?}");
        }
        // Bounded: a swap that never ends does not hold the exit.
        let (mut h, write) = tray();
        drop(write);
        let _swap = h.commits.accept().unwrap();
        handle(Ending::Exit, &mut h);
        tick(&mut h, EXIT_WAIT.as_millis() as u32 - 1);
        assert!(!h.destroyed);
        tick(&mut h, 1);
        assert!(h.destroyed);
        // The end of the session waits here, as long as for writes.
        let (mut h, write) = tray();
        drop(write);
        let _swap = h.commits.accept().unwrap();
        let start = h.now;
        handle(Ending::End { ending: true }, &mut h);
        let waited = h.now.wrapping_sub(start);
        assert!(waited >= END_SESSION_WAIT.as_millis() as u32, "{waited}");
        assert!(waited < (END_SESSION_WAIT + END_SESSION_POLL * 2).as_millis() as u32);
        // Nothing in progress: no wait at all.
        let (mut h, write) = tray();
        drop(write);
        let start = h.now;
        handle(Ending::End { ending: true }, &mut h);
        assert_eq!(h.now, start);
    }

    #[test]
    fn a_broken_swap_is_reported_after_the_ending_began() {
        // Exit (or WM_CLOSE): the install's outcome is dropped (nothing
        // stored, no restart), the box shows before the window goes.
        for how in [Ending::Exit, Ending::Close] {
            let (mut h, write) = tray();
            h.broken = true;
            handle(how, &mut h);
            assert!(!admits(WM_UPDATE_INSTALLED, &h));
            drop(write);
            tick(&mut h, 50);
            assert_eq!(h.log, ["stop work", "broken box", "destroy"], "{how:?}");
        }
        // A removal: the box too, then the removal.
        let (mut h, write) = tray();
        h.broken = true;
        handle(Ending::Remove, &mut h);
        drop(write);
        tick(&mut h, 50);
        assert_eq!(
            h.log,
            [
                "stop saving",
                "stop work",
                "broken box",
                "remove",
                "report",
                "destroy"
            ]
        );
        // The end of the session: a crash-log line, no box; once.
        let (mut h, write) = tray();
        h.broken = true;
        drop(write);
        handle(Ending::End { ending: true }, &mut h);
        handle(Ending::End { ending: true }, &mut h);
        tick(&mut h, 50);
        assert_eq!(h.log, ["stop work", "broken log", "stop work", "destroy"]);
        // Nothing broken: nothing reported.
        let (mut h, write) = tray();
        drop(write);
        handle(Ending::Exit, &mut h);
        tick(&mut h, 50);
        assert_eq!(h.log, ["stop work", "destroy"]);
    }

    #[test]
    fn the_end_of_the_session_waits_for_writes_here() {
        let end = ending_of(WM_ENDSESSION, 1).unwrap();
        assert_eq!(ending_of(WM_QUERYENDSESSION, 0), Some(Ending::QueryEnd));
        let (mut h, _write) = tray();
        assert_eq!(handle(Ending::QueryEnd, &mut h), 1);
        assert!(h.gate.accept().is_some(), "only asked: work goes on");
        // A write that never finishes: it stops taking work and waits, up
        // to END_SESSION_WAIT, before it returns.
        let start = h.now;
        assert_eq!(handle(end, &mut h), 0);
        assert!(h.gate.accept().is_none());
        let waited = h.now.wrapping_sub(start);
        assert!(waited >= END_SESSION_WAIT.as_millis() as u32, "{waited}");
        assert!(waited < (END_SESSION_WAIT + END_SESSION_POLL * 2).as_millis() as u32);
        // Not ending after all: nothing happens.
        let (mut h, _write) = tray();
        handle(ending_of(WM_ENDSESSION, 0).unwrap(), &mut h);
        assert!(h.gate.accept().is_some() && h.since.is_none());
    }
}

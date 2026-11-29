//! "Remove rztray from this PC": what rztray left on the machine goes,
//! then it quits. That is its autostart value (`rztray` under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), its settings
//! key (`HKCU\Software\rztray`) and its data folder
//! (`%LOCALAPPDATA%\rztray`) with the crash logs in it ([`LOG_FILES`]:
//! `crash.log`, and `crash-demo.log`, which the demo build writes to the
//! same folder; both are rztray's) and the battery histories
//! (`battery-<16 hex digits>.rzb`, one per device, and the `.tmp` a
//! rewrite may have left: [`crate::history::is_file_name`]). The folder
//! holding the exes is not rztray's to delete (it cannot delete itself),
//! and the settings kept in the devices stay there.
//!
//! The data folder goes only as far as it holds those files: anything
//! else in it, or a link in their place, is left with the folder and
//! reported. A file goes only when its whole name is one rztray gives its
//! own, and no link is followed.
//!
//! The decisions are plain code over [`System`], tested here with a fake;
//! the Windows side is `platform::RemovalSystem`. The exit around it (stop
//! saving, drain the accepted writes, then remove, then quit) is
//! `ending`'s.

pub use crate::crashlog::LOG_FILES;

/// What is in the data folder, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// A link or another reparse point, file or folder: never followed.
    Link,
}

/// The data folder as found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Folder {
    Missing,
    /// Where it is cannot be told (`%LOCALAPPDATA%` is not a full path):
    /// nothing is looked for, and the report says so.
    Unknown,
    /// The folder is itself a link: left alone.
    Link,
    Entries(Vec<(String, Kind)>),
}

/// The registry and the file system as the removal uses them. Each call
/// does one thing; `Ok(false)` when there was nothing to remove.
pub trait System {
    /// Deletes the value `rztray` in the Run key, whatever it points to.
    fn remove_autostart(&mut self) -> Result<bool, String>;
    /// Deletes `HKCU\Software\rztray` and everything under it.
    fn remove_settings(&mut self) -> Result<bool, String>;
    /// Lists the data folder, without following links.
    fn data_folder(&mut self) -> Result<Folder, String>;
    /// Deletes the file `name` in the data folder (never a link's target).
    fn remove_file(&mut self, name: &str) -> Result<(), String>;
    /// Deletes the data folder, which must be empty.
    fn remove_folder(&mut self) -> Result<(), String>;
}

/// One thing the removal deals with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Autostart,
    Settings,
    /// A crash log or a battery history, by name.
    File(String),
    Folder,
}

/// What the removal did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub removed: Vec<Item>,
    /// What could not be removed, and why.
    pub failed: Vec<(Item, String)>,
    /// What was left in the data folder as not rztray's; the folder stays
    /// with it.
    pub kept: Vec<String>,
    /// The data folder is a link: left alone, not looked into.
    pub link: bool,
    /// The data folder could not be told: its crash logs, if any, stay.
    pub no_folder: bool,
}

impl Report {
    /// Nothing was there to remove, nothing failed and nothing was kept.
    pub fn nothing(&self) -> bool {
        self.removed.is_empty()
            && self.failed.is_empty()
            && self.kept.is_empty()
            && !self.link
            && !self.no_folder
    }

    /// Something failed, or could not be looked at.
    pub fn incomplete(&self) -> bool {
        !self.failed.is_empty() || self.no_folder
    }
}

/// Removes what rztray left: the autostart value, the settings key, then
/// the crash logs, the battery histories and their folder. A failure is reported and the rest is
/// still removed.
pub fn remove(sys: &mut impl System) -> Report {
    let mut r = Report::default();
    let note = |r: &mut Report, item: Item, res: Result<bool, String>| match res {
        Ok(true) => r.removed.push(item),
        Ok(false) => {}
        Err(e) => r.failed.push((item, e)),
    };
    let res = sys.remove_autostart();
    note(&mut r, Item::Autostart, res);
    let res = sys.remove_settings();
    note(&mut r, Item::Settings, res);
    let entries = match sys.data_folder() {
        Ok(Folder::Missing) => return r,
        Ok(Folder::Unknown) => {
            r.no_folder = true;
            return r;
        }
        Ok(Folder::Link) => {
            r.link = true;
            return r;
        }
        Ok(Folder::Entries(e)) => e,
        Err(e) => {
            r.failed.push((Item::Folder, e));
            return r;
        }
    };
    let mut emptied = true;
    for (name, kind) in entries {
        // Matched name by name, case-insensitively as Windows does.
        let ours = LOG_FILES.iter().any(|f| f.eq_ignore_ascii_case(&name))
            || crate::history::is_file_name(&name);
        match (ours, kind) {
            (true, Kind::File) => match sys.remove_file(&name) {
                Ok(()) => r.removed.push(Item::File(name)),
                Err(e) => {
                    emptied = false;
                    r.failed.push((Item::File(name), e));
                }
            },
            _ => {
                emptied = false;
                r.kept.push(name);
            }
        }
    }
    if emptied {
        let res = sys.remove_folder().map(|()| true);
        note(&mut r, Item::Folder, res);
    }
    r
}

/// What the Remove button does once clicked.
pub trait Prompt {
    /// Asks, Cancel by default; true to go on.
    fn confirm(&mut self) -> bool;
    /// The demo's only answer: it has nothing to remove.
    fn demo_notice(&mut self);
    /// Starts the exit that removes ([`crate::ending::Ending::Remove`]).
    fn begin(&mut self);
}

/// The Remove button: the demo only says it has nothing to remove; rztray
/// asks first.
pub fn click(demo: bool, p: &mut impl Prompt) {
    if demo {
        p.demo_notice();
    } else if p.confirm() {
        p.begin();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine in memory: what is there, what fails, and every call.
    #[derive(Default)]
    struct Fake {
        run: bool,
        key: bool,
        folder: Option<Folder>,
        fail: Vec<&'static str>,
        calls: Vec<String>,
    }

    impl Fake {
        fn all() -> Fake {
            Fake {
                run: true,
                key: true,
                folder: Some(Folder::Entries(vec![
                    ("crash.log".into(), Kind::File),
                    ("crash-demo.log".into(), Kind::File),
                ])),
                ..Fake::default()
            }
        }

        fn step(&mut self, what: &str) -> Result<(), String> {
            self.calls.push(what.to_string());
            if self.fail.contains(&what.split(' ').next().unwrap()) {
                Err(format!("{what}: access denied"))
            } else {
                Ok(())
            }
        }

        fn entries(&mut self) -> &mut Vec<(String, Kind)> {
            match &mut self.folder {
                Some(Folder::Entries(e)) => e,
                _ => panic!("no folder"),
            }
        }
    }

    impl System for Fake {
        fn remove_autostart(&mut self) -> Result<bool, String> {
            self.step("run")?;
            Ok(std::mem::take(&mut self.run))
        }
        fn remove_settings(&mut self) -> Result<bool, String> {
            self.step("key")?;
            Ok(std::mem::take(&mut self.key))
        }
        fn data_folder(&mut self) -> Result<Folder, String> {
            self.step("list")?;
            Ok(self.folder.clone().unwrap_or(Folder::Missing))
        }
        fn remove_file(&mut self, name: &str) -> Result<(), String> {
            self.step(&format!("file {name}"))?;
            let e = self.entries();
            let at = e.iter().position(|(n, _)| n == name).expect("listed");
            assert_eq!(e[at].1, Kind::File, "{name} is not a file");
            e.remove(at);
            Ok(())
        }
        fn remove_folder(&mut self) -> Result<(), String> {
            self.step("folder")?;
            assert!(self.entries().is_empty(), "the folder is not empty");
            self.folder = None;
            Ok(())
        }
    }

    fn file(n: &str) -> Item {
        Item::File(n.into())
    }

    #[test]
    fn everything_there_is_removed_and_reported() {
        let mut m = Fake::all();
        let r = remove(&mut m);
        assert_eq!(
            r.removed,
            [
                Item::Autostart,
                Item::Settings,
                file("crash.log"),
                file("crash-demo.log"),
                Item::Folder
            ]
        );
        assert!(r.failed.is_empty() && r.kept.is_empty() && !r.nothing());
        assert!(!m.run && !m.key && m.folder.is_none());
        // The registry first, then the logs one by one, then the folder.
        assert_eq!(
            m.calls,
            [
                "run",
                "key",
                "list",
                "file crash.log",
                "file crash-demo.log",
                "folder"
            ]
        );
        // Once more: nothing left.
        assert!(remove(&mut m).nothing());
    }

    #[test]
    fn nothing_there_is_nothing_to_remove() {
        let mut m = Fake::default();
        let r = remove(&mut m);
        assert!(r.nothing(), "{r:?}");
        assert_eq!(m.calls, ["run", "key", "list"]);
        // An empty folder is rztray's and goes.
        let mut m = Fake {
            folder: Some(Folder::Entries(vec![])),
            ..Fake::default()
        };
        assert_eq!(remove(&mut m).removed, [Item::Folder]);
    }

    #[test]
    fn a_data_folder_that_cannot_be_told_is_reported() {
        let mut m = Fake {
            folder: Some(Folder::Unknown),
            ..Fake::all()
        };
        let r = remove(&mut m);
        assert_eq!(r.removed, [Item::Autostart, Item::Settings]);
        assert!(r.no_folder && r.incomplete() && !r.nothing(), "{r:?}");
        assert_eq!(m.calls, ["run", "key", "list"]);
        // Even with nothing else there, it is not "nothing to remove".
        let mut m = Fake {
            folder: Some(Folder::Unknown),
            ..Fake::default()
        };
        let r = remove(&mut m);
        assert!(!r.nothing() && r.incomplete(), "{r:?}");
        assert!(!remove(&mut Fake::all()).incomplete());
    }

    #[test]
    fn what_is_not_rztrays_stays_with_the_folder() {
        let mut m = Fake::all();
        m.entries().extend([
            ("notes.txt".into(), Kind::File),
            ("sub".into(), Kind::Folder),
        ]);
        // A link named like a log is not followed nor deleted.
        m.entries()[0].1 = Kind::Link;
        let r = remove(&mut m);
        assert_eq!(
            r.removed,
            [Item::Autostart, Item::Settings, file("crash-demo.log")]
        );
        assert_eq!(r.kept, ["crash.log", "notes.txt", "sub"]);
        assert!(r.failed.is_empty());
        assert!(!m.calls.iter().any(|c| c == "folder"), "{:?}", m.calls);
        assert_eq!(m.entries().len(), 3);
        // A data folder that is itself a link is not looked into.
        let mut m = Fake {
            folder: Some(Folder::Link),
            ..Fake::all()
        };
        let r = remove(&mut m);
        assert_eq!(r.removed, [Item::Autostart, Item::Settings]);
        assert!(r.link && r.kept.is_empty());
        assert_eq!(m.calls, ["run", "key", "list"]);
        // Names match as Windows matches them.
        let mut m = Fake {
            folder: Some(Folder::Entries(vec![("CRASH.LOG".into(), Kind::File)])),
            ..Fake::default()
        };
        assert_eq!(remove(&mut m).removed, [file("CRASH.LOG"), Item::Folder]);
    }

    #[test]
    fn a_failure_is_reported_and_the_rest_still_removed() {
        let mut m = Fake {
            fail: vec!["run"],
            ..Fake::all()
        };
        let r = remove(&mut m);
        assert_eq!(r.failed, [(Item::Autostart, "run: access denied".into())]);
        assert_eq!(r.removed.len(), 4);
        assert!(m.run && !m.key && m.folder.is_none());

        // Logs that cannot be deleted keep the folder.
        let mut m = Fake {
            fail: vec!["key", "file"],
            ..Fake::all()
        };
        let r = remove(&mut m);
        assert_eq!(r.removed, [Item::Autostart]);
        assert_eq!(r.failed.len(), 3);
        assert_eq!(r.failed[0].0, Item::Settings);
        assert_eq!(r.failed[1].0, file("crash.log"));
        assert!(!m.calls.iter().any(|c| c == "folder"));

        // A folder that cannot be listed or deleted.
        for step in ["list", "folder"] {
            let mut m = Fake {
                fail: vec![step],
                ..Fake::all()
            };
            let r = remove(&mut m);
            assert_eq!(r.failed.len(), 1, "{step}");
            assert_eq!(r.failed[0].0, Item::Folder, "{step}");
            assert!(r.removed.contains(&Item::Settings), "{step}");
        }
    }

    #[test]
    fn the_battery_histories_go_with_the_logs() {
        let key = crate::history::Key::of_serial(0x00e5, "PM2412H12345678");
        let (history, temp) = (key.file_name(), key.temp_name());
        let other = crate::history::Key::of_serial(0x025a, "XY1234").file_name();
        let mut m = Fake::all();
        m.entries().extend([
            (history.clone(), Kind::File),
            (temp.clone(), Kind::File),
            (other.to_uppercase(), Kind::File),
        ]);
        let r = remove(&mut m);
        assert_eq!(
            r.removed,
            [
                Item::Autostart,
                Item::Settings,
                file("crash.log"),
                file("crash-demo.log"),
                file(&history),
                file(&temp),
                file(&other.to_uppercase()),
                Item::Folder
            ]
        );
        assert!(r.kept.is_empty() && r.failed.is_empty());
        assert!(m.folder.is_none(), "the folder stayed");

        // A file that only looks like one, a folder or a link of that
        // name: not rztray's, and the data folder stays with them.
        let mut m = Fake::all();
        m.entries().extend([
            (history.clone(), Kind::File),
            ("battery-notes.rzb".into(), Kind::File),
            (format!("{history}.bak"), Kind::File),
            (other.clone(), Kind::Link),
            (temp.clone(), Kind::Folder),
        ]);
        let r = remove(&mut m);
        assert!(r.removed.contains(&file(&history)));
        assert_eq!(
            r.kept,
            [
                "battery-notes.rzb".to_string(),
                format!("{history}.bak"),
                other,
                temp
            ]
        );
        assert!(!r.removed.contains(&Item::Folder));
        assert!(!m.calls.iter().any(|c| c == "folder"), "{:?}", m.calls);

        // A history that cannot be deleted is reported and keeps the
        // folder.
        let mut m = Fake {
            fail: vec!["file"],
            folder: Some(Folder::Entries(vec![(history.clone(), Kind::File)])),
            ..Fake::default()
        };
        let r = remove(&mut m);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].0, file(&history));
        assert!(r.incomplete());
    }

    /// The button, as the window sees it.
    #[derive(Default)]
    struct Button {
        answer: bool,
        calls: Vec<&'static str>,
    }

    impl Prompt for Button {
        fn confirm(&mut self) -> bool {
            self.calls.push("confirm");
            self.answer
        }
        fn demo_notice(&mut self) {
            self.calls.push("demo");
        }
        fn begin(&mut self) {
            self.calls.push("begin");
        }
    }

    #[test]
    fn the_demo_removes_nothing() {
        for answer in [true, false] {
            let mut b = Button {
                answer,
                ..Button::default()
            };
            click(true, &mut b);
            assert_eq!(b.calls, ["demo"], "the demo asked or began");
        }
        let mut b = Button::default();
        click(false, &mut b);
        assert_eq!(b.calls, ["confirm"], "cancelled");
        let mut b = Button {
            answer: true,
            ..Button::default()
        };
        click(false, &mut b);
        assert_eq!(b.calls, ["confirm", "begin"]);
    }
}

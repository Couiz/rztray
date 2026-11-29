//! The demo (feature `demo`, never in release builds): rztray with
//! simulated devices instead of the connected ones, to see its window for
//! devices that are not here (rzproto's `demo` module simulates them).
//!
//! `rztray --demo <devices> [--lang en|pl] [--theme dark|light]
//! [--shots <dir> [--width <px>] [--dpi <dpi>] [--now <seconds>]
//! [--bench <paints> | --check-hover]]`, where `<devices>` is a preset (`all-pages`, `audio`:
//! `rzproto::demo::PRESETS`) or PIDs in hex (`00E5,025A`), or both. A
//! build with the feature is the demo only: without `--demo` it shows
//! the usage and exits. Without `--shots` it runs as the tray app
//! beside a real rztray: its own window class (so neither finds the other
//! as "already running"), "DEMO" in its titles and tooltip, and none of
//! rztray's stored settings touched: the language, the icon choice and
//! "Start with Windows" live in memory only. With `--shots` it shows
//! nothing: it renders every page of every device's settings, and each
//! device's flyout, into BMP files in `<dir>` and exits
//! ([`crate::settings::take_shots`]), the pages `--width` 96-DPI pixels
//! wide instead of the window's default, to see them as a narrow or a
//! wide window lays them out, drawn for a screen of `--dpi` instead of
//! 96, and with the clock at `--now` (seconds since 1970) instead of the
//! present, so that two runs draw the same battery charts. With
//! `--bench` it writes no pictures: it paints every page that many times
//! as the window does and writes how long a paint took to
//! `<dir>\bench.txt`. With `--check-hover` it writes none either: it
//! moves the pointer over every control of every page and of every
//! flyout and checks that the part of the window this repaints leaves
//! the window as a paint of all of it would (`<dir>\check.txt`; a
//! difference is an error). An error, of the arguments too,
//! goes to `<dir>\error.txt` and stderr instead of a message box (to
//! stderr only when the command line names no folder).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, AtomicU8, Ordering};
use std::sync::Mutex;

/// What the command line asked for.
pub struct Args {
    pub pids: Vec<u16>,
    pub shots: Option<PathBuf>,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
/// 0: the system's theme; 1 dark; 2 light.
static THEME: AtomicU8 = AtomicU8::new(0);
/// The width of the screenshots' pages, in 96-DPI pixels; 0: the
/// window's default.
static WIDTH: AtomicI32 = AtomicI32::new(0);
/// What `--width` takes: from the window's narrowest layout to a wide
/// screen.
const WIDTHS: std::ops::RangeInclusive<i32> = 800..=3840;
/// The DPI the screenshots are drawn for; 0: 96.
static DPI: AtomicU32 = AtomicU32::new(0);
/// What `--dpi` takes: 100 % to 400 %.
const DPIS: std::ops::RangeInclusive<u32> = 96..=384;
/// The time the demo's clock stands at, in seconds since 1970; 0: it
/// runs.
static NOW: AtomicI64 = AtomicI64::new(0);
/// How often `--bench` paints each page; 0: screenshots.
static BENCH: AtomicU32 = AtomicU32::new(0);
/// `--check-hover`: no screenshots, the check of what a moving pointer
/// repaints.
static CHECK: AtomicBool = AtomicBool::new(false);
static AUTOSTART: AtomicBool = AtomicBool::new(false);
/// rztray's stored settings, in memory for the demo.
static SETTINGS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The command line, with the presets rzproto knows.
fn usage() -> String {
    let presets: Vec<&str> = rzproto::demo::PRESETS.iter().map(|(n, _)| *n).collect();
    format!(
        "rztray-demo --demo <{} | PIDs in hex, comma-separated> \
         [--lang en|pl] [--theme dark|light] \
         [--shots <folder> [--width <pixels>] [--dpi <dpi>] [--now <seconds since 1970>] \
         [--bench <paints> | --check-hover]]",
        presets.join(" | ")
    )
}

/// Whether the command line asks for screenshots, also one [`from_args`]
/// refuses: then nobody is there to close a message box.
pub fn shots_asked(args: &[String]) -> bool {
    args.iter().any(|a| a == "--shots")
}

/// The folder after `--shots`, also on a command line [`from_args`]
/// refuses: where its error goes. None when another option follows
/// `--shots` instead of a folder.
pub fn shots_dir(args: &[String]) -> Option<PathBuf> {
    let at = args.iter().position(|a| a == "--shots")?;
    args.get(at + 1)
        .filter(|v| !v.starts_with("--"))
        .map(PathBuf::from)
}

/// Reads the command line. A build with the demo runs nothing else, so
/// one without `--demo` is an error like any other.
pub fn from_args(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let usage = usage();
    let args: Vec<String> = args.collect();
    if !args.iter().any(|a| a == "--demo") {
        return Err(format!(
            "this build is the demo only: it needs --demo\n\n{usage}"
        ));
    }
    let mut pids = None;
    let mut shots = None;
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        // An option is never a value: `--shots --demo x` names no folder.
        let mut value = || {
            it.next()
                .filter(|v| !v.starts_with("--"))
                .ok_or_else(|| format!("{a} needs a value\n\n{usage}"))
        };
        match a.as_str() {
            "--demo" => pids = Some(rzproto::demo::parse(&value()?)?),
            "--shots" => shots = Some(PathBuf::from(value()?)),
            "--lang" => {
                let v = value()?;
                if !matches!(v.as_str(), "en" | "pl") {
                    return Err(format!("--lang takes en or pl\n\n{usage}"));
                }
                // `ui::LANGUAGE_VALUE`.
                save_setting("Language", Some(&v));
            }
            "--theme" => {
                let v = value()?;
                let t = match v.as_str() {
                    "dark" => 1,
                    "light" => 2,
                    _ => return Err(format!("--theme takes dark or light\n\n{usage}")),
                };
                THEME.store(t, Ordering::Relaxed);
            }
            "--width" => {
                let v = value()?;
                match v.parse::<i32>() {
                    Ok(w) if WIDTHS.contains(&w) => WIDTH.store(w, Ordering::Relaxed),
                    _ => {
                        return Err(format!(
                            "--width takes {} to {}\n\n{usage}",
                            WIDTHS.start(),
                            WIDTHS.end()
                        ))
                    }
                }
            }
            "--dpi" => match value()?.parse::<u32>() {
                Ok(d) if DPIS.contains(&d) => DPI.store(d, Ordering::Relaxed),
                _ => {
                    return Err(format!(
                        "--dpi takes {} to {}\n\n{usage}",
                        DPIS.start(),
                        DPIS.end()
                    ))
                }
            },
            "--now" => match value()?.parse::<i64>() {
                Ok(at) if at > 0 => NOW.store(at, Ordering::Relaxed),
                _ => return Err(format!("--now takes seconds since 1970\n\n{usage}")),
            },
            "--check-hover" => CHECK.store(true, Ordering::Relaxed),
            "--bench" => match value()?.parse::<u32>() {
                Ok(n) if (1..=100_000).contains(&n) => BENCH.store(n, Ordering::Relaxed),
                _ => return Err(format!("--bench takes 1 to 100000\n\n{usage}")),
            },
            _ => return Err(format!("unknown argument {a}\n\n{usage}")),
        }
    }
    // `--demo` was there, but as another option's value.
    let pids = pids.ok_or_else(|| format!("--demo needs its devices\n\n{usage}"))?;
    Ok(Args { pids, shots })
}

/// Starts the simulated devices; from now on rztray sees only them.
pub fn start(args: &Args) -> Result<(), String> {
    rzproto::demo::start(&args.pids)?;
    RUNNING.store(true, Ordering::Relaxed);
    Ok(())
}

/// Whether this is the demo.
pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// The width asked for on the command line for the screenshots' pages.
pub fn shot_width() -> Option<i32> {
    Some(WIDTH.load(Ordering::Relaxed)).filter(|w| *w > 0)
}

/// The DPI asked for on the command line for the screenshots.
pub fn shot_dpi() -> u32 {
    match DPI.load(Ordering::Relaxed) {
        0 => 96,
        d => d,
    }
}

/// The time the command line stopped the demo's clock at.
pub fn fixed_now() -> Option<i64> {
    Some(NOW.load(Ordering::Relaxed)).filter(|at| *at > 0)
}

/// How often the command line asked each page to be painted, instead of
/// the screenshots.
pub fn bench() -> Option<u32> {
    Some(BENCH.load(Ordering::Relaxed)).filter(|n| *n > 0)
}

/// Whether the command line asked for the check of what a moving
/// pointer repaints, instead of the screenshots.
pub fn check_hover() -> bool {
    CHECK.load(Ordering::Relaxed)
}

/// The theme asked for on the command line: `Some(dark)`.
pub fn dark_theme() -> Option<bool> {
    match THEME.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn settings() -> std::sync::MutexGuard<'static, Vec<(String, String)>> {
    SETTINGS.lock().unwrap_or_else(|e| e.into_inner())
}

/// One of rztray's stored settings, as the demo keeps them.
pub fn setting(name: &str) -> Option<String> {
    settings()
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.clone())
}

pub fn save_setting(name: &str, value: Option<&str>) {
    let mut s = settings();
    s.retain(|(n, _)| n != name);
    if let Some(v) = value {
        s.push((name.to_string(), v.to_string()));
    }
}

/// "Start with Windows", which the demo only pretends to set.
pub fn autostart() -> bool {
    AUTOSTART.load(Ordering::Relaxed)
}

pub fn set_autostart(on: bool) {
    AUTOSTART.store(on, Ordering::Relaxed);
}

/// The tooltip's lines, under a first one that says this is the demo.
pub fn tooltip(lines: Vec<String>) -> Vec<String> {
    if !running() {
        return lines;
    }
    std::iter::once("DEMO".to_string()).chain(lines).collect()
}

/// The window title and message box caption.
pub const APP_NAME: &str = "rztray DEMO (simulated devices)";

/// The name of a screenshot: `mouse-basilisk-v4-pro-performance`.
pub fn shot_name(info: Option<&rzproto::DeviceInfo>, what: &str) -> String {
    let (category, name) = match info {
        Some(i) => (format!("{:?}", i.category), i.name.to_string()),
        None => ("other".into(), "unknown".into()),
    };
    let name = name.strip_prefix("Razer ").unwrap_or(&name).to_string();
    slug(&format!("{category}-{name}-{what}"))
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Result<Args, String> {
        from_args(s.split_whitespace().map(String::from))
    }

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn reads_the_command_line() {
        // Without --demo it does not run: the usage, naming every preset.
        for line in ["", "--shots C:\\x", "--lang pl"] {
            let e = args(line).err().unwrap();
            assert!(e.contains("needs --demo"), "{e}");
            for (preset, _) in rzproto::demo::PRESETS {
                assert!(e.contains(preset), "{e}");
            }
        }
        let a = args("--demo all-pages,00e5 --shots C:\\x --theme light").unwrap();
        assert_eq!(a.pids.last(), Some(&0x00e5));
        assert!(a.pids.len() > 10);
        assert_eq!(a.shots, Some(PathBuf::from("C:\\x")));
        assert_eq!(dark_theme(), Some(false));
        assert!(args("--demo").is_err());
        assert!(args("--demo zzzz").is_err());
        assert!(args("--demo 00e5 --lang de").is_err());
        assert!(args("--demo 00e5 --what").is_err());
        assert_eq!(shot_width(), None);
        for bad in ["799", "3841", "wide", "-1"] {
            assert!(
                args(&format!("--demo 00e5 --width {bad}")).is_err(),
                "{bad}"
            );
        }
        assert!(args("--demo 00e5 --width").is_err());
        assert_eq!(shot_width(), None);
        assert!(args("--demo 00e5 --shots C:\\x --width 1600").is_ok());
        assert_eq!(shot_width(), Some(1600));
        // The screen's DPI, the clock and the measuring.
        assert_eq!((shot_dpi(), fixed_now(), bench()), (96, None, None));
        for bad in [
            "--dpi 95",
            "--dpi 385",
            "--dpi",
            "--now 0",
            "--now soon",
            "--bench 0",
            "--bench many",
        ] {
            assert!(args(&format!("--demo 00e5 {bad}")).is_err(), "{bad}");
        }
        assert_eq!((shot_dpi(), fixed_now(), bench()), (96, None, None));
        assert!(!check_hover());
        assert!(args("--demo 00e5 --check-hover").is_ok());
        assert!(check_hover());
        assert!(args("--demo 00e5 --dpi 144 --now 1800000000 --bench 20").is_ok());
        assert_eq!(
            (shot_dpi(), fixed_now(), bench()),
            (144, Some(1_800_000_000), Some(20))
        );
        // An option is not a value: no folder named `--demo`, and never
        // a demo without devices.
        for line in [
            "--shots --demo",
            "--shots --demo 00e5",
            "--demo 00e5 --shots",
            "--demo --shots C:\\x",
        ] {
            let e = args(line).err().unwrap();
            assert!(e.contains("needs"), "{line}: {e}");
        }
    }

    #[test]
    fn finds_the_shots_folder_of_a_refused_command_line() {
        // 0556 is not in the catalog.
        let bad = "--demo 00e5,0556 --shots C:\\x";
        assert!(args(bad).is_err());
        assert_eq!(shots_dir(&words(bad)), Some(PathBuf::from("C:\\x")));
        assert_eq!(shots_dir(&words("--shots C:\\x")), Some("C:\\x".into()));
        assert_eq!(shots_dir(&words("--demo 00e5")), None);
        assert_eq!(shots_dir(&words("--demo 00e5 --shots")), None);
        assert_eq!(shots_dir(&words("--shots --demo 00e5")), None);
        // Asked for, even without a folder: no message box then.
        assert!(shots_asked(&words("--demo 00e5 --shots")));
        assert!(shots_asked(&words("--shots --demo")));
        assert!(!shots_asked(&words("--demo 00e5")));
    }

    #[test]
    fn names_the_shots() {
        let info = rzproto::catalog::by_pid(0x00e2);
        assert_eq!(
            shot_name(info, "Performance"),
            "mouse-basilisk-v4-pro-performance"
        );
        assert_eq!(
            slug("Keyboard-BlackWidow V4 Pro 75%-Keys"),
            "keyboard-blackwidow-v4-pro-75-keys"
        );
    }
}

//! rztray: a tray app for Razer devices (verified on the Viper V4 Pro and
//! the BlackWidow V3 Pro).
//!
//! The icon shows a battery level. A left click opens a small flyout for
//! what changes often (DPI stage, polling rate, brightness and game mode),
//! one section per connected device; everything else is in the settings
//! window. Plain Win32, no GUI framework.

#![cfg_attr(windows, windows_subsystem = "windows")]
// Off Windows `main` only says so and the window side is not built (the
// window procedures, the tray icon, the sections' click handlers): what
// only that side uses (edits, worker I/O, messages, the device registry)
// is unused there. The modules still build so their tests run, the pages
// and the flyout laid out with the null painter. The Windows build is held
// to the full dead-code lint.
#![cfg_attr(not(windows), allow(dead_code))]

/// The panic hook that leaves a trace before the abort.
mod crashlog;
#[cfg(feature = "demo")]
mod demo;
mod devices;
mod editor;
mod ending;
mod flyout;
/// Off Windows with the null painter.
mod gfx;
/// The battery history: what the battery reads said over time, per unit.
mod history;
mod i18n;
mod kbdmap;
mod kbdpics;
mod model;
/// Off Windows only the window handle type.
mod platform;
/// What "Remove rztray from this PC" deletes, and in which order. The
/// demo build removes nothing: only its button's `click` is used there.
#[cfg_attr(feature = "demo", allow(dead_code))]
mod removal;
/// Off Windows the pages and their layout, without the window.
mod settings;
#[cfg(windows)]
mod tray;
/// The tray icon's pixels.
mod trayicon;
#[cfg(windows)]
mod ui;
/// Whether a newer rztray is out; off Windows the decisions only.
mod update;

#[cfg(windows)]
fn main() {
    crashlog::install();
    // A build with the demo is the demo only: it never runs as rztray,
    // with the connected devices and rztray's stored settings.
    #[cfg(feature = "demo")]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let (headless, shots) = (demo::shots_asked(&args), demo::shots_dir(&args));
        // A run starts clean: an earlier run's error is not this one's.
        if let Some(dir) = &shots {
            let _ = std::fs::remove_file(dir.join("error.txt"));
        }
        let code = match demo::from_args(args.into_iter()).and_then(|a| run_demo(&a)) {
            Ok(code) => code,
            Err(e) => {
                demo_error(headless, shots.as_deref(), &e);
                2
            }
        };
        std::process::exit(code);
    }
    #[cfg(not(feature = "demo"))]
    tray::run();
}

/// An error before the demo runs. With `--shots` anywhere on the
/// command line (`headless`) nobody is there to close a message box: it
/// goes to stderr, and to `error.txt` in the folder when one was named.
/// Otherwise a box with the demo's caption.
#[cfg(all(windows, feature = "demo"))]
fn demo_error(headless: bool, shots: Option<&std::path::Path>, e: &str) {
    if !headless {
        platform::warn_titled(platform::Window::NONE, e, demo::APP_NAME);
        return;
    }
    eprintln!("{e}");
    if let Some(dir) = shots {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join("error.txt"), e);
    }
}

/// The demo: the tray app, or with `--shots` the screenshots only. The
/// exit code; an error when the devices cannot be simulated.
#[cfg(all(windows, feature = "demo"))]
fn run_demo(args: &demo::Args) -> Result<i32, String> {
    demo::start(args)?;
    Ok(match &args.shots {
        None => {
            tray::run();
            0
        }
        Some(dir) => {
            ui::apply_language(ui::language_choice());
            match settings::take_shots(dir) {
                Ok(_) => 0,
                Err(e) => {
                    eprintln!("{e}");
                    let _ = std::fs::write(dir.join("error.txt"), &e);
                    1
                }
            }
        }
    })
}

#[cfg(not(windows))]
fn main() {
    eprintln!("rztray is a Windows tray application");
    std::process::exit(1);
}

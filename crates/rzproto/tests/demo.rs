//! The demo's presets through the enumeration and sessions the apps use
//! (feature `demo`). Its own test binary: starting the demo replaces the
//! system's devices for the whole process.

use rzproto::cap::{self, Readings};
use rzproto::catalog::Category;
use rzproto::demo::{parse, simulated, start, PRESETS};
use rzproto::Session;

/// Once the demo started, enumeration lists exactly the preset devices
/// (not the connected ones, and off Windows the system's enumeration
/// only fails), each opens and answers every read of its capabilities,
/// and on Windows the legacy opening by PID finds nothing. The tests run
/// on the Linux host, so that last block (`cfg(windows)`) is only
/// compiled, for the Windows target, never run.
#[test]
fn presets_answer_through_enumeration() {
    let pids: Vec<u16> = PRESETS
        .iter()
        .flat_map(|(_, p)| p.iter().copied())
        .collect();
    let pids = parse(
        &pids
            .iter()
            .map(|p| format!("{p:04x}"))
            .collect::<Vec<_>>()
            .join(","),
    )
    .unwrap();
    start(&pids).unwrap();
    assert!(start(&pids).is_err());
    let found = rzproto::enumerate().unwrap();
    let mut listed: Vec<u16> = found.iter().map(|f| f.pid).collect();
    let mut asked = pids.clone();
    listed.sort_unstable();
    asked.sort_unstable();
    assert_eq!(listed, asked);
    for f in &found {
        let info = f.info.unwrap();
        assert!(simulated(info), "{}", info.name);
        if info.category == Category::Camera {
            let mut s = cap::camera::CameraSession::open(f).unwrap();
            assert!(
                !rzproto::dump::camera(&mut s).contains("error"),
                "{}",
                info.name
            );
            continue;
        }
        let mut s = Session::open(f).unwrap_or_else(|e| panic!("{}: {e}", info.name));
        let mut out = Readings::default();
        cap::dump_all(&mut s, &mut out);
        for r in out.items {
            if let Err(e) = r.value {
                // A few reads have no GET at all.
                assert!(
                    matches!(e, rzproto::Error::Unsupported(_)),
                    "{} {}: {e}",
                    info.name,
                    r.name
                );
            }
        }
    }
    #[cfg(windows)]
    {
        use rzproto::{hid, Error};
        assert!(matches!(hid::open(), Err(Error::NotFound)));
        assert!(matches!(
            hid::open_pid(rzproto::PID_WIRED),
            Err(Error::NotFound)
        ));
        assert!(matches!(hid::open_keyboard(), Err(Error::KeyboardNotFound)));
        assert!(matches!(
            hid::open_keyboard_pid(rzproto::KBD_PID_WIRED),
            Err(Error::KeyboardNotFound)
        ));
        assert!(matches!(hid::open_found(&found[0]), Err(Error::NotFound)));
        assert!(hid::open_io("none", 91).is_err());
    }
}

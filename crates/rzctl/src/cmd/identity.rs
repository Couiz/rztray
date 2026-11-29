//! Device mode: `mode`.

use rzproto::cap::identity;
use rzproto::{CapKind, DeviceMode, Session};

use super::{was, wrong, Verb};
use crate::{outln, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "mode",
    cap: Some(CapKind::DeviceMode),
    args: "[normal | driver]",
    help: |_| "device mode (Synapse sets driver while it runs)".into(),
    run,
}];

pub fn format_mode(m: DeviceMode) -> String {
    format!("{m:?}").to_lowercase()
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let mode = match args {
        [] => {
            outln!(io, "{}", format_mode(identity::device_mode(s)?));
            return Ok(());
        }
        ["normal"] => DeviceMode::Normal,
        ["driver"] => DeviceMode::Driver,
        _ => return wrong("mode", args),
    };
    was(s, io, identity::device_mode, format_mode)?;
    identity::set_device_mode(s, mode)?;
    Ok(())
}

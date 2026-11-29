//! `raw`: one 90-byte report request, sent as given. It bypasses the
//! write-after-read rule, so it warns on untested devices.

use rzproto::{Command, Session};

use super::{parse_hex, wrong, Verb};
use crate::{errln, outln, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "raw",
    cap: None,
    args: "<CLASS> <ID> <SIZE> [BYTE...]",
    help: |_| "send a raw command (hex) and print the reply".into(),
    run,
}];

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let [class, id, size, bytes @ ..] = args else {
        return wrong("raw", args);
    };
    let cmd = Command::new(parse_hex(class)?, parse_hex(id)?, parse_hex(size)?);
    let data = bytes
        .iter()
        .map(|b| parse_hex(b))
        .collect::<CliResult<Vec<_>>>()?;
    if !s.is_verified() {
        errln!(
            io,
            "warning: {} is untested; a raw command is sent as is, without reading the setting first",
            s.info().name
        );
    }
    let reply = s.p25()?.exchange(cmd, &data)?;
    outln!(io, "{reply:?}");
    Ok(())
}

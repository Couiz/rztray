//! `rzctl dump`: the read-only diagnostics report for owners of untested
//! devices to send us. rzproto writes the report;
//! this adds which rzctl and which Windows wrote it, picks the devices
//! and writes it out.

use rzproto::dump::{self, DumpOptions};
use rzproto::{Found, Link};

use crate::select;
use crate::{outln, usage, CliError, CliResult, Host, Io};

/// The git commit rzctl was built from (`build.rs`).
pub const COMMIT: &str = env!("RZCTL_COMMIT");

/// The lines that start a report: rzctl's version and commit, Windows'.
pub fn header() -> String {
    format!(
        "rzctl {} (commit {COMMIT})\n{}\n",
        env!("CARGO_PKG_VERSION"),
        crate::platform::os_version()
    )
}

/// `dump` arguments: the device (or `all`), and the options.
#[derive(Debug, Default, PartialEq, Eq)]
struct Args<'a> {
    selector: Option<&'a str>,
    out: Option<&'a str>,
    opts: DumpOptions,
}

fn parse<'a>(selector: Option<&'a str>, args: &[&'a str]) -> CliResult<Args<'a>> {
    let mut a = Args {
        selector,
        ..Args::default()
    };
    let mut it = args.iter();
    while let Some(&w) = it.next() {
        match w {
            "--probe" => a.opts.probe = true,
            "--full-serial" => a.opts.full_serial = true,
            "--out" | "-o" => match it.next() {
                Some(f) => a.out = Some(f),
                None => return usage("--out needs a file name"),
            },
            w if w.starts_with('-') => return usage(format!("unknown dump option: {w}")),
            w if a.selector.is_none() => a.selector = Some(w),
            w => return usage(format!("dump takes one device, not also {w}")),
        }
    }
    if a.selector == Some("all") {
        a.selector = None;
    }
    Ok(a)
}

pub fn run(
    host: &mut dyn Host,
    io: &mut Io,
    selector: Option<&str>,
    link: Option<Link>,
    args: &[&str],
) -> CliResult {
    let a = parse(selector, args)?;
    let found = host.devices()?;
    // The devices to report: all of them, or the links of the one asked
    // for.
    let chosen: Vec<Found> = match a.selector {
        None => found
            .into_iter()
            .filter(|f| link.is_none_or(|l| f.link == l))
            .collect(),
        Some(sel) => {
            let rows = select::rows(found);
            let t = select::target(&rows, Some(sel), link, None)?;
            t.links.into_iter().cloned().collect()
        }
    };
    let mut text = header();
    text.push_str(&dump::report(&chosen, &a.opts, &mut |f, info| {
        host.open(f, info)
    }));
    match a.out {
        None => {
            let _ = io.out.write_all(text.as_bytes());
        }
        Some(path) => {
            std::fs::write(path, &text)
                .map_err(|e| CliError::Failed(format!("cannot write {path}: {e}")))?;
            outln!(io, "wrote {path}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arguments() {
        let a = parse(None, &["all", "--probe", "--out", "x.txt"]).unwrap();
        assert_eq!(a.selector, None);
        assert_eq!(a.out, Some("x.txt"));
        assert!(a.opts.probe && !a.opts.full_serial);
        let a = parse(None, &["kbd", "--full-serial"]).unwrap();
        assert_eq!(a.selector, Some("kbd"));
        assert!(a.opts.full_serial);
        let a = parse(Some("mouse"), &[]).unwrap();
        assert_eq!(a.selector, Some("mouse"));
        assert!(parse(Some("mouse"), &["kbd"]).is_err());
        assert!(parse(None, &["--out"]).is_err());
        assert!(parse(None, &["--nope"]).is_err());
    }

    #[test]
    fn header_names_rzctl() {
        let h = header();
        assert!(h.starts_with(&format!("rzctl {} (commit ", env!("CARGO_PKG_VERSION"))));
        assert_eq!(h.lines().count(), 2);
    }
}

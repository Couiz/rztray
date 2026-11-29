//! DPI: `dpi`, `stages`, `stage`. On devices that take one DPI value
//! (`04/05`) rzproto shows it as a table of one stage, so the three verbs
//! work there too.

use std::fmt::Write as _;

use rzproto::cap::dpi::{self, Dpi, DpiStages};
use rzproto::catalog::{Cap, DpiCmd};
use rzproto::{CapKind, Session};

use super::{parse_num, was, wrong, Verb};
use crate::{outln, CliError, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "dpi",
        cap: Some(CapKind::Dpi),
        args: "[DPI]",
        help: |c| match c {
            Some(Cap::Dpi {
                cmd: DpiCmd::Single0405,
                ..
            }) => format!("set the DPI{}", range(c)),
            _ => format!("set a single DPI stage{}", range(c)),
        },
        run: dpi_verb,
    },
    Verb {
        name: "stages",
        cap: Some(CapKind::Dpi),
        args: "[DPI...]",
        help: |c| match c {
            Some(Cap::Dpi {
                cmd: DpiCmd::Single0405,
                ..
            }) => "show or set the DPI (one value, no stage table)".into(),
            Some(Cap::Dpi { stages, .. }) => {
                format!("show or replace the DPI stage table (up to {stages})")
            }
            _ => "show or replace the DPI stage table".into(),
        },
        run: stages,
    },
    Verb {
        name: "stage",
        cap: Some(CapKind::Dpi),
        args: "<N>",
        help: |c| match c {
            Some(Cap::Dpi {
                cmd: DpiCmd::Single0405,
                ..
            }) => "make stage N active (only 1: one DPI value)".into(),
            _ => "make stage N active".into(),
        },
        run: stage,
    },
];

/// `, 100..50000, e.g. 1600 or 1600x800` with the entry's range and step.
fn range(c: Option<&Cap>) -> String {
    match c {
        Some(&Cap::Dpi {
            min, max, step, xy, ..
        }) => format!(
            ", {min}..{max}{}, e.g. 1600{}",
            if step > 1 {
                format!(" in steps of {step}")
            } else {
                String::new()
            },
            if xy { " or 1600x800" } else { "" }
        ),
        _ => String::new(),
    }
}

pub fn format_stages(t: &DpiStages) -> String {
    let mut s = String::new();
    for (i, d) in t.stages.iter().enumerate() {
        let mark = if i + 1 == t.active as usize { "*" } else { "" };
        let _ = write!(s, "{}{d}{mark}", if i == 0 { "" } else { " " });
    }
    s
}

fn parse_dpi(s: &str) -> CliResult<Dpi> {
    s.parse().map_err(CliError::Usage)
}

fn show_active(t: DpiStages) -> String {
    match t.active_dpi() {
        Some(d) => d.to_string(),
        None => "?".into(),
    }
}

fn dpi_verb(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", show_active(dpi::stages(s)?)),
        [v] => {
            let d = parse_dpi(v)?;
            was(s, io, dpi::stages, show_active)?;
            dpi::set_dpi(s, d)?;
        }
        _ => return wrong("dpi", args),
    }
    Ok(())
}

fn stages(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if args.is_empty() {
        outln!(io, "{}", format_stages(&dpi::stages(s)?));
        return Ok(());
    }
    match s.has(CapKind::Dpi) {
        Some(Cap::Dpi {
            cmd: DpiCmd::Single0405,
            ..
        }) if args.len() > 1 => {
            return super::invalid("this device has one DPI value, no stage table");
        }
        Some(Cap::Dpi { stages, .. }) if args.len() > *stages as usize => {
            return super::invalid(format!("between 1 and {stages} DPI stages"));
        }
        _ => {}
    }
    let stages = args
        .iter()
        .map(|v| parse_dpi(v))
        .collect::<CliResult<Vec<_>>>()?;
    // The active stage stays where it was, if the new table has it.
    let old = dpi::stages(s)?;
    if !s.is_verified() {
        outln!(io, "was: {}", format_stages(&old));
    }
    let active = old.active.clamp(1, stages.len() as u8);
    dpi::set_stages(s, &DpiStages { active, stages })?;
    Ok(())
}

fn stage(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let [n] = args else {
        return wrong("stage", args);
    };
    let mut table = dpi::stages(s)?;
    if !s.is_verified() {
        outln!(io, "was: {}", format_stages(&table));
    }
    table.active = parse_num(n, "stage")?;
    dpi::set_stages(s, &table)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::io::fake::FakeDevice;

    /// The Naga Chroma (0x0053): one DPI value (04/05), 100..16000 by 1.
    fn naga() -> (FakeHost, FakeDevice) {
        let f = FakeDevice::default();
        f.answer(0x04, 0x85, &[1, 0x03, 0x20, 0x03, 0x20, 0, 0]);
        (FakeHost::new(vec![(found(0x0053, 1), f.clone())]), f)
    }

    /// The Viper V3 Pro on its cable (0x00C0): five stages at most.
    fn viper() -> (FakeHost, FakeDevice) {
        let f = FakeDevice::default();
        f.answer(0x04, 0x86, &[1, 1, 1, 1, 0x03, 0x20, 0x03, 0x20, 0, 0]);
        (FakeHost::new(vec![(found(0x00c0, 1), f.clone())]), f)
    }

    fn rejects_stage_count(count: usize) {
        let (mut host, f) = viper();
        let line = format!("stages {}", vec!["800"; count].join(" "));
        let r = run(&mut host, &line);
        assert!(
            matches!(&r.result, Err(CliError::Device(rzproto::Error::InvalidArgument(msg)))
                if msg == "between 1 and 5 DPI stages"),
            "{:?}",
            r.result
        );
        assert!(r.out.is_empty(), "{}", r.out);
        assert!(f.sent().is_empty(), "{:?}", f.sent_lines());
    }

    #[test]
    fn rejects_256_stages_before_device_io() {
        rejects_stage_count(256);
    }

    #[test]
    fn rejects_512_stages_before_device_io() {
        rejects_stage_count(512);
    }

    #[test]
    fn rejects_stages_above_device_limit_before_device_io() {
        rejects_stage_count(6);
        for count in [2, 256, 512] {
            let (mut host, f) = naga();
            let line = format!("stages {}", vec!["800"; count].join(" "));
            let r = run(&mut host, &line);
            assert!(
                matches!(&r.result, Err(CliError::Device(rzproto::Error::InvalidArgument(msg)))
                    if msg == "this device has one DPI value, no stage table"),
                "{:?}",
                r.result
            );
            assert!(f.sent().is_empty(), "{:?}", f.sent_lines());
        }
    }

    #[test]
    fn replacing_stages_preserves_or_clamps_active_stage() {
        for (active, values, expected) in [
            (2, "400 800 1600", "400 800* 1600\n"),
            (3, "400 800", "400 800*\n"),
            (3, "400", "400*\n"),
            (3, "400 800 1200 1600 2000", "400 800 1200* 1600 2000\n"),
        ] {
            let (mut host, f) = viper();
            f.answer(
                0x04,
                0x86,
                &[
                    1, active, 3, 1, 0x03, 0x20, 0x03, 0x20, 0, 0, 2, 0x06, 0x40, 0x06, 0x40, 0, 0,
                    3, 0x0c, 0x80, 0x0c, 0x80, 0, 0,
                ],
            );
            f.remember_writes(true);
            let r = run(&mut host, &format!("stages {values}"));
            assert!(r.result.is_ok(), "{:?}", r.result);
            assert_eq!(f.sent().iter().filter(|r| r.id == 0x06).count(), 1);
            let r = run(&mut host, "stages");
            assert!(r.result.is_ok(), "{:?}", r.result);
            assert_eq!(r.out, expected);
        }
    }

    #[test]
    fn single_dpi_devices() {
        let (mut host, f) = naga();
        let r = run(&mut host, "dpi");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "800\n");
        assert_eq!(f.sent_lines(), ["04/85 [new] n=7 01000000000000"]);

        f.clear_log();
        f.remember_writes(true);
        let r = run(&mut host, "dpi 1600x800");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 800\n");
        assert_eq!(
            f.sent_lines(),
            [
                "04/85 [new] n=7 01000000000000",
                "04/05 [new] n=7 01064003200000",
                "04/85 [new] n=7 01000000000000",
            ]
        );
        assert_eq!(run(&mut host, "stages").out, "1600x800*\n");

        let r = run(&mut host, "stages 400 800");
        assert!(
            matches!(&r.result, Err(CliError::Device(e)) if e.to_string().contains("one DPI value")),
            "{:?}",
            r.result
        );
        let r = run(&mut host, "stage 2");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
        let r = run(&mut host, "dpi 16001");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );

        let out = run(&mut host, "1 help").out;
        assert!(
            out.contains(
                "dpi [DPI]                    set the DPI, 100..16000, e.g. 1600 or 1600x800"
            ),
            "{out}"
        );
        assert!(out.contains("one value, no stage table"), "{out}");
    }

    #[test]
    fn stage_tables_with_the_entrys_step() {
        // The Viper V3 Pro on its cable (0x00C0): 100..35000 by 50.
        let f = FakeDevice::default();
        f.answer(0x04, 0x86, &[1, 1, 1, 1, 0x03, 0x20, 0x03, 0x20, 0, 0]);
        f.remember_writes(true);
        let mut host = FakeHost::new(vec![(found(0x00c0, 1), f.clone())]);
        let r = run(&mut host, "dpi 1625");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
        let r = run(&mut host, "stages 400 800 1650");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 800*\n");
        assert_eq!(
            f.sent_lines()[2],
            "04/06 [new] n=24 010103000190019000000103200320000002067206720000"
        );
    }
}

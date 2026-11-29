//! Polling rate: `poll`, in whichever encoding the device's entry names
//! (`00/05`, per-profile `00/0e` or HyperPolling `00/40`).

use rzproto::cap::polling;
use rzproto::catalog::Cap;
use rzproto::{CapKind, Session};

use super::{parse_num, was, wrong, Verb};
use crate::{outln, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "poll",
    cap: Some(CapKind::Polling),
    args: "[HZ]",
    help: |c| match c {
        Some(Cap::Polling { rates, .. }) => format!(
            "polling rate: {}",
            rates
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        ),
        _ => "polling rate".into(),
    },
    run,
}];

/// `1000`, `1000hz`, `8k` or `8khz`.
fn parse_hz(s: &str) -> CliResult<u16> {
    let lower = s.to_ascii_lowercase();
    let v = lower.trim_end_matches("hz");
    match v.strip_suffix('k') {
        Some(k) => parse_num::<u16>(k, "polling rate")?
            .checked_mul(1000)
            .map_or_else(|| crate::usage(format!("invalid polling rate: {s}")), Ok),
        None => parse_num(v, "polling rate"),
    }
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{} Hz", polling::rate(s)?),
        [hz] => {
            let hz = parse_hz(hz)?;
            was(s, io, polling::rate, |v| format!("{v} Hz"))?;
            polling::set_rate(s, hz)?;
        }
        _ => return wrong("poll", args),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::io::fake::FakeDevice;

    #[test]
    fn rates_with_units() {
        assert_eq!(parse_hz("1000").unwrap(), 1000);
        assert_eq!(parse_hz("500Hz").unwrap(), 500);
        assert_eq!(parse_hz("8k").unwrap(), 8000);
        assert_eq!(parse_hz("8KHz").unwrap(), 8000);
        assert!(parse_hz("fast").is_err());
        assert!(parse_hz("70k").is_err());
    }

    #[test]
    fn legacy_polling() {
        // The Naga Chroma (0x0053): 00/05, 500 or 1000 Hz.
        let f = FakeDevice::default();
        f.answer(0x00, 0x85, &[1]);
        let mut host = FakeHost::new(vec![(found(0x0053, 1), f.clone())]);
        let r = run(&mut host, "poll");
        assert_eq!(r.out, "1000 Hz\n");
        f.remember_writes(true);
        let r = run(&mut host, "poll 500");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 1000 Hz\n");
        assert_eq!(
            f.sent_lines()[1..],
            [
                "00/85 [new] n=1 00",
                "00/05 [new] n=1 02",
                "00/85 [new] n=1 00"
            ]
        );
        let r = run(&mut host, "poll 125");
        assert!(
            matches!(&r.result, Err(CliError::Device(e)) if e.to_string().contains("[500, 1000]")),
            "{:?}",
            r.result
        );
    }

    #[test]
    fn per_profile_polling() {
        // The Viper V3 Pro on its cable (0x00C0): 00/0e.
        let f = FakeDevice::default();
        f.answer(0x00, 0x8e, &[1, 2]);
        f.remember_writes(true);
        let mut host = FakeHost::new(vec![(found(0x00c0, 1), f.clone())]);
        let r = run(&mut host, "poll 125");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 500 Hz\n");
        assert_eq!(
            f.sent_lines(),
            [
                "00/8e [new] n=2 0100",
                "00/0e [new] n=2 0108",
                "00/8e [new] n=2 0100"
            ]
        );
    }

    #[test]
    fn keyboard_hyperpolling_8khz() {
        // The Huntsman V3 HE Magnetic Mini 8KHz (0x02E4): 00/40 up to
        // 8000 Hz, five onboard profiles; profile 3 is in use.
        let f = FakeDevice::default();
        f.answer(0x00, 0xc0, &[1, 8]);
        f.answer(0x05, 0x84, &[3]);
        f.remember_writes(true);
        let mut host = FakeHost::new(vec![(found(0x02e4, 1), f.clone())]);
        let r = run(&mut host, "kbd poll 8k");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 1000 Hz\n");
        // Profile 3 reads back the rate just written to profile 1 (the
        // fake answers every profile alike), so it is left alone.
        assert_eq!(
            f.sent_lines(),
            [
                "00/c0 [new] n=2 0100",
                "05/84 [new] n=1 00",
                "00/40 [new] n=2 0101",
                "00/c0 [new] n=2 0100",
                "00/c0 [new] n=2 0300",
            ]
        );
        let out = run(&mut host, "kbd help").out;
        assert!(
            out.contains(
                "poll [HZ]                    polling rate: 125 250 500 1000 2000 4000 8000"
            ),
            "{out}"
        );
    }
}

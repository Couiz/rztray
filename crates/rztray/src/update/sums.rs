//! A release's `SHA256SUMS`, as `tools/release.sh` writes it: one
//! `sha256sum` line per other asset, `<64 lowercase hex digits>  <name>`
//! (two spaces, the bare file name), LF line endings.
//!
//! The whole file is checked, not only the line asked for, and anything
//! doubtful refuses it: a line of another form, a name with a path in it,
//! the `*` of `sha256sum --binary` (`sha256sum` on Linux, which the
//! release runs, writes two spaces), uppercase or non-hex digits, a
//! digest of another length, one name with two different digests, bytes
//! that are not UTF-8, empty lines between the others, or more than
//! [`MAX_SUMS`] bytes. Tolerated: a UTF-8 byte order mark, CRLF line
//! endings and the final line ending (or its absence). Lines end in LF or
//! CRLF only: any other CR refuses the file.

use super::sha256::Digest;

/// Larger is not the release's file: it has three lines, about 250 bytes.
pub const MAX_SUMS: usize = 16 * 1024;

/// Why a `SHA256SUMS` was refused, or the name asked for not found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SumsError {
    TooLarge,
    NotUtf8,
    /// The line (counted from 1) is not `<digest>  <name>`.
    BadLine(usize),
    /// The name appears with two different digests.
    Conflict(String),
    /// No line for the name asked for.
    Missing,
    /// The name asked for is not a bare file name.
    BadName,
}

/// What a bare asset name may hold: no path, no space, no marker.
fn bare_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

/// One line, `None` if it is not exactly `<digest>  <name>`.
fn line(l: &str) -> Option<(Digest, &str)> {
    let (digest, name) = (l.get(..64)?, l.get(64..)?);
    let name = name.strip_prefix("  ")?;
    let lower = digest
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !lower || !bare_name(name) {
        return None;
    }
    Some((super::sha256::parse_hex(digest)?, name))
}

/// The digest `sums` gives for `name`, if `sums` is a file as described
/// above and names it.
pub fn digest_of(sums: &[u8], name: &str) -> Result<Digest, SumsError> {
    if !bare_name(name) {
        return Err(SumsError::BadName);
    }
    if sums.len() > MAX_SUMS {
        return Err(SumsError::TooLarge);
    }
    let text = std::str::from_utf8(sums).map_err(|_| SumsError::NotUtf8)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.is_empty() {
        return Err(SumsError::BadLine(1));
    }
    let mut found: Option<Digest> = None;
    let mut seen: Vec<(&str, Digest)> = Vec::new();
    // Each line with its LF (the last may have none), so the final line
    // ending ends the last line: no empty line after it. A CR belongs to
    // a line ending only right before its LF; any other CR stays in its
    // line, which then is not a valid one.
    for (i, l) in text.split_inclusive('\n').enumerate() {
        let l = l
            .strip_suffix("\r\n")
            .or_else(|| l.strip_suffix('\n'))
            .unwrap_or(l);
        let (digest, n) = line(l).ok_or(SumsError::BadLine(i + 1))?;
        match seen.iter().find(|(s, _)| *s == n) {
            Some((_, d)) if *d != digest => return Err(SumsError::Conflict(n.to_string())),
            Some(_) => {}
            None => seen.push((n, digest)),
        }
        if n == name {
            found = Some(digest);
        }
    }
    found.ok_or(SumsError::Missing)
}

#[cfg(test)]
mod tests {
    use super::super::sha256::{digest, hex};
    use super::*;

    const A: &str = "a665a45920422f9d417e4867efdc4fb8a04a1f3fff1fa07e998e86f7f7a27ae3";
    const B: &str = "b5bb9d8014a0f9b1d61e21e796d78dccdf1352f23cd32812f4850b878ae4944c";
    const C: &str = "7d865e959b2466918c9863afca942d0fb89d7c9ac0c99bafc3749504ded97730";

    fn release() -> String {
        format!("{A}  rztray.exe\n{B}  rzctl.exe\n{C}  rztray-1.2.3-windows-x64.zip\n")
    }

    fn get(sums: &str, name: &str) -> Result<String, SumsError> {
        digest_of(sums.as_bytes(), name).map(|d| hex(&d))
    }

    #[test]
    fn the_release_format_gives_each_digest() {
        let s = release();
        assert_eq!(get(&s, "rztray.exe").unwrap(), A);
        assert_eq!(get(&s, "rzctl.exe").unwrap(), B);
        assert_eq!(get(&s, "rztray-1.2.3-windows-x64.zip").unwrap(), C);
        assert_eq!(get(&s, "SHA256SUMS"), Err(SumsError::Missing));
        assert_eq!(get(&s, "rztray"), Err(SumsError::Missing));
        assert_eq!(get(&s, "RZTRAY.EXE"), Err(SumsError::Missing));
        // What `sha256sum` writes for real content.
        let real = format!("{}  rztray.exe\n", hex(&digest(b"hello\n")));
        assert_eq!(
            get(&real, "rztray.exe").unwrap(),
            "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03"
        );
    }

    #[test]
    fn line_endings_and_a_bom_are_tolerated() {
        let s = release();
        for variant in [
            s.trim_end().to_string(),
            s.replace('\n', "\r\n"),
            format!("\u{feff}{s}"),
            format!("\u{feff}{}", s.replace('\n', "\r\n").trim_end()),
        ] {
            assert_eq!(get(&variant, "rzctl.exe").unwrap(), B, "{variant:?}");
        }
        // LF, CRLF, and either without the final one: the last line too.
        for variant in [
            format!("{B}  rzctl.exe\n{A}  rztray.exe\n"),
            format!("{B}  rzctl.exe\r\n{A}  rztray.exe\r\n"),
            format!("{B}  rzctl.exe\n{A}  rztray.exe"),
            format!("{B}  rzctl.exe\r\n{A}  rztray.exe"),
            format!("{A}  rztray.exe"),
        ] {
            assert_eq!(get(&variant, "rztray.exe").unwrap(), A, "{variant:?}");
        }
        // The same digest twice for one name is not a conflict.
        let twice = format!("{A}  rztray.exe\n{A}  rztray.exe\n");
        assert_eq!(get(&twice, "rztray.exe").unwrap(), A);
    }

    #[test]
    fn anything_doubtful_is_refused() {
        let bad = |s: String, want: SumsError| {
            assert_eq!(get(&s, "rztray.exe"), Err(want), "{s:?}");
        };
        let ok = format!("{B}  rzctl.exe\n");
        for (line, n) in [
            (format!("{A} *rztray.exe"), 2),
            (format!("{A} rztray.exe"), 2),
            (format!("{A}   rztray.exe"), 2),
            (format!("{A}\trztray.exe"), 2),
            (format!("{A}  ./rztray.exe"), 2),
            (format!("{A}  dir/rztray.exe"), 2),
            (format!("{A}  dir\\rztray.exe"), 2),
            (format!("{A}  C:rztray.exe"), 2),
            (format!("{A}  rztray.exe "), 2),
            (format!("{A}  "), 2),
            (format!("{A}  .."), 2),
            (format!(" {A}  rztray.exe"), 2),
            (format!("\\{A}  rztray.exe"), 2),
            (format!("{}  rztray.exe", A.to_ascii_uppercase()), 2),
            (format!("{}  rztray.exe", &A[..63]), 2),
            (format!("{A}0  rztray.exe"), 2),
            (format!("{}g  rztray.exe", &A[..63]), 2),
            (format!("{}é  rztray.exe", &A[..62]), 2),
            (format!("SHA256 (rztray.exe) = {A}"), 2),
            (String::new(), 2),
            ("\r".to_string(), 2),
        ] {
            bad(format!("{ok}{line}\n"), SumsError::BadLine(n));
        }
        // An empty line between lines, two final line endings.
        bad(format!("{ok}\n{A}  rztray.exe\n"), SumsError::BadLine(2));
        bad(format!("{A}  rztray.exe\n\n"), SumsError::BadLine(2));
        bad(String::new(), SumsError::BadLine(1));
        // A bad line refuses the file even after the line asked for.
        bad(
            format!("{A}  rztray.exe\n{B} *rzctl.exe\n"),
            SumsError::BadLine(2),
        );
        // One name, two digests: whichever comes first.
        bad(
            format!("{A}  rztray.exe\n{B}  rztray.exe\n"),
            SumsError::Conflict("rztray.exe".into()),
        );
        bad(
            format!("{A}  rzctl.exe\n{A}  rztray.exe\n{B}  rzctl.exe\n"),
            SumsError::Conflict("rzctl.exe".into()),
        );
        // A BOM only at the start.
        bad(
            format!("{ok}\u{feff}{A}  rztray.exe\n"),
            SumsError::BadLine(2),
        );
        // A lone CR is not a line ending.
        bad(
            format!("{A}  rztray.exe\r{B}  rzctl.exe\n"),
            SumsError::BadLine(1),
        );
        // A CR ends a line only right before its LF: not at the very end,
        // and not twice.
        bad(format!("{A}  rztray.exe\r"), SumsError::BadLine(1));
        bad(format!("{A}  rztray.exe\r\r\n"), SumsError::BadLine(1));
        bad(format!("{ok}{A}  rztray.exe\r"), SumsError::BadLine(2));
        bad(format!("{ok}{A}  rztray.exe\r\r\n"), SumsError::BadLine(2));
        bad(format!("{A}  rztray.exe\n\r\n"), SumsError::BadLine(2));
        bad("\r".to_string(), SumsError::BadLine(1));
    }

    #[test]
    fn not_utf8_too_large_and_bad_names_are_refused() {
        let mut bytes = release().into_bytes();
        bytes.extend_from_slice(b"\xff\xfe\n");
        assert_eq!(digest_of(&bytes, "rztray.exe"), Err(SumsError::NotUtf8));
        // UTF-16, as PowerShell 5 may write it.
        let utf16: Vec<u8> = release()
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert!(digest_of(&utf16, "rztray.exe").is_err());
        let mut big = release();
        while big.len() <= MAX_SUMS {
            big.push_str(&format!("{A}  rztray.exe\n"));
        }
        assert_eq!(get(&big, "rztray.exe"), Err(SumsError::TooLarge));
        let s = release();
        for name in [
            "",
            ".",
            "..",
            "a/rztray.exe",
            "..\\rztray.exe",
            "*rztray.exe",
            "rz tray.exe",
        ] {
            assert_eq!(get(&s, name), Err(SumsError::BadName), "{name:?}");
        }
    }
}

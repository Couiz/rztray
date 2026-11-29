//! The Windows resources' text (res/winres.rs, used by the build scripts)
//! and the committed icon.

#[allow(dead_code)]
mod winres {
    include!("../../../res/winres.rs");
}

use winres::{is_prerelease, numeric_version, resource_script, ExeInfo};

/// Build metadata alone is not a pre-release; a `-` after the `+` is part
/// of the metadata.
#[test]
fn build_metadata_is_not_a_prerelease() {
    assert!(!is_prerelease("1.0.0"));
    assert!(!is_prerelease("1.0.0+build.5"));
    assert!(!is_prerelease("1.0.0+build-with-hyphens"));
    assert!(is_prerelease("1.0.0-beta.1"));
    assert!(is_prerelease("1.0.0-beta.1+build.5"));
    let rc = script("1.0.0+build.5");
    assert!(rc.contains("FILEVERSION 1,0,0,0\n"));
    assert!(rc.contains("FILEFLAGS 0\n"));
    assert!(rc.contains("VALUE \"FileVersion\", \"1.0.0+build.5\"\n"));
    assert!(script("1.0.0-beta.1+build.5").contains("FILEFLAGS VS_FF_PRERELEASE\n"));
}

/// A string is kept as written: a backslash stays one (escaped for the
/// compiler) and non-ASCII text is passed through as UTF-8. Only file
/// names get forward slashes.
#[test]
fn strings_are_kept_as_written() {
    let rc = resource_script(&ExeInfo {
        version: "1.0.0",
        file: "rzctl.exe",
        description: "Test \"tool\" C:\\files café Łódź",
        icon: "C:\\x y\\rztray.ico",
        includes: &["sub\\extra.rc"],
    })
    .unwrap();
    assert!(rc.contains("VALUE \"FileDescription\", \"Test \"\"tool\"\" C:\\\\files café Łódź\"\n"));
    assert!(rc.contains("1 ICON \"C:/x y/rztray.ico\"\n"));
    assert!(rc.ends_with("#include \"sub/extra.rc\"\n"));
}

fn script(version: &str) -> String {
    resource_script(&ExeInfo {
        version,
        file: "rzctl.exe",
        description: "Test \"tool\"",
        icon: r"C:\x y\rztray.ico",
        includes: &["extra.rc"],
    })
    .unwrap()
}

#[test]
fn numeric_versions() {
    assert_eq!(numeric_version("0.1.0"), Ok([0, 1, 0, 0]));
    assert_eq!(numeric_version("1.22.333"), Ok([1, 22, 333, 0]));
    assert_eq!(numeric_version("0.2.0-beta.1"), Ok([0, 2, 0, 0]));
    assert_eq!(numeric_version("0.2.0+build.7"), Ok([0, 2, 0, 0]));
    assert_eq!(numeric_version("65535.0.1"), Ok([65535, 0, 1, 0]));
    assert!(numeric_version("65536.0.0").is_err());
    assert!(numeric_version("1.2").is_err());
    assert!(numeric_version("1.2.x").is_err());
}

#[test]
fn release_script() {
    let rc = script("1.22.333");
    assert!(rc.contains("FILEVERSION 1,22,333,0\n"));
    assert!(rc.contains("PRODUCTVERSION 1,22,333,0\n"));
    assert!(rc.contains("FILEFLAGS 0\n"));
    assert!(rc.contains("VALUE \"FileVersion\", \"1.22.333\"\n"));
    assert!(rc.contains("VALUE \"ProductVersion\", \"1.22.333\"\n"));
    assert!(rc.contains("VALUE \"ProductName\", \"rztray\"\n"));
    assert!(rc.contains("VALUE \"InternalName\", \"rzctl\"\n"));
    assert!(rc.contains("VALUE \"OriginalFilename\", \"rzctl.exe\"\n"));
    assert!(rc.contains("VALUE \"FileDescription\", \"Test \"\"tool\"\"\"\n"));
    assert!(rc.contains("BLOCK \"040904B0\"\n"));
    assert!(rc.contains("VALUE \"Translation\", 0x409, 1200\n"));
    assert!(rc.contains("1 ICON \"C:/x y/rztray.ico\"\n"));
    assert!(rc.ends_with("#include \"extra.rc\"\n"));
    assert!(!rc.contains("CompanyName"));
}

#[test]
fn prerelease_script() {
    let rc = script("0.2.0-beta.1");
    assert!(rc.contains("FILEVERSION 0,2,0,0\n"));
    assert!(rc.contains("PRODUCTVERSION 0,2,0,0\n"));
    assert!(rc.contains("FILEFLAGS VS_FF_PRERELEASE\n"));
    assert!(rc.contains("VALUE \"FileVersion\", \"0.2.0-beta.1\"\n"));
    assert!(rc.contains("VALUE \"ProductVersion\", \"0.2.0-beta.1\"\n"));
}

#[test]
fn workspace_version() {
    // What the build script gets: this crate's version is the workspace's.
    let v = env!("CARGO_PKG_VERSION");
    let rc = script(v);
    let [a, b, c, d] = numeric_version(v).unwrap();
    assert!(rc.contains(&format!("FILEVERSION {a},{b},{c},{d}\n")));
    assert!(rc.contains(&format!("VALUE \"FileVersion\", \"{v}\"\n")));
}

#[test]
fn bad_version_is_an_error() {
    let err = resource_script(&ExeInfo {
        version: "1.x",
        file: "a.exe",
        description: "",
        icon: "i.ico",
        includes: &[],
    });
    assert!(err.is_err());
}

#[test]
fn committed_icon_sizes() {
    let ico = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../res/rztray.ico")).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
    assert_eq!((u16_at(0), u16_at(2)), (0, 1), "not an icon file");
    let count = u16_at(4);
    let mut sizes = Vec::new();
    for n in 0..count {
        let e = 6 + 16 * n;
        let size = if ico[e] == 0 { 256 } else { ico[e] as usize };
        let (len, at) = (u32_at(e + 8), u32_at(e + 12));
        assert!(at + len <= ico.len());
        let png = ico[at..].starts_with(b"\x89PNG\r\n\x1a\n");
        // 256 px as PNG, the others as 32-bit DIBs.
        assert_eq!(png, size == 256, "{size} px");
        if !png {
            assert_eq!(u32_at(at), 40);
            assert_eq!(u32_at(at + 4), size);
            assert_eq!(u16_at(at + 14), 32);
        }
        sizes.push(size);
    }
    assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 256]);
}

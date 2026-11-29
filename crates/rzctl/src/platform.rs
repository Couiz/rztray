//! What rzctl asks the system itself, apart from devices (those go
//! through `rzproto::io`): the OS description at the top of a `dump`.

/// The Windows edition, version and build, from the registry.
#[cfg(windows)]
pub fn os_version() -> String {
    use rzsys::os::registry::{self, Root};

    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    fn get(name: &str, flags: u32, buf: &mut [u8]) -> Option<usize> {
        registry::get_value(Root::LocalMachine, KEY, name, flags, buf).ok()
    }
    let text = |name: &str| {
        let mut buf = [0u8; 256];
        let n = get(name, registry::STRING, &mut buf)?;
        let units: Vec<u16> = buf[..n]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    };
    let number = |name: &str| {
        let mut buf = [0u8; 4];
        get(name, registry::DWORD, &mut buf).map(|_| u32::from_le_bytes(buf))
    };
    let build = text("CurrentBuildNumber").unwrap_or_else(|| "?".into());
    // Windows 11 still calls itself "Windows 10" in ProductName.
    let mut product = text("ProductName").unwrap_or_else(|| "Windows".into());
    if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        product = product.replace("Windows 10", "Windows 11");
    }
    let display = text("DisplayVersion").map_or_else(String::new, |d| format!(" {d}"));
    let major = number("CurrentMajorVersionNumber").unwrap_or(10);
    let minor = number("CurrentMinorVersionNumber").unwrap_or(0);
    let ubr = number("UBR").map_or_else(String::new, |u| format!(".{u}"));
    format!("{product}{display}, version {major}.{minor}.{build}{ubr}")
}

/// The OS description, where rzctl has no way to read it.
#[cfg(not(windows))]
pub fn os_version() -> String {
    "not Windows".into()
}

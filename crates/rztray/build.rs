//! For Windows targets, compiles the resources: the icon and version
//! (res/winres.rs, shared with rzctl) and `res/rztray.rc` (the manifest).

include!("../../res/winres.rs");

fn main() {
    println!("cargo:rerun-if-changed=res");
    let description = if std::env::var_os("CARGO_FEATURE_DEMO").is_some() {
        "rztray demo (simulated devices)"
    } else {
        "Tray app for Razer mice and keyboards, without Synapse"
    };
    compile("rztray.exe", description, Some("res"), &["rztray.rc"]);
}

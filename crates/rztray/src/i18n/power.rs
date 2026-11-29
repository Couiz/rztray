//! The mouse's Power & device page, and the app's settings on their own
//! page, with removing rztray from the PC.

use super::{lang, Lang};
use crate::removal::{Item, Report};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! power_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            sleep: &'static str = "Sleep", "Uśpienie";
            sleep_desc: &'static str =
                "Idle time before the mouse sleeps to save battery.",
                "Czas bezczynności, po którym mysz usypia, aby oszczędzać baterię.";
            low_battery: &'static str = "Low battery", "Niski poziom baterii";
            low_battery_desc: &'static str =
                "Battery level at which the mouse switches to low-power mode.",
                "Poziom baterii, przy którym mysz przechodzi w tryb oszczędzania energii.";
            dongle_lights: &'static str = "Dongle lights", "Diody odbiornika";
            dongle_lights_desc: &'static str =
                "What the three lights on the HyperSpeed dongle show.",
                "Co pokazują trzy diody odbiornika HyperSpeed.";
            dongle_lights_wired: &'static str =
                "What the three lights on the HyperSpeed dongle show. Connect through the dongle to change them.",
                "Co pokazują trzy diody odbiornika HyperSpeed. Aby je zmienić, połącz mysz przez odbiornik.";
            /// A reported power mode with no known name.
            unknown_mode: &'static str = "Unknown mode", "Nieznany tryb";
            /// In `rzproto::LedMode::NAMES` order.
            led_modes: [&'static str; rzproto::LedMode::NAMES.len()] =
                ["Off", "Battery", "Link quality", "Polling rate", "DPI stage"],
                ["Wyłączona", "Poziom baterii", "Jakość połączenia", "Częstotliwość odpytywania", "Poziom DPI"];
            autostart_desc: &'static str =
                "Puts rztray in the tray when you sign in.",
                "Umieszcza rztray w zasobniku systemowym po zalogowaniu.";
            /// Label of the application removal row on the App page.
            remove_app: &'static str = "rztray on this PC", "rztray na tym komputerze";
            remove_app_desc: &'static str =
                "Deletes rztray's settings, autostart entry and data files, then quits. Settings stored in your devices stay.",
                "Usuwa ustawienia rztray, wpis autostartu i pliki danych, po czym zamyka program. Ustawienia zapisane w urządzeniach zostają.";
            /// Button in the App removal card that opens the removal confirmation.
            remove_button: &'static str = "Remove rztray…", "Usuń rztray…";
            demo_nothing_to_remove: &'static str =
                "This is the demo: it has nothing to remove. rztray's settings, its autostart entry, its crash log and its battery history stay as they are.",
                "To jest wersja demonstracyjna: nie ma nic do usunięcia. Ustawienia rztray, wpis autostartu, dziennik awarii i historia baterii zostają bez zmian.";
            language: &'static str = "Language", "Język";
            language_desc: &'static str =
                "Automatic follows the Windows display language.",
                "Automatycznie: według języka wyświetlania systemu Windows.";
            /// In [`Choice::ALL`] order. Each language is named in itself.
            language_modes: [&'static str; 3] =
                ["Automatic", "English", "Polski"],
                ["Automatycznie", "English", "Polski"];
            /// How the device is connected, last on the firmware line.
            cable: &'static str = "cable", "kabel";
            hyperspeed_dongle: &'static str = "HyperSpeed dongle", "odbiornik HyperSpeed";
            dongle: &'static str = "dongle", "odbiornik";
            bluetooth: &'static str = "Bluetooth", "Bluetooth";
            /// Devices other than mice and keyboards.
            device_sleep_desc: &'static str =
                "Idle time before the device sleeps to save battery.",
                "Czas bezczynności, po którym urządzenie usypia, aby oszczędzać baterię.";
            device_low_battery_desc: &'static str =
                "Battery level at which the device switches to low-power mode.",
                "Poziom baterii, przy którym urządzenie przechodzi w tryb oszczędzania energii.";
        }
    };
}

pub fn autostart_failed(e: &str) -> String {
    match lang() {
        Lang::En => format!("Start with Windows: {e}"),
        Lang::Pl => format!("Nie udało się zmienić autostartu: {e}"),
    }
}

/// The Run key and rztray's key, as the messages name them.
const RUN_KEY: &str = r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run";
const APP_KEY: &str = r"HKEY_CURRENT_USER\Software\rztray";

/// Asks before removing rztray: exactly what goes. `folder` is the data
/// folder.
pub fn removal_confirm(folder: &str) -> String {
    match lang() {
        Lang::En => format!(
            "Remove rztray from this PC?\n\n\
             This deletes:\n\
             \u{2022} the autostart entry \"rztray\" in {RUN_KEY}\n\
             \u{2022} rztray's settings: {APP_KEY} and everything in it\n\
             \u{2022} the crash logs crash.log and crash-demo.log and the battery \
             histories (battery-*.rzb) in {folder}, then that folder if nothing \
             else is in it\n\n\
             rztray then quits. Settings stored in your devices stay, and so \
             do the program files: you can delete them afterwards."
        ),
        Lang::Pl => format!(
            "Usunąć rztray z tego komputera?\n\n\
             Zostaną usunięte:\n\
             \u{2022} wpis autostartu \u{201e}rztray\u{201d} w {RUN_KEY}\n\
             \u{2022} ustawienia rztray: {APP_KEY} z całą zawartością\n\
             \u{2022} dzienniki awarii crash.log i crash-demo.log oraz historie \
             baterii (battery-*.rzb) w {folder}, a potem ten folder, jeśli nie ma \
             w nim nic innego\n\n\
             Potem rztray się zamknie. Ustawienia zapisane w urządzeniach \
             zostają, pliki programu też: możesz je potem usunąć."
        ),
    }
}

#[cfg_attr(feature = "demo", allow(dead_code))]
fn removal_item(item: &Item, folder: &str) -> String {
    match (item, lang()) {
        (Item::Autostart, Lang::En) => format!("the autostart entry \"rztray\" in {RUN_KEY}"),
        (Item::Autostart, Lang::Pl) => {
            format!("wpis autostartu \u{201e}rztray\u{201d} w {RUN_KEY}")
        }
        (Item::Settings, Lang::En) => format!("the settings, {APP_KEY}"),
        (Item::Settings, Lang::Pl) => format!("ustawienia, {APP_KEY}"),
        (Item::File(name), Lang::En) => format!("{name} in {folder}"),
        (Item::File(name), Lang::Pl) => format!("{name} w {folder}"),
        (Item::Folder, Lang::En) => format!("the folder {folder}"),
        (Item::Folder, Lang::Pl) => format!("folder {folder}"),
    }
}

/// The last message of the removal: what went, what did not and why,
/// what was left in the data folder `folder`, and where the program
/// files are (`exe_dir`), which rztray cannot delete itself.
#[cfg_attr(feature = "demo", allow(dead_code))]
pub fn removal_report(r: &Report, folder: &str, exe_dir: &str) -> String {
    let en = lang() == Lang::En;
    let mut out = String::from(match (en, r.nothing(), !r.incomplete()) {
        (true, true, _) => "rztray found nothing of its own to remove.",
        (false, true, _) => "rztray nie znalazł nic swojego do usunięcia.",
        (true, false, true) => "rztray was removed from this PC.",
        (false, false, true) => "rztray został usunięty z tego komputera.",
        (true, false, false) => "rztray could not remove everything.",
        (false, false, false) => "rztray nie zdołał usunąć wszystkiego.",
    });
    let list = |out: &mut String, head: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push_str("\n\n");
            out.push_str(head);
            for l in lines {
                out.push_str("\n\u{2022} ");
                out.push_str(&l);
            }
        }
    };
    let removed = r.removed.iter().map(|i| removal_item(i, folder)).collect();
    list(&mut out, if en { "Removed:" } else { "Usunięto:" }, removed);
    let failed = r
        .failed
        .iter()
        .map(|(i, e)| format!("{}: {e}", removal_item(i, folder)))
        .collect();
    list(
        &mut out,
        if en { "Not removed:" } else { "Nie usunięto:" },
        failed,
    );
    if !r.kept.is_empty() {
        let names = r.kept.join(", ");
        out.push_str(&if en {
            format!("\n\nLeft in {folder}, as rztray did not make them: {names}. The folder stays.")
        } else {
            format!(
                "\n\nW {folder} zostało to, czego rztray nie utworzył: {names}. Folder zostaje."
            )
        });
    }
    if r.no_folder {
        out.push_str(if en {
            "\n\nrztray could not tell where its data folder is: %LOCALAPPDATA% is not \
             set to a full path. Its crash log and battery histories, if there are \
             any, were not removed."
        } else {
            "\n\nrztray nie mógł ustalić, gdzie jest jego folder danych: %LOCALAPPDATA% \
             nie wskazuje pełnej ścieżki. Dziennik awarii i historie baterii, jeśli \
             istnieją, nie zostały usunięte."
        });
    }
    if r.link {
        out.push_str(&if en {
            format!("\n\n{folder} is a link: rztray left it alone.")
        } else {
            format!("\n\n{folder} jest dowiązaniem: rztray go nie ruszył.")
        });
    }
    out.push_str(&if en {
        format!(
            "\n\nThe program files are in:\n{exe_dir}\n\
             rztray cannot delete itself: delete that folder once it has quit, \
             or run \"winget uninstall rztray\" if you installed it with winget."
        )
    } else {
        format!(
            "\n\nPliki programu są w:\n{exe_dir}\n\
             rztray nie może usunąć sam siebie: usuń ten folder, gdy się zamknie, \
             albo uruchom \u{201e}winget uninstall rztray\u{201d}, jeśli instalowano go przez winget."
        )
    });
    out
}

pub fn language_failed(e: &str) -> String {
    match lang() {
        Lang::En => format!("Language not saved: {e}"),
        Lang::Pl => format!("Nie zapisano języka: {e}"),
    }
}

/// "Light 2" of the dongle.
pub fn light(n: usize) -> String {
    match lang() {
        Lang::En => format!("Light {n}"),
        Lang::Pl => format!("Dioda {n}"),
    }
}

/// The firmware of a device other than a mouse or a keyboard.
pub fn device_firmware(fw: &str) -> String {
    match lang() {
        Lang::En => format!("Firmware {fw}"),
        Lang::Pl => format!("Oprogramowanie {fw}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::lock_lang;
    use super::super::{set, Lang};
    use super::*;

    #[test]
    fn the_removal_says_what_it_did_and_where_the_program_is() {
        let _lang = lock_lang();
        let done = Report {
            removed: vec![
                Item::Autostart,
                Item::Settings,
                Item::File("crash.log".into()),
            ],
            failed: vec![(Item::Folder, "Access is denied.".into())],
            kept: vec!["notes.txt".into()],
            link: false,
            no_folder: false,
        };
        for l in [Lang::En, Lang::Pl] {
            set(l);
            let r = removal_report(&done, r"C:\data", r"C:\apps\rztray");
            for part in [
                RUN_KEY,
                APP_KEY,
                r"crash.log",
                "Access is denied.",
                "notes.txt",
                r"C:\apps\rztray",
                "winget uninstall rztray",
            ] {
                assert!(r.contains(part), "{l:?}: no {part:?} in {r}");
            }
            let nothing = removal_report(&Report::default(), r"C:\data", r"C:\apps\rztray");
            assert!(nothing.contains(r"C:\apps\rztray"), "{l:?}");
            assert!(
                !nothing.contains('\u{2022}'),
                "{l:?}: lists something: {nothing}"
            );
            // No data folder: said, and not "nothing to remove".
            let unknown = Report {
                no_folder: true,
                ..Report::default()
            };
            let r = removal_report(&unknown, r"%LOCALAPPDATA%\rztray", r"C:\apps\rztray");
            let nothing_head = removal_report(&Report::default(), "", "")
                .lines()
                .next()
                .unwrap()
                .to_string();
            assert!(!r.starts_with(&nothing_head), "{l:?}: {r}");
            for part in ["%LOCALAPPDATA%", r"C:\apps\rztray"] {
                assert!(r.contains(part), "{l:?}: no {part:?} in {r}");
            }
            assert!(
                !removal_report(&done, "", "").contains("%LOCALAPPDATA%"),
                "{l:?}"
            );
            let ask = removal_confirm(r"C:\data");
            for part in [RUN_KEY, APP_KEY, "crash.log", "crash-demo.log", r"C:\data"] {
                assert!(ask.contains(part), "{l:?}: no {part:?} in {ask}");
            }
        }
    }
}

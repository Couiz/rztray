//! The update check: its item on the app's settings page and its line in
//! the tray menu.

use super::{lang, Lang};
use crate::update::Why;
#[cfg(any(test, not(feature = "demo")))]
use crate::update::{installer::Refusal, REPO};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! update_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            update_check: &'static str = "Check for updates", "Sprawdzaj aktualizacje";
            update_check_desc: &'static str =
                "Asks github.com once a day whether a newer rztray is out. Sends nothing but rztray's version.",
                "Raz dziennie pyta github.com, czy jest nowsza wersja rztray. Wysyła tylko numer wersji rztray.";
            update_checking: &'static str = "Checking...", "Sprawdzanie...";
            update_failed: &'static str = "Could not check", "Nie udało się sprawdzić";
            release_notes: &'static str = "Release notes", "Informacje o wersji";
            check_now: &'static str = "Check now", "Sprawdź teraz";
            install: &'static str = "Install", "Zainstaluj";
        }
    };
}

/// Under "Check for updates": a newer version is out.
pub fn update_available(version: &str) -> String {
    match lang() {
        Lang::En => format!("rztray {version} is available"),
        Lang::Pl => format!("Dostępna jest wersja rztray {version}"),
    }
}

/// The tray menu's line for it; opens the settings.
pub fn update_menu(version: &str) -> String {
    format!("{}...", update_available(version))
}

/// Under "Check for updates": no newer version, as of `date`.
pub fn up_to_date(date: &str) -> String {
    match lang() {
        Lang::En => format!("Up to date, checked {date}"),
        Lang::Pl => format!("Wersja aktualna, sprawdzono {date}"),
    }
}

pub fn update_choice_failed(e: &str) -> String {
    match lang() {
        Lang::En => format!("Update check setting not saved: {e}"),
        Lang::Pl => format!("Nie zapisano ustawienia sprawdzania aktualizacji: {e}"),
    }
}

/// Under "Check for updates" while installing.
pub fn installing(version: &str) -> String {
    match lang() {
        Lang::En => format!("Downloading rztray {version}..."),
        Lang::Pl => format!("Pobieranie rztray {version}..."),
    }
}

/// Under "Check for updates": installing failed, or the UI stopped
/// waiting for it.
pub fn install_failed(version: &str, why: &Why) -> String {
    match (lang(), why) {
        (Lang::En, Why::TimedOut) => format!("Installing rztray {version} did not finish"),
        (Lang::Pl, Why::TimedOut) => format!("Instalacja rztray {version} nie została ukończona"),
        (Lang::En, _) => format!("Could not install rztray {version}"),
        (Lang::Pl, _) => format!("Nie udało się zainstalować rztray {version}"),
    }
}

/// Under the failure's line: why, and the files left behind.
pub fn install_failed_detail(why: &Why, left: &[String]) -> String {
    let why = match (lang(), why) {
        (Lang::En, Why::NotFound) => "Its files were not found on github.com.".to_string(),
        (Lang::Pl, Why::NotFound) => "Nie znaleziono jej plików na github.com.".to_string(),
        (Lang::En, Why::Download) => "The download failed.".to_string(),
        (Lang::Pl, Why::Download) => "Pobieranie nie powiodło się.".to_string(),
        (Lang::En, Why::Checksum) => {
            "The files did not match their checksums.".to_string()
        }
        (Lang::Pl, Why::Checksum) => {
            "Pliki nie zgadzały się z sumami kontrolnymi.".to_string()
        }
        (Lang::En, Why::Folder(f)) => format!("Could not write to {f}."),
        (Lang::Pl, Why::Folder(f)) => format!("Nie udało się zapisać w {f}."),
        (Lang::En, Why::TimedOut) => "No answer in 5 minutes; it may still finish.".to_string(),
        (Lang::Pl, Why::TimedOut) => {
            "Brak odpowiedzi od 5 minut; może jeszcze się zakończyć.".to_string()
        }
        (Lang::En, Why::Broken(f)) => format!(
            "Its files could not all be put back: if rztray.exe is missing in {f}, rename rztray.exe.old to rztray.exe."
        ),
        (Lang::Pl, Why::Broken(f)) => format!(
            "Nie udało się przywrócić wszystkich plików: jeśli w {f} brakuje rztray.exe, zmień nazwę rztray.exe.old na rztray.exe."
        ),
    };
    if left.is_empty() {
        return why;
    }
    // Always in rztray's folder: named by file name.
    let names: Vec<&str> = left
        .iter()
        .map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p))
        .collect();
    let files = names.join(", ");
    match lang() {
        Lang::En => format!("{why} Left in its folder: {files}; removed at the next start."),
        Lang::Pl => format!(
            "{why} W jego folderze pozostało: {files}; zostanie usunięte przy następnym uruchomieniu."
        ),
    }
}

/// Under "Check for updates": installed while rztray ran on.
pub fn installed(version: &str) -> String {
    match lang() {
        Lang::En => format!("rztray {version} is installed"),
        Lang::Pl => format!("Zainstalowano rztray {version}"),
    }
}

/// Under that line.
pub fn installed_detail() -> &'static str {
    match lang() {
        Lang::En => "It runs from the next time rztray starts.",
        Lang::Pl => "Zadziała od następnego uruchomienia rztray.",
    }
}

/// Under "Check for updates": rztray installed the version that runs.
pub fn updated(version: &str) -> String {
    match lang() {
        Lang::En => format!("Updated to rztray {version}"),
        Lang::Pl => format!("Zaktualizowano do rztray {version}"),
    }
}

/// The demo's Install button.
#[cfg(any(test, feature = "demo"))]
pub fn demo_install() -> &'static str {
    match lang() {
        Lang::En => "The demo cannot install updates.",
        Lang::Pl => "Wersja demonstracyjna nie instaluje aktualizacji.",
    }
}

/// Asked before installing (OK and Cancel, Cancel by default).
#[cfg(any(test, not(feature = "demo")))]
pub fn install_confirm(version: &str, folder: &str) -> String {
    match lang() {
        Lang::En => format!(
            "Install rztray {version}?\n\nrztray downloads it from github.com, checks it against the release's checksums, replaces its program files in {folder} and starts again. Your device settings are not touched."
        ),
        Lang::Pl => format!(
            "Zainstalować rztray {version}?\n\nrztray pobierze ją z github.com, sprawdzi sumy kontrolne wydania, zastąpi swoje pliki programu w {folder} i uruchomi się ponownie. Ustawienia urządzeń pozostaną bez zmian."
        ),
    }
}

/// Why installing is refused, and what to do instead.
#[cfg(any(test, not(feature = "demo")))]
pub fn install_refused(r: Refusal) -> String {
    let releases = format!("{REPO}/releases");
    let (en, pl) = match r {
        Refusal::Busy => {
            return match lang() {
                Lang::En => {
                    "rztray is still checking for or installing an update. Try again in a moment."
                        .into()
                }
                Lang::Pl => {
                    "rztray wciąż sprawdza lub instaluje aktualizację. Spróbuj ponownie za chwilę."
                        .into()
                }
            }
        }
        Refusal::WinGet => {
            return match lang() {
                Lang::En => "rztray was installed with winget. Update it with winget upgrade rztray.".into(),
                Lang::Pl => "rztray zainstalowano przez winget. Zaktualizuj go poleceniem winget upgrade rztray.".into(),
            }
        }
        Refusal::Off => ("update checks are turned off", "sprawdzanie aktualizacji jest wyłączone"),
        Refusal::NoFolder => (
            "the folder it runs from cannot be told",
            "nie da się ustalić folderu, z którego działa",
        ),
        Refusal::NotRztray => (
            "it does not run as rztray.exe",
            "nie działa jako rztray.exe",
        ),
        Refusal::Link => (
            "it runs through a link",
            "działa przez dowiązanie",
        ),
    };
    match lang() {
        Lang::En => format!(
            "rztray cannot install this update itself: {en}.\n\nDownload it from {releases} instead."
        ),
        Lang::Pl => format!(
            "rztray nie zainstaluje tej aktualizacji sam: {pl}.\n\nPobierz ją ze strony {releases}."
        ),
    }
}

/// After a swap that could not be undone: what to do by hand.
#[cfg(any(test, not(feature = "demo")))]
pub fn install_broken(version: &str, folder: &str) -> String {
    match lang() {
        Lang::En => format!(
            "rztray could not install {version}, and could not put all of its files back.\n\nIn {folder}: if rztray.exe is missing, rename rztray.exe.old to rztray.exe (and rzctl.exe.old to rzctl.exe if rzctl.exe is missing). rztray does not start again by itself."
        ),
        Lang::Pl => format!(
            "rztray nie zainstalował wersji {version} i nie przywrócił wszystkich swoich plików.\n\nW {folder}: jeśli brakuje rztray.exe, zmień nazwę rztray.exe.old na rztray.exe (a rzctl.exe.old na rzctl.exe, jeśli brakuje rzctl.exe). rztray nie uruchomi się ponownie sam."
        ),
    }
}

/// Before the restart, the tray gone.
#[cfg(any(test, not(feature = "demo")))]
pub fn install_restart(version: &str) -> String {
    match lang() {
        Lang::En => format!("rztray {version} is installed. rztray starts again when you close this message."),
        Lang::Pl => format!("Zainstalowano rztray {version}. rztray uruchomi się ponownie po zamknięciu tego komunikatu."),
    }
}

/// The new exe did not start.
#[cfg(any(test, not(feature = "demo")))]
pub fn install_restart_failed(version: &str, folder: &str, error: &str) -> String {
    match lang() {
        Lang::En => format!(
            "rztray {version} is installed but could not be started: {error}\n\nStart rztray.exe from {folder}."
        ),
        Lang::Pl => format!(
            "Zainstalowano rztray {version}, ale nie udało się go uruchomić: {error}\n\nUruchom rztray.exe z {folder}."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, lock_lang};
    use crate::update::installer::Refusal;

    /// Every text of the update's states and messages, in `lang`.
    fn all(lang: Lang) -> Vec<String> {
        let _lang = lock_lang();
        i18n::set(lang);
        let f = r"C:\x\rztray";
        let left = vec![format!(r"{f}\rztray.exe.new")];
        let whys = [
            Why::NotFound,
            Why::Download,
            Why::Checksum,
            Why::Folder(f.into()),
            Why::TimedOut,
            Why::Broken(f.into()),
        ];
        let mut v = vec![
            update_available("9.0.0"),
            update_menu("9.0.0"),
            up_to_date("2026-11-11"),
            installing("9.0.0"),
            installed("9.0.0"),
            installed_detail().to_string(),
            updated("9.0.0"),
            demo_install().to_string(),
            install_confirm("9.0.0", f),
            install_broken("9.0.0", f),
            install_restart("9.0.0"),
            install_restart_failed("9.0.0", f, "error"),
        ];
        for w in &whys {
            v.push(install_failed("9.0.0", w));
            v.push(install_failed_detail(w, &[]));
            v.push(install_failed_detail(w, &left));
        }
        for r in [
            Refusal::Off,
            Refusal::NoFolder,
            Refusal::NotRztray,
            Refusal::WinGet,
            Refusal::Link,
            Refusal::Busy,
        ] {
            v.push(install_refused(r));
        }
        v
    }

    #[test]
    fn every_update_state_and_message_has_both_languages() {
        let (en, pl) = (all(Lang::En), all(Lang::Pl));
        assert_eq!(en.len(), pl.len());
        for (e, p) in en.iter().zip(&pl) {
            assert!(!e.trim().is_empty() && !p.trim().is_empty());
            assert_ne!(e, p, "not translated");
        }
        // What each must name.
        let has = |texts: &[String], i: usize, what: &str| {
            assert!(texts[i].contains(what), "{:?} lacks {what:?}", texts[i])
        };
        for t in [&en, &pl] {
            has(t, 8, r"C:\x\rztray");
            has(t, 8, "github.com");
            has(t, 9, "rztray.exe.old");
            has(t, 9, r"C:\x\rztray");
            has(t, 11, r"C:\x\rztray");
            // The detail with a file left names it.
            let left: Vec<_> = t.iter().filter(|s| s.contains("rztray.exe.new")).collect();
            assert_eq!(left.len(), 6);
            // Refusals point to the Releases page, or to winget.
            let refusals = &t[t.len() - 6..];
            for (i, r) in refusals.iter().enumerate() {
                match i {
                    3 => assert!(r.contains("winget upgrade"), "{r}"),
                    5 => {}
                    _ => assert!(r.contains(&format!("{REPO}/releases")), "{r}"),
                }
            }
        }
    }
}

//! The tray icon's tooltip and menu.

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! tray_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            menu_settings: &'static str = "Settings...", "Ustawienia...";
            refresh: &'static str = "Refresh", "Odśwież";
            start_with_windows: &'static str = "Start with Windows", "Uruchamiaj z systemem";
            exit: &'static str = "Exit", "Zakończ";
            charging_paren: &'static str = " (charging)", " (ładowanie)";
        }
    };
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod preferences;
#[cfg(test)]
mod preview_tests;

use preferences::{Preferences, settings_path};
use slint::ComponentHandle;

slint::include_modules!();

fn apply(window: &AppWindow, preferences: Preferences) {
    let locale = sys_locale::get_locale();
    let language = preferences.translation(locale.as_deref());
    slint::select_bundled_translation(language).expect("Missing bundled UI language");
    window.set_language(preferences.language);
    window.set_appearance(preferences.appearance);
}

fn update(window: &AppWindow, language: i32, appearance: i32) {
    let preferences = Preferences {
        language,
        appearance,
    };
    apply(window, preferences);
    let saved = settings_path().is_some_and(|path| preferences.save(&path).is_ok());
    window.set_save_failed(!saved);
}

fn main() -> Result<(), slint::PlatformError> {
    let window = AppWindow::new()?;
    window.set_version(env!("CARGO_PKG_VERSION").into());
    let preferences = settings_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| Preferences::parse(&text))
        .unwrap_or_default();
    apply(&window, preferences);
    let weak = window.as_weak();
    window.on_choose_language(move |language| {
        if let Some(window) = weak.upgrade() {
            update(&window, language, window.get_appearance());
        }
    });
    let weak = window.as_weak();
    window.on_choose_appearance(move |appearance| {
        if let Some(window) = weak.upgrade() {
            update(&window, window.get_language(), appearance);
        }
    });
    window.run()
}

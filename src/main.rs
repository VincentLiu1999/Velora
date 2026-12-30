#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod preferences;
#[cfg(test)]
mod preview_tests;
mod units;

use preferences::{Preferences, settings_path};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};
use velora::core::{Controller, Failure, Status};

slint::include_modules!();

impl From<Status> for CoreState {
    fn from(status: Status) -> Self {
        match status {
            Status::Unavailable => Self::Unavailable,
            Status::Stopped => Self::Stopped,
            Status::Starting => Self::Starting,
            Status::Running => Self::Running,
            Status::Stopping => Self::Stopping,
            Status::Failed(Failure::Internal) => Self::Failed,
            Status::Failed(Failure::InvalidConfiguration) => Self::InvalidConfig,
            Status::Failed(Failure::UnexpectedExit) => Self::UnexpectedExit,
            Status::Failed(Failure::PolicyDenied) => Self::Blocked,
        }
    }
}

fn setup_core(window: &AppWindow) {
    let weak = window.as_weak();
    #[cfg(feature = "mihomo")]
    let backend: Option<std::sync::Arc<dyn velora::core::EmbeddedCore>> =
        Some(std::sync::Arc::new(velora::mihomo::Mihomo));
    #[cfg(not(feature = "mihomo"))]
    let backend = None;
    let controller = Controller::new(backend, move |status| {
        let _ = weak.upgrade_in_event_loop(move |window| {
            window.global::<Core>().set_state(status.into());
        });
    });
    let core = window.global::<Core>();
    core.set_state(controller.status().into());
    let controller = Rc::new(RefCell::new(controller));
    let start = controller.clone();
    core.on_start(move || start.borrow_mut().start());
    core.on_stop(move || controller.borrow().stop());
}

fn set_rates(preview: &Preview<'_>, download: u64, upload: u64) {
    preview.set_download(units::rate(download));
    preview.set_upload(units::rate(upload));
}

fn setup_preview(window: &AppWindow) {
    let preview = window.global::<Preview>();
    set_rates(&preview, 12_480_000, 820_000);
    preview.on_format_bytes(|bytes| units::amount(bytes as u64).into());
    // The sample plans use whole gigabytes because Slint integers are 32-bit.
    preview.on_format_quota(|used, limit| {
        let gb = |n: i32| units::amount(n as u64 * 1_000_000_000);
        format!("{}  /  {}", gb(used), gb(limit)).into()
    });
}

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
    setup_preview(&window);
    setup_core(&window);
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

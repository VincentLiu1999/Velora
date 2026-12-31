#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod install;
mod preferences;
#[cfg(test)]
mod preview_tests;
#[cfg(feature = "mihomo")]
mod profile_windows;
#[cfg(feature = "mihomo")]
mod profiles;
// Exercise the transaction protocol only with an isolated settings backend.
#[cfg(all(test, feature = "mihomo"))]
mod system_proxy;
mod tray;
mod units;
mod update_ui;
mod updates;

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

// Revoke the approved selection before the core can tear down its listener.
// Hiding the window never goes through this path.
fn bind_shutdown(window: &AppWindow, stop: impl Fn() + 'static, quit: impl Fn() + 'static) {
    let weak = window.as_weak();
    window.global::<Core>().on_stop(move || {
        if let Some(window) = weak.upgrade() {
            window.global::<Relay>().invoke_cancel();
        }
        stop();
    });
    let weak = window.as_weak();
    window.global::<Desktop>().on_exit(move || {
        if let Some(window) = weak.upgrade() {
            window.global::<Core>().invoke_stop();
        }
        quit();
    });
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
            if status != Status::Running {
                window.global::<Relay>().invoke_cancel();
            }
        });
    });
    let core = window.global::<Core>();
    core.set_state(controller.status().into());
    let controller = Rc::new(RefCell::new(controller));
    let start = controller.clone();
    core.on_start(move || start.borrow_mut().start());
    bind_shutdown(
        window,
        move || controller.borrow().stop(),
        || {
            let _ = slint::quit_event_loop();
        },
    );
    // Startup policy is evaluated once, never when reapplying preferences.
    if core.get_auto_start_core() && core.get_can_start() {
        core.invoke_start();
    }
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
    window
        .global::<Relay>()
        .set_preferred_port(preferences.local_proxy_port.into());
    window
        .global::<Desktop>()
        .set_close_to_tray(preferences.close_to_tray);
    let core = window.global::<Core>();
    core.set_auto_start_core(preferences.auto_start_core);
    core.set_auto_system_proxy(preferences.auto_system_proxy);
    let updater = window.global::<Updater>();
    updater.set_check_on_launch(preferences.check_on_launch);
    updater.set_include_previews(preferences.include_previews);
}

fn update(window: &AppWindow, change: impl FnOnce(&mut Preferences)) {
    let core = window.global::<Core>();
    let mut preferences = Preferences {
        language: window.get_language(),
        appearance: window.get_appearance(),
        close_to_tray: window.global::<Desktop>().get_close_to_tray(),
        local_proxy_port: window.global::<Relay>().get_preferred_port() as u16,
        auto_start_core: core.get_auto_start_core(),
        auto_system_proxy: core.get_auto_system_proxy(),
        check_on_launch: window.global::<Updater>().get_check_on_launch(),
        include_previews: window.global::<Updater>().get_include_previews(),
    };
    change(&mut preferences);
    apply(window, preferences);
    let saved = settings_path().is_some_and(|path| preferences.save(&path).is_ok());
    window.set_save_failed(!saved);
}

fn main() -> Result<(), slint::PlatformError> {
    let window = AppWindow::new()?;
    setup_preview(&window);
    window.set_version(env!("CARGO_PKG_VERSION").into());
    let preferences = settings_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| Preferences::parse(&text))
        .unwrap_or_default();
    apply(&window, preferences);
    let relay = window.global::<Relay>();
    relay.set_enabled(cfg!(feature = "local-proxy"));
    #[cfg(feature = "local-proxy")]
    {
        if preferences.local_proxy_port != 0 {
            relay.set_port_text(preferences.local_proxy_port.to_string().into());
        }
        let weak = window.as_weak();
        relay.on_remember_port(move |port| {
            if let Some(window) = weak.upgrade() {
                update(&window, |prefs| prefs.local_proxy_port = port as u16);
            }
        });
    }
    #[cfg(feature = "mihomo")]
    profiles::setup(&window);
    setup_core(&window);
    update_ui::setup(&window);
    let weak = window.as_weak();
    window.on_choose_language(move |language| {
        if let Some(window) = weak.upgrade() {
            update(&window, |prefs| prefs.language = language);
        }
    });
    let weak = window.as_weak();
    window.on_choose_appearance(move |appearance| {
        if let Some(window) = weak.upgrade() {
            update(&window, |prefs| prefs.appearance = appearance);
        }
    });
    let weak = window.as_weak();
    window.global::<Core>().on_toggle_auto_start(move || {
        if let Some(window) = weak.upgrade() {
            update(&window, |prefs| {
                prefs.auto_start_core = !prefs.auto_start_core
            });
        }
    });
    let weak = window.as_weak();
    window.global::<Core>().on_toggle_auto_proxy(move || {
        if let Some(window) = weak.upgrade() {
            update(&window, |prefs| {
                prefs.auto_system_proxy = !prefs.auto_system_proxy
            });
        }
    });
    tray::run(&window)
}

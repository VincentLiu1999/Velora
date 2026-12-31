use super::*;
use crate::{CoreState, Preferences, Preview, preview_tests::Headless};
use slint::platform::{Key, WindowEvent};
use std::{cell::Cell, rc::Rc};

fn fixture() -> AppWindow {
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    let window = AppWindow::new().unwrap();
    crate::apply(
        &window,
        Preferences {
            language: 1,
            appearance: 1,
            ..Default::default()
        },
    );
    window.window().set_size(slint::PhysicalSize::new(852, 560));
    window.global::<Desktop>().set_available(true);
    window.show().unwrap();
    window
}

#[test]
fn close_requires_a_working_icon_and_exit_always_bypasses_the_preference() {
    let window = fixture();
    let desktop = window.global::<Desktop>();
    let exits = Rc::new(Cell::new(0));
    let count = exits.clone();
    desktop.on_exit(move || count.set(count.get() + 1));
    close(&window, || {
        panic!("default close must not depend on the shell")
    });
    assert_eq!(exits.get(), 1);
    desktop.set_close_to_tray(true);
    let weak = window.as_weak();
    window
        .window()
        .on_close_requested(move || close(&weak.unwrap(), || true));
    window.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(!window.window().is_visible());
    assert_eq!(exits.get(), 1);
    assert!(
        !menu(&window)
            .iter()
            .any(|item| item.action == Some(Command::Hide))
    );
    refresh(&window, false);
    assert!(window.window().is_visible() && !desktop.get_available());
    execute(&window, Command::Hide, || false);
    assert!(window.window().is_visible());
    close(&window, || false);
    assert_eq!(exits.get(), 2);
    for _ in 0..3 {
        execute(&window, Command::Hide, || true);
        assert!(!window.window().is_visible());
        execute(&window, Command::Show, || unreachable!());
        assert!(window.window().is_visible());
    }
    execute(&window, Command::Exit, || unreachable!());
    assert_eq!(exits.get(), 3);
    window.hide().unwrap();
}

#[test]
fn menu_uses_current_status_and_rejects_stale_actions() {
    let window = fixture();
    let core = window.global::<Core>();
    let record = Rc::new(Cell::new(None));
    let start = record.clone();
    core.on_start(move || start.set(Some(Command::Start)));
    let stop = record.clone();
    core.on_stop(move || stop.set(Some(Command::Stop)));
    for state in [
        CoreState::Unavailable,
        CoreState::Stopped,
        CoreState::Starting,
        CoreState::Running,
        CoreState::Stopping,
        CoreState::Failed,
        CoreState::Blocked,
    ] {
        core.set_state(state);
        let has = |action| menu(&window).iter().any(|i| i.action == Some(action));
        assert_eq!(has(Command::Start), core.get_can_start());
        assert_eq!(has(Command::Stop), core.get_active());
        assert!(!has(Command::ProxySettings) && !has(Command::StopProxy));
        assert!(has(Command::Show) && has(Command::Hide) && has(Command::Exit));
        for command in [Command::Start, Command::Stop] {
            execute(&window, command, || unreachable!());
            assert_eq!(record.take(), has(command).then_some(command));
        }
        let english = menu(&window);
        assert!(
            english
                .iter()
                .any(|item| item.label.contains(core.get_status().as_str())
                    && item.label.contains("No traffic routed"))
        );
        slint::select_bundled_translation("zh-CN").unwrap();
        for (en, zh) in english.iter().zip(menu(&window)) {
            assert_eq!(en.action, zh.action);
            if !en.label.is_empty() {
                assert_ne!(en.label, zh.label);
            }
        }
        slint::select_bundled_translation("en").unwrap();
    }
    window.hide().unwrap();
}

#[cfg(feature = "local-proxy")]
#[test]
fn proxy_shortcut_restores_the_windows_panel_without_discarding_catalog_work() {
    use crate::{CatalogRow, ProfileStatus, Profiles};
    let window = fixture();
    let page = window.global::<Preview>();
    let profiles = window.global::<Profiles>();
    let relay = window.global::<Relay>();
    relay.set_enabled(true);
    relay.on_check(|| panic!("opening settings must not check the node"));
    relay.on_start(|| panic!("opening settings must not start the proxy"));
    profiles.on_cancel(|| panic!("navigation discarded an edit"));
    page.set_page(2);
    slint::platform::update_timers_and_animations();
    execute(&window, Command::Hide, || true);
    let open = || execute(&window, Command::ProxySettings, || unreachable!());
    let blocked = || {
        assert!(
            !menu(&window)
                .iter()
                .any(|item| item.action == Some(Command::ProxySettings))
        );
        open(); // A menu opened before the edit cannot navigate either.
        slint::platform::update_timers_and_animations();
        assert_eq!(page.get_page(), 2);
        assert!(!window.window().is_visible());
    };
    profiles.set_entering(true);
    blocked();
    profiles.set_entering(false);
    profiles.set_editing(true);
    blocked();
    profiles.set_editing(false);
    profiles.set_status(ProfileStatus::Fetching);
    blocked();
    profiles.set_status(ProfileStatus::Idle);
    profiles.set_review(Rc::new(slint::VecModel::from(vec![CatalogRow::default()])).into());
    blocked();
    profiles.set_review(Default::default());
    open();
    assert!(window.window().is_visible());
    assert_eq!(page.get_page(), 5);
    // Only the Windows tab displays the tray availability hint.
    slint::platform::update_timers_and_animations();
    let panel = window.window().take_snapshot().unwrap();
    window.global::<Desktop>().set_available(false);
    let changed = window.window().take_snapshot().unwrap();
    assert!(panel.as_bytes() != changed.as_bytes());
    window.hide().unwrap();
}

#[cfg(feature = "local-proxy")]
#[test]
fn check_menu_shows_only_status_and_cancels_only_the_same_pending_check() {
    let window = fixture();
    let core = window.global::<Core>();
    let relay = window.global::<Relay>();
    core.set_state(CoreState::Running);
    relay.set_enabled(true);
    relay.set_port(23456);
    relay.set_state(RelayState::Listening);
    relay.set_check_serial(7);
    relay.on_check(|| panic!("tray must not start checks"));
    relay.on_cancel(|| panic!("unexpected proxy stop"));
    let cancelled = Rc::new(Cell::new(0));
    let calls = cancelled.clone();
    relay.on_cancel_check(move || calls.set(calls.get() + 1));
    let cancel = || execute(&window, Command::CancelCheck(7), || unreachable!());
    let has = |action| menu(&window).iter().any(|item| item.action == Some(action));
    execute(&window, Command::Hide, || true);
    for state in [
        CheckState::Idle,
        CheckState::Checking,
        CheckState::Passed,
        CheckState::Timeout,
        CheckState::Cancelled,
    ] {
        relay.set_check_state(state);
        let english = menu(&window);
        assert!(has(Command::ProxySettings) && has(Command::StopProxy));
        assert_eq!(has(Command::CancelCheck(7)), state == CheckState::Checking);
        assert!(
            english
                .iter()
                .any(|item| item.action.is_none() && item.label == relay.get_check_status())
        );
        slint::select_bundled_translation("zh-CN").unwrap();
        for (en, zh) in english.iter().zip(menu(&window)) {
            assert_eq!(en.action, zh.action);
            if !en.label.is_empty() {
                assert_ne!(en.label, zh.label);
            }
        }
        slint::select_bundled_translation("en").unwrap();
        cancel();
        assert_eq!(cancelled.take(), i32::from(state == CheckState::Checking));
    }
    relay.set_check_state(CheckState::Checking);
    relay.set_check_serial(8);
    assert!(has(Command::CancelCheck(8)));
    cancel();
    relay.set_check_serial(7);
    core.set_state(CoreState::Stopping);
    assert!(!has(Command::CancelCheck(7)));
    cancel();
    core.set_state(CoreState::Running);
    relay.set_state(RelayState::Stopping);
    assert!(!has(Command::StopProxy) && !has(Command::CancelCheck(7)));
    execute(&window, Command::StopProxy, || unreachable!());
    cancel();
    assert_eq!(cancelled.get(), 0);
    assert!(!window.window().is_visible());
}

#[test]
fn windows_panel_is_keyboard_accessible_at_minimum_size() {
    let window = fixture();
    if cfg!(feature = "mihomo") {
        window.global::<Core>().set_state(CoreState::Running);
    }
    window.global::<Preview>().set_page(5);
    let desktop = window.global::<Desktop>();
    let weak = window.as_weak();
    desktop.on_toggle_close(move || {
        let app = weak.unwrap();
        let ui = app.global::<Desktop>();
        ui.set_close_to_tray(!ui.get_close_to_tray());
    });
    let press = |key: Key| {
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    };
    let capture = || {
        slint::platform::update_timers_and_animations();
        window.window().take_snapshot().unwrap()
    };
    let general = capture();
    for _ in 0..9 {
        press(Key::Tab);
    }
    press(Key::Return);
    let panel = capture();
    assert!(general.as_bytes() != panel.as_bytes());
    press(Key::Tab);
    press(Key::Tab);
    press(Key::Return);
    assert!(desktop.get_close_to_tray());
    let light = capture();
    assert!(panel.as_bytes() != light.as_bytes());
    let hint = desktop.get_hint();
    slint::select_bundled_translation("zh-CN").unwrap();
    window.set_appearance(2);
    assert_ne!(hint, desktop.get_hint());
    let dark = capture();
    assert!(light.as_bytes() != dark.as_bytes());
    desktop.set_available(false);
    window.set_save_failed(true);
    assert!(dark.as_bytes() != capture().as_bytes());
    window.hide().unwrap();
}

#[test]
#[ignore = "requires an interactive Windows shell; briefly registers a test icon"]
fn register_refresh_and_remove_native_icon_twice() {
    let window = fixture();
    let image = window.global::<Desktop>().get_logo();
    for _ in 0..2 {
        let tray = Tray::new(&image, |_, _| {}).unwrap();
        assert!(tray.ensure());
        assert!(tray.ensure());
        drop(tray);
    }
    window.hide().unwrap();
}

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

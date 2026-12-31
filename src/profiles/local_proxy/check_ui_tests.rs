//! Keyboard and pointer tests with local UI callbacks only. Never start the core.
use crate::{
    AppWindow, CatalogRow, CheckState, Core, CoreState, Preview, Profiles, Relay, RelayState,
    preview_tests::Headless,
};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, VecModel};
use std::{cell::Cell, rc::Rc};

fn press(window: &AppWindow, key: Key) {
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

fn fixture() -> AppWindow {
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    let window = AppWindow::new().unwrap();
    slint::select_bundled_translation("en").unwrap();
    window.set_appearance(1);
    window.global::<Preview>().set_page(5);
    let profiles = window.global::<Profiles>();
    profiles.set_nodes(
        Rc::new(VecModel::from(vec![CatalogRow {
            name: "Example ".repeat(15).into(),
            kind: "hysteria2".into(),
            change: 0,
        }]))
        .into(),
    );
    profiles.set_has_parameters(true);
    window.global::<Core>().set_state(CoreState::Running);
    window.global::<Relay>().set_enabled(true);
    window.window().set_size(slint::PhysicalSize::new(852, 560));
    window.show().unwrap();
    slint::platform::update_timers_and_animations();
    let _ = window.window().take_snapshot().unwrap();
    for _ in 0..9 {
        press(&window, Key::Tab);
    }
    press(&window, Key::Return); // Windows
    window
}

#[test]
fn manual_check_is_cancellable_and_shows_only_the_last_result() {
    let window = fixture();
    let ui = window.global::<Relay>();
    let core = window.global::<Core>();
    let capture = || {
        slint::platform::update_timers_and_animations();
        window.window().take_snapshot().unwrap()
    };
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let weak = window.as_weak();
    ui.on_check(move || {
        count.set(count.get() + 1);
        weak.unwrap()
            .global::<Relay>()
            .set_check_state(CheckState::Checking);
    });
    let weak = window.as_weak();
    ui.on_cancel_check(move || {
        weak.unwrap()
            .global::<Relay>()
            .set_check_state(CheckState::Cancelled);
    });
    ui.set_state(RelayState::Starting);
    ui.set_port(65535);
    assert!(!ui.get_can_check());
    ui.set_state(RelayState::Listening);
    assert!(ui.get_can_check());
    let _ = capture();
    press(&window, Key::Tab); // Exit (no tray in this fixture)
    press(&window, Key::Tab); // Check Google
    let idle = capture();
    assert_eq!(calls.get(), 0);
    assert!(ui.get_check_status().contains("No check yet"));
    press(&window, Key::Return);
    let checking = capture();
    assert_eq!(calls.get(), 1);
    assert_eq!(ui.get_check_state(), CheckState::Checking);
    assert!(checking.as_bytes() != idle.as_bytes());
    slint::select_bundled_translation("zh-CN").unwrap();
    window.set_appearance(2);
    let dark = capture();
    assert!(dark.as_bytes() != checking.as_bytes());
    press(&window, Key::Return);
    assert_eq!(ui.get_check_state(), CheckState::Cancelled);
    assert_eq!(ui.get_state(), RelayState::Listening);
    assert!(capture().as_bytes() != dark.as_bytes());
    press(&window, Key::Return);
    assert_eq!(calls.get(), 2);
    assert_eq!(ui.get_check_state(), CheckState::Checking);
    let mut labels = std::collections::BTreeSet::new();
    for (language, appearance, prefix) in [("en", 1, "Last check:"), ("zh-CN", 2, "上次检查：")]
    {
        slint::select_bundled_translation(language).unwrap();
        window.set_appearance(appearance);
        for state in [
            CheckState::Timeout,
            CheckState::Connection,
            CheckState::Tls,
            CheckState::Response,
            CheckState::Failed,
            CheckState::Cancelled,
            CheckState::Passed,
        ] {
            ui.set_check_state(state);
            let status = ui.get_check_status();
            assert!(status.starts_with(prefix));
            assert!(labels.insert(status.to_string()));
            assert!(capture().as_bytes() != idle.as_bytes());
        }
        assert!(ui.get_check_status().contains("Google"));
        assert!(ui.get_check_status().contains("204"));
    }
    assert_eq!(calls.get(), 2);
    core.set_state(CoreState::Stopping);
    assert!(!ui.get_can_check());
    assert!(ui.get_check_status().is_empty());
    ui.set_state(RelayState::Stopping);
    core.set_state(CoreState::Running);
    assert!(ui.get_check_status().is_empty());
    window.hide().unwrap();
}

#[test]
fn repeated_clicks_on_start_or_back_do_not_check_the_node() {
    let window = fixture();
    let ui = window.global::<Relay>();
    ui.set_state(RelayState::Review);
    let weak = window.as_weak();
    ui.on_start(move || {
        let window = weak.unwrap();
        let relay = window.global::<Relay>();
        relay.set_port(65535);
        relay.set_state(RelayState::Listening);
    });
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    ui.on_check(move || count.set(count.get() + 1));
    let click = |x| {
        slint::platform::update_timers_and_animations();
        let _ = window.window().take_snapshot().unwrap();
        let position = slint::LogicalPosition::new(x, 490.);
        let button = PointerEventButton::Left;
        window
            .window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        window
            .window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    click(599.); // Start
    assert_eq!(ui.get_state(), RelayState::Listening);
    click(599.); // Proxy preview
    click(326.); // No check action in the preview
    click(599.); // Back
    click(599.); // Proxy preview
    click(599.); // Back
    assert_eq!(calls.get(), 0);
    click(326.); // Check Google
    assert_eq!(calls.get(), 1);
    window.hide().unwrap();
}

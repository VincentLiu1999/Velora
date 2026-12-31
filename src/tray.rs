//! Keep window visibility independent of the core and subscription lifetimes.
#[cfg(test)]
mod tests;
mod windows;

use crate::{AppWindow, CheckState, Core, Desktop, Relay, RelayState, update};
use slint::winit_030::WinitWindowAccessor;
use slint::{CloseRequestResponse, ComponentHandle, PlatformError, SharedString};
use windows::{Event, Tray};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Show,
    Hide,
    Start,
    Stop,
    ProxySettings,
    CancelCheck(i32),
    StopProxy,
    Exit,
}

struct Item {
    label: SharedString,
    action: Option<Command>,
}

fn can_stop_proxy(relay: &Relay<'_>) -> bool {
    relay.get_enabled()
        && matches!(
            relay.get_state(),
            RelayState::Starting | RelayState::Listening
        )
}

fn pending_check(relay: &Relay<'_>) -> Option<i32> {
    (relay.get_can_check() && relay.get_check_state() == CheckState::Checking)
        .then(|| relay.get_check_serial())
}

fn menu(window: &AppWindow) -> Vec<Item> {
    let desktop = window.global::<Desktop>();
    let core = window.global::<Core>();
    let action = |label, command| Item {
        label,
        action: Some(command),
    };
    let separator = || Item {
        label: SharedString::default(),
        action: None,
    };
    let mut items = vec![action(desktop.get_show_label(), Command::Show)];
    if window.window().is_visible() {
        items.push(action(desktop.get_hide_label(), Command::Hide));
    }
    items.push(separator());
    items.push(Item {
        label: desktop.get_status(),
        action: None,
    });
    let relay = window.global::<Relay>();
    if relay.get_can_check() {
        items.push(Item {
            label: relay.get_check_status(),
            action: None,
        });
    }
    if window.get_can_open_proxy() {
        items.push(action(desktop.get_proxy_label(), Command::ProxySettings));
    }
    if let Some(serial) = pending_check(&relay) {
        items.push(action(
            desktop.get_cancel_check_label(),
            Command::CancelCheck(serial),
        ));
    }
    if can_stop_proxy(&relay) {
        items.push(action(relay.get_stop_label(), Command::StopProxy));
    }
    if core.get_active() {
        items.push(action(desktop.get_stop_label(), Command::Stop));
    } else if core.get_can_start() {
        items.push(action(desktop.get_start_label(), Command::Start));
    }
    items.push(separator());
    items.push(action(desktop.get_exit_label(), Command::Exit));
    items
}

fn show(window: &AppWindow) {
    if !window.window().is_visible() && window.show().is_err() {
        // Do not leave an unreachable background process after losing the native window.
        window.global::<Desktop>().invoke_exit();
        return;
    }
    window.window().set_minimized(false);
    window
        .window()
        .with_winit_window(|native| native.focus_window());
}

fn refresh(window: &AppWindow, available: bool) -> bool {
    window.global::<Desktop>().set_available(available);
    if !available && !window.window().is_visible() {
        show(window);
    }
    available
}

fn execute(window: &AppWindow, command: Command, ensure: impl FnOnce() -> bool) {
    let core = window.global::<Core>();
    let relay = window.global::<Relay>();
    match command {
        Command::Show => show(window),
        Command::Hide if refresh(window, ensure()) => {
            let _ = window.hide();
        }
        // Recheck eligibility: never turn a stale Start selection into a Stop, or vice versa.
        Command::Start if core.get_can_start() => core.invoke_start(),
        Command::Stop if core.get_active() => core.invoke_stop(),
        Command::ProxySettings if window.get_can_open_proxy() => {
            window.invoke_open_proxy();
            show(window);
        }
        Command::CancelCheck(serial) if pending_check(&relay) == Some(serial) => {
            relay.invoke_cancel_check()
        }
        Command::StopProxy if can_stop_proxy(&relay) => relay.invoke_cancel(),
        Command::Exit => window.global::<Desktop>().invoke_exit(),
        _ => (),
    }
}

fn close(window: &AppWindow, ensure: impl FnOnce() -> bool) -> CloseRequestResponse {
    let desktop = window.global::<Desktop>();
    if !desktop.get_close_to_tray() || !refresh(window, ensure()) {
        desktop.invoke_exit();
    }
    CloseRequestResponse::HideWindow
}

pub fn run(window: &AppWindow) -> Result<(), PlatformError> {
    let desktop = window.global::<Desktop>();
    let weak = window.as_weak();
    desktop.on_toggle_close(move || {
        if let Some(window) = weak.upgrade() {
            update(&window, |prefs| prefs.close_to_tray = !prefs.close_to_tray);
        }
    });
    let weak = window.as_weak();
    let tray = Tray::new(&desktop.get_logo(), move |tray, event| {
        let Some(window) = weak.upgrade() else { return };
        let command = match event {
            Event::Open => Some(Command::Show),
            Event::Menu(x, y) => tray.popup(&menu(&window), x, y),
            Event::TaskbarCreated => {
                refresh(&window, tray.ensure());
                None
            }
        };
        if let Some(command) = command {
            execute(&window, command, || tray.ensure());
        }
    });
    desktop.set_available(tray.as_ref().is_some_and(|tray| tray.ensure()));
    let weak = window.as_weak();
    let shell = tray.as_ref().map(std::rc::Rc::downgrade);
    window.window().on_close_requested(move || {
        let Some(window) = weak.upgrade() else {
            return CloseRequestResponse::HideWindow;
        };
        close(&window, || {
            shell
                .as_ref()
                .and_then(std::rc::Weak::upgrade)
                .is_some_and(|tray| tray.ensure())
        })
    });
    window.show()?;
    let result = slint::run_event_loop_until_quit();
    drop(tray);
    window.hide()?;
    result
}

#[cfg(all(test, feature = "local-proxy"))]
#[test]
fn proxy_stop_menu_tracks_the_listener_not_the_core() {
    slint::platform::set_platform(Box::new(crate::preview_tests::Headless)).unwrap();
    let window = AppWindow::new().unwrap();
    let ui = window.global::<Relay>();
    ui.set_enabled(true);
    window.global::<Core>().set_state(crate::CoreState::Running);
    let stop = || {
        menu(&window)
            .iter()
            .any(|item| item.action == Some(Command::StopProxy))
    };
    assert!(!stop());
    ui.set_state(RelayState::Starting);
    assert!(stop());
    ui.set_port(23456);
    ui.set_state(RelayState::Listening);
    assert!(stop());
    assert!(
        window
            .global::<Desktop>()
            .get_status()
            .contains("127.0.0.1:23456")
    );
    let weak = window.as_weak();
    ui.on_cancel(move || {
        weak.unwrap()
            .global::<Relay>()
            .set_state(RelayState::Stopping)
    });
    execute(&window, Command::StopProxy, || unreachable!());
    assert!(!stop());
    assert_eq!(ui.get_state(), RelayState::Stopping);
    assert!(window.global::<Core>().get_active());
}

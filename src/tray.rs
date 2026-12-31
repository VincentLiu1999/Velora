//! Keep window visibility independent of the core and subscription lifetimes.
#[cfg(test)]
mod tests;
mod windows;

use crate::{AppWindow, Core, Desktop, update};
use slint::winit_030::WinitWindowAccessor;
use slint::{CloseRequestResponse, ComponentHandle, PlatformError, SharedString};
use windows::{Event, Tray};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Show,
    Hide,
    Start,
    Stop,
    Exit,
}

struct Item {
    label: SharedString,
    action: Option<Command>,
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
        let _ = slint::quit_event_loop();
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
    match command {
        Command::Show => show(window),
        Command::Hide if refresh(window, ensure()) => {
            let _ = window.hide();
        }
        // Recheck eligibility: never turn a stale Start selection into a Stop, or vice versa.
        Command::Start if core.get_can_start() => core.invoke_start(),
        Command::Stop if core.get_active() => core.invoke_stop(),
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
    desktop.on_exit(|| {
        let _ = slint::quit_event_loop();
    });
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

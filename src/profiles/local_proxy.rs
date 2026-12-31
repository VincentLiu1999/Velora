//! Explicit, memory-only consent for one exact saved selection. The worker
//! reports only the loopback port or a typed status, never private fields.
use super::*;
use crate::{CheckState, Core, CoreState, Relay, RelayState, preferences::local_port};
use velora::mihomo::forwarding::{CheckResult, Event, LocalProxy};

#[cfg(test)]
mod check_ui_tests;

impl From<CheckResult> for CheckState {
    fn from(result: CheckResult) -> Self {
        match result {
            CheckResult::Passed => Self::Passed,
            CheckResult::Timeout => Self::Timeout,
            CheckResult::Connection => Self::Connection,
            CheckResult::Tls => Self::Tls,
            CheckResult::Response => Self::Response,
            CheckResult::Failed => Self::Failed,
            CheckResult::Cancelled => Self::Cancelled,
        }
    }
}

impl AsRef<[u8]> for PrivateBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(PartialEq)]
struct Selection {
    entry: u64,
    node: Node,
}

impl Selection {
    fn current(book: &Book) -> Option<Self> {
        let entry = book.entries.get(book.active)?;
        let catalog = entry.history.current.as_ref()?;
        let node = catalog.nodes.get(catalog.selected)?;
        node.params.as_ref()?;
        Some(Self {
            entry: entry.id,
            node: node.clone(),
        })
    }

    fn encode(&self) -> Option<PrivateBytes> {
        #[derive(Serialize)]
        struct Input<'a> {
            kind: &'a str,
            params: &'a Parameters,
        }
        let fields = Input {
            kind: &self.node.kind,
            params: self.node.params.as_ref()?,
        };
        let bytes = PrivateBytes(serde_json::to_vec(&fields).ok()?);
        (bytes.0.len() <= 65536).then_some(bytes)
    }
}

#[derive(Default)]
pub(super) struct Binding {
    window: slint::Weak<AppWindow>,
    approved: Option<(Selection, u16)>,
    worker: Option<LocalProxy>,
    changed: bool,
    // Never reuse a serial across workers, even on the same fixed port.
    check_serial: i32,
    check_cancelled: bool,
    // Exercise restoration at the actual revocation boundary. There is no
    // settings adapter, file or override in the application build.
    #[cfg(test)]
    simulated_override: Option<Box<dyn FnOnce()>>,
}

fn eligible(window: &AppWindow) -> bool {
    let ui = window.global::<Profiles>();
    window.global::<Core>().get_state() == CoreState::Running
        && ui.get_available()
        && !ui.get_busy()
        && !ui.get_entering()
        && !ui.get_editing()
        && !ui.get_reviewing()
}

impl Binding {
    // Manual saves and scheduled changes both publish via Session::show.
    pub(super) fn reconcile(&mut self, book: &Book) {
        if let Some((selection, _)) = &self.approved
            && Some(selection) != Selection::current(book).as_ref()
            && let Some(window) = self.window.upgrade()
        {
            self.cancel(&window.global::<Relay>(), true);
        }
    }

    fn revoke(&mut self, ui: &Relay<'_>) {
        self.approved = None;
        ui.set_check_state(CheckState::Idle);
        #[cfg(test)]
        if let Some(restore) = self.simulated_override.take() {
            restore();
        }
    }

    fn cancel(&mut self, ui: &Relay<'_>, changed: bool) {
        self.revoke(ui);
        self.changed |= changed;
        if let Some(worker) = &self.worker {
            ui.set_state(RelayState::Stopping);
            worker.cancel();
        } else {
            ui.set_state(if changed {
                RelayState::Changed
            } else {
                RelayState::Idle
            });
        }
    }

    fn current_listener(&self, window: &AppWindow, book: &Book) -> bool {
        window.global::<Relay>().get_can_check()
            && self
                .approved
                .as_ref()
                .is_some_and(|(selection, _)| Selection::current(book).as_ref() == Some(selection))
    }

    fn check(&mut self, window: &AppWindow, book: &Book) {
        let ui = window.global::<Relay>();
        if ui.get_check_state() == CheckState::Checking || !self.current_listener(window, book) {
            return;
        }
        let Some(worker) = self.worker.as_mut() else {
            return;
        };
        let Some(serial) = self.check_serial.checked_add(1) else {
            ui.set_check_state(CheckState::Failed);
            return;
        };
        self.check_serial = serial;
        ui.set_check_serial(serial);
        self.check_cancelled = false;
        let weak = window.as_weak();
        let started = worker.check(serial, move |result| {
            let _ = weak.upgrade_in_event_loop(move |window| {
                window
                    .global::<Relay>()
                    .invoke_checked(serial, result.into());
            });
        });
        ui.set_check_state(if started {
            CheckState::Checking
        } else {
            CheckState::Failed
        });
    }

    fn check_outcome(
        &self,
        window: &AppWindow,
        book: &Book,
        serial: i32,
        result: CheckState,
    ) -> Option<CheckState> {
        if serial != self.check_serial
            || window.global::<Relay>().get_check_state() != CheckState::Checking
            || !self.current_listener(window, book)
        {
            return None;
        }
        // A cancellation can arrive after the worker posts success, but before
        // the event loop consumes it. The user's cancellation takes precedence.
        Some(if self.check_cancelled {
            CheckState::Cancelled
        } else {
            result
        })
    }

    fn checked(&mut self, window: &AppWindow, book: &Book, serial: i32, result: CheckState) {
        if let Some(outcome) = self.check_outcome(window, book, serial, result)
            && let Some(worker) = &mut self.worker
            && worker.finish_check(serial)
        {
            window.global::<Relay>().set_check_state(outcome);
        }
    }

    fn start(&mut self, window: &AppWindow, book: &Book) {
        let ui = window.global::<Relay>();
        if self.worker.is_some() || !ui.get_reviewing() {
            return;
        }
        let Some((selection, port)) = self.approved.as_ref() else {
            return;
        };
        let port = *port;
        if !eligible(window)
            || Some(selection) != Selection::current(book).as_ref()
            || local_port(&ui.get_port_text()) != Some(port)
        {
            self.cancel(&ui, true);
            return;
        }
        let Some(input) = selection.encode() else {
            self.approved = None;
            ui.set_state(RelayState::Unsupported);
            return;
        };
        ui.set_state(RelayState::Starting);
        let weak = window.as_weak();
        self.worker = LocalProxy::start(input, port, move |event| {
            let code = match event {
                Event::Listening(port) => i32::from(port),
                Event::Stopped => 0,
                Event::Unsupported => -1,
                Event::ResolutionFailed => -2,
                Event::Failed => -3,
                Event::PortUnavailable => -4,
            };
            let _ = weak
                .upgrade_in_event_loop(move |window| window.global::<Relay>().invoke_event(code));
        });
        if self.worker.is_none() {
            self.approved = None;
            ui.set_state(RelayState::Failed);
        }
    }

    fn listening(&self, ui: &Relay<'_>, bound: i32) {
        if ui.get_state() == RelayState::Starting
            && let Some((_, port)) = &self.approved
        {
            ui.set_port(bound);
            ui.set_state(RelayState::Listening);
            // Remember the requested mode, not the assigned ephemeral port.
            if ui.get_preferred_port() != i32::from(*port) {
                ui.invoke_remember_port((*port).into());
            }
        }
    }

    fn event(&mut self, ui: &Relay<'_>, code: i32) {
        if self.worker.is_none() {
            return;
        }
        // A new worker cannot be reserved until the old terminal event is consumed.
        if code > 0 {
            self.listening(ui, code);
            return;
        }
        // An unexpected terminal event may arrive without a prior cancel.
        self.revoke(ui);
        self.worker = None;
        ui.set_port(0);
        ui.set_state(match code {
            _ if self.changed => RelayState::Changed,
            _ if ui.get_state() == RelayState::Stopping => RelayState::Idle,
            0 => RelayState::Idle,
            -1 => RelayState::Unsupported,
            -2 => RelayState::Resolution,
            -4 => RelayState::PortUnavailable,
            _ => RelayState::Failed,
        });
    }
}

pub(super) fn bind(window: &AppWindow, session: &Rc<RefCell<Session>>) {
    let ui = window.global::<Relay>();
    session.borrow().relay.borrow_mut().window = window.as_weak();
    let state = session.clone();
    let weak = window.as_weak();
    ui.on_check(move || {
        if let Some(window) = weak.upgrade() {
            let state = state.borrow();
            state.relay.borrow_mut().check(&window, &state.book);
        }
    });
    let state = session.clone();
    ui.on_cancel_check(move || {
        let state = state.borrow();
        let mut binding = state.relay.borrow_mut();
        binding.check_cancelled = true;
        if let Some(worker) = &binding.worker {
            worker.abort_check();
        }
    });
    let state = session.clone();
    let weak = window.as_weak();
    ui.on_checked(move |serial, result| {
        if let Some(window) = weak.upgrade() {
            let state = state.borrow();
            state
                .relay
                .borrow_mut()
                .checked(&window, &state.book, serial, result);
        }
    });
    let state = session.clone();
    let weak = window.as_weak();
    ui.on_review(move || {
        let Some(window) = weak.upgrade() else { return };
        let state = state.borrow();
        let mut binding = state.relay.borrow_mut();
        if eligible(&window)
            && binding.worker.is_none()
            && !window.global::<Relay>().get_reviewing()
            && let Some(snapshot) = Selection::current(&state.book)
        {
            let ui = window.global::<Relay>();
            let Some(port) = local_port(&ui.get_port_text()) else {
                ui.set_state(RelayState::InvalidPort);
                return;
            };
            binding.approved = Some((snapshot, port));
            binding.changed = false;
            ui.set_state(RelayState::Review);
        }
    });
    let state = session.clone();
    let weak = window.as_weak();
    ui.on_start(move || {
        if let Some(window) = weak.upgrade() {
            let state = state.borrow();
            state.relay.borrow_mut().start(&window, &state.book);
        }
    });
    let state = session.clone();
    let weak = window.as_weak();
    ui.on_cancel(move || {
        if let Some(window) = weak.upgrade() {
            state
                .borrow()
                .relay
                .borrow_mut()
                .cancel(&window.global::<Relay>(), false);
        }
    });
    let state = session.clone();
    let weak = window.as_weak();
    ui.on_event(move |code| {
        if let Some(window) = weak.upgrade() {
            state
                .borrow()
                .relay
                .borrow_mut()
                .event(&window.global::<Relay>(), code);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Preview, preview_tests::Headless};
    use slint::platform::{Key, WindowEvent};

    fn catalog(port: u16) -> Catalog {
        let yaml = format!(
            "proxies: [{{name: Example, type: http, server: node.invalid, port: {port}, tls: true}}, {{name: Other, type: socks5, server: another.invalid, port: 80}}]"
        );
        History::default().preview(
            parse(yaml.as_bytes()).unwrap(),
            Some(Link("https://feed.invalid/never-send".into())),
        )
    }

    #[test]
    fn remember_only_a_confirmed_listener_and_never_its_temporary_port() {
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let window = AppWindow::new().unwrap();
        let relay = window.global::<Relay>();
        let writes = Rc::new(RefCell::new(Vec::new()));
        let sink = writes.clone();
        relay.on_remember_port(move |port| sink.borrow_mut().push(port));
        let node = catalog(443).nodes.remove(0);
        let mut binding = Binding {
            approved: Some((Selection { entry: 1, node }, 7890)),
            ..Default::default()
        };
        relay.set_state(RelayState::Stopping);
        binding.listening(&relay, 7890);
        assert!(writes.borrow().is_empty());
        assert_eq!(relay.get_port(), 0);
        relay.set_state(RelayState::Starting);
        binding.listening(&relay, 7890);
        assert_eq!(relay.get_port(), 7890);
        assert_eq!(relay.get_state(), RelayState::Listening);
        relay.set_preferred_port(7890);
        binding.approved.as_mut().unwrap().1 = 0;
        relay.set_state(RelayState::Starting);
        binding.listening(&relay, 55555);
        assert_eq!(relay.get_port(), 55555);
        assert_eq!(*writes.borrow(), [7890, 0]);
    }

    #[test]
    fn restore_before_stopping_the_proxy_core_or_app_and_on_node_changes() {
        use crate::{Desktop, UpdateState, Updater, bind_shutdown, system_proxy};
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        for action in ["proxy", "core", "exit", "node", "parameters"] {
            let window = AppWindow::new().unwrap();
            let core = window.global::<Core>();
            core.set_state(CoreState::Running);
            let relay = window.global::<Relay>();
            relay.set_enabled(true);
            let state = Rc::new(RefCell::new(Session::default()));
            bind(&window, &state);
            let profiles = window.global::<Profiles>();
            profiles.set_available(true);
            state.borrow_mut().book.entries.push(collection::Entry {
                id: 1,
                history: History {
                    current: Some(catalog(443)),
                    previous: None,
                },
                ..Default::default()
            });
            state.borrow().show(&profiles);
            relay.invoke_review();
            assert!(relay.get_reviewing());
            relay.set_port(23456);
            relay.set_state(RelayState::Listening);
            relay.set_check_state(CheckState::Checking);
            let events = Rc::new(RefCell::new(Vec::new()));
            let restored = events.clone();
            let weak = window.as_weak();
            state.borrow().relay.borrow_mut().simulated_override =
                Some(system_proxy::simulated_override(move || {
                    let window = weak.unwrap();
                    let ui = window.global::<Relay>();
                    assert_eq!(ui.get_state(), RelayState::Listening);
                    assert_eq!(ui.get_check_state(), CheckState::Idle);
                    restored.borrow_mut().push("restore");
                }));
            let stop = events.clone();
            let quit = events.clone();
            bind_shutdown(
                &window,
                move || stop.borrow_mut().push("stop"),
                move || quit.borrow_mut().push("quit"),
            );
            let updater = window.global::<Updater>();
            updater.set_state(UpdateState::Ready);
            assert!(updater.get_install_blocked());
            state.borrow_mut().book.entries[0].name = "New title".into();
            state.borrow().show(&profiles);
            assert!(events.borrow().is_empty());
            match action {
                "proxy" => relay.invoke_cancel(),
                "core" => core.invoke_stop(),
                "exit" => window.global::<Desktop>().invoke_exit(),
                _ => {
                    let mut session = state.borrow_mut();
                    let entry = &mut session.book.entries[0];
                    if action == "node" {
                        entry.history.current.as_mut().unwrap().selected = 1;
                    } else {
                        entry.history.current = Some(catalog(8443));
                    }
                    session.show(&profiles);
                    assert_eq!(relay.get_state(), RelayState::Changed);
                }
            }
            assert!(!updater.get_install_blocked());
            relay.invoke_cancel(); // A late core notification cannot restore twice.
            let expected: &[&str] = match action {
                "core" => &["restore", "stop"],
                "exit" => &["restore", "stop", "quit"],
                _ => &["restore"],
            };
            assert_eq!(&**events.borrow(), expected);
        }
    }

    #[test]
    fn late_checks_cannot_replace_cancellation_or_certify_a_new_selection() {
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let window = AppWindow::new().unwrap();
        window.global::<Core>().set_state(CoreState::Running);
        let ui = window.global::<Relay>();
        ui.set_enabled(true);
        ui.set_port(7890);
        ui.set_state(RelayState::Listening);
        ui.set_check_state(CheckState::Checking);
        let mut book = Book::default();
        book.entries.push(collection::Entry {
            id: 1,
            history: History {
                current: Some(catalog(443)),
                previous: None,
            },
            ..Default::default()
        });
        let mut binding = Binding {
            window: window.as_weak(),
            approved: Some((Selection::current(&book).unwrap(), 7890)),
            check_serial: 2,
            ..Default::default()
        };
        let passed = CheckState::from(CheckResult::Passed);
        assert_eq!(binding.check_outcome(&window, &book, 1, passed), None);
        assert_eq!(
            binding.check_outcome(&window, &book, 2, passed),
            Some(CheckState::Passed)
        );
        binding.check_cancelled = true;
        assert_eq!(
            binding.check_outcome(&window, &book, 2, passed),
            Some(CheckState::Cancelled)
        );
        binding.check_cancelled = false;
        window.global::<Core>().set_state(CoreState::Stopping);
        assert_eq!(binding.check_outcome(&window, &book, 2, passed), None);
        window.global::<Core>().set_state(CoreState::Running);
        book.entries[0].history.current = Some(catalog(444));
        assert_eq!(binding.check_outcome(&window, &book, 2, passed), None);
        binding.reconcile(&book);
        assert_eq!(ui.get_check_state(), CheckState::Idle);
        assert_eq!(ui.get_state(), RelayState::Changed);
    }

    #[test]
    fn windows_preview_uses_only_the_bound_address_and_keeps_stop_accessible() {
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let window = AppWindow::new().unwrap();
        let relay = window.global::<Relay>();
        relay.set_preferred_port(7890);
        relay.set_port_text("7891".into());
        relay.set_port(65535);
        relay.set_state(RelayState::Listening);
        assert!(relay.get_address().is_empty());
        relay.set_enabled(true);
        relay.set_state(RelayState::Starting);
        assert!(relay.get_address().is_empty());
        relay.set_state(RelayState::Listening);
        assert_eq!(relay.get_address(), "127.0.0.1:65535");
        let weak = window.as_weak();
        relay.on_cancel(move || {
            weak.unwrap()
                .global::<Relay>()
                .set_state(RelayState::Stopping);
        });
        window.global::<Core>().set_state(CoreState::Running);
        window.global::<Preview>().set_page(5);
        window.window().set_size(slint::PhysicalSize::new(852, 560));
        window.show().unwrap();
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
        slint::select_bundled_translation("en").unwrap();
        window.set_appearance(1);
        let _ = capture();
        for _ in 0..9 {
            press(Key::Tab);
        }
        press(Key::Return); // Windows
        let _ = capture();
        press(Key::Tab); // Exit (no tray in this fixture)
        press(Key::Tab); // Check Google
        press(Key::Tab); // Proxy preview
        let closed = capture();
        press(Key::Return);
        let english = capture();
        assert!(closed.as_bytes() != english.as_bytes());
        assert_eq!(relay.get_state(), RelayState::Listening);
        press(Key::Return); // Back
        assert!(closed.as_bytes() == capture().as_bytes());
        press(Key::Return);
        assert!(english.as_bytes() == capture().as_bytes());
        // An endpoint change must discard the preview even if the old port returns.
        relay.set_port(54321);
        let _ = capture();
        relay.set_port(65535);
        assert!(closed.as_bytes() == capture().as_bytes());
        press(Key::Return);
        slint::select_bundled_translation("zh-CN").unwrap();
        window.set_appearance(2);
        let chinese = capture();
        assert!(english.as_bytes() != chinese.as_bytes());
        press(Key::Return);
        assert!(chinese.as_bytes() != capture().as_bytes());
        press(Key::Return);
        assert!(chinese.as_bytes() == capture().as_bytes());
        press(Key::Tab);
        press(Key::Return); // Stop remains available without leaving the preview.
        assert_eq!(relay.get_state(), RelayState::Stopping);
        assert!(relay.get_address().is_empty());
        assert!(chinese.as_bytes() != capture().as_bytes());
        assert_eq!(relay.get_preferred_port(), 7890);
        assert_eq!(relay.get_port_text(), "7891");
        window.hide().unwrap();
    }

    #[test]
    fn consent_is_bound_to_one_saved_node_and_never_applies_from_a_review() {
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let window = AppWindow::new().unwrap();
        let ui = window.global::<Profiles>();
        let relay = window.global::<Relay>();
        ui.set_available(true);
        relay.set_enabled(true);
        let state = Rc::new(RefCell::new(Session::default()));
        bind(&window, &state);
        window.global::<Core>().set_state(CoreState::Stopped);
        state.borrow_mut().book.entries.push(collection::Entry {
            id: 1,
            history: History {
                current: Some(catalog(443)),
                previous: None,
            },
            ..Default::default()
        });
        state.borrow().show(&ui);
        relay.invoke_review();
        assert_eq!(relay.get_state(), RelayState::Idle);
        window.global::<Core>().set_state(CoreState::Running);
        relay.invoke_start();
        assert_eq!(relay.get_state(), RelayState::Idle);
        window.global::<Preview>().set_page(5);
        window.window().set_size(slint::PhysicalSize::new(852, 560));
        window.show().unwrap();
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
        slint::select_bundled_translation("en").unwrap();
        window.set_appearance(1);
        let _ = capture();
        for _ in 0..9 {
            press(Key::Tab);
        }
        press(Key::Return);
        let idle = capture();
        press(Key::Tab); // Exit
        press(Key::Tab); // Port (the fixture has no tray)
        for digit in ["7", "8", "9", "0"] {
            window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text: digit.into() });
            window
                .window()
                .dispatch_event(WindowEvent::KeyReleased { text: digit.into() });
        }
        assert_eq!(relay.get_port_text(), "7890");
        press(Key::Tab); // Review
        press(Key::Return);
        assert!(relay.get_reviewing());
        assert_eq!(relay.get_port_label(), "Local port · 7890");
        let review = capture();
        assert!(idle.as_bytes() != review.as_bytes());
        slint::select_bundled_translation("zh-CN").unwrap();
        window.set_appearance(2);
        assert!(review.as_bytes() != capture().as_bytes());
        assert_eq!(relay.get_port_label(), "本地端口 · 7890");
        let input = Selection::current(&state.borrow().book)
            .unwrap()
            .encode()
            .unwrap();
        let text = std::str::from_utf8(input.as_ref()).unwrap();
        assert!(
            text.contains("node.invalid")
                && !text.contains("Example")
                && !text.contains("feed.invalid")
                && !text.contains("another.invalid")
        );
        relay.invoke_cancel();
        relay.invoke_start();
        assert_eq!(relay.get_state(), RelayState::Idle);
        assert_eq!(relay.get_preferred_port(), 0);
        relay.set_port_text("65536".into());
        relay.invoke_review();
        assert_eq!(relay.get_state(), RelayState::InvalidPort);
        assert!(relay.get_port_error());
        let invalid = capture();
        relay.set_port_text("7890".into());
        relay.set_state(RelayState::PortUnavailable);
        assert!(relay.get_port_error());
        assert!(capture().as_bytes() != invalid.as_bytes());
        relay.invoke_review();
        relay.set_port_text("7891".into());
        relay.invoke_start();
        assert_eq!(relay.get_state(), RelayState::Changed);
        relay.set_port_text("".into());
        relay.invoke_review();
        assert!(relay.get_reviewing());
        assert_eq!(relay.get_port_label(), "本地端口 · 自动分配");
        state.borrow_mut().book.entries[0].history.current = Some(catalog(444));
        state.borrow().show(&ui);
        assert_eq!(relay.get_state(), RelayState::Changed);
        relay.invoke_review();
        state.borrow_mut().book.entries[0].id = 2;
        relay.invoke_start();
        assert_eq!(relay.get_state(), RelayState::Changed);
        assert!(state.borrow().relay.borrow().worker.is_none());
        assert_eq!(relay.get_port(), 0);
        window.hide().unwrap();
    }
}

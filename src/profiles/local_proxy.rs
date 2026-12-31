//! Explicit, memory-only consent for one exact saved selection. The worker
//! reports only the loopback port or a typed status, never private fields.
use super::*;
use crate::{Core, CoreState, Relay, RelayState};
use velora::mihomo::forwarding::{Event, LocalProxy};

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
    approved: Option<Selection>,
    worker: Option<LocalProxy>,
    changed: bool,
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
        if self.approved.is_some()
            && self.approved != Selection::current(book)
            && let Some(window) = self.window.upgrade()
        {
            self.cancel(&window.global::<Relay>(), true);
        }
    }

    fn cancel(&mut self, ui: &Relay<'_>, changed: bool) {
        self.approved = None;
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

    fn start(&mut self, window: &AppWindow, book: &Book) {
        let ui = window.global::<Relay>();
        if self.worker.is_some() || !ui.get_reviewing() {
            return;
        }
        if !eligible(window) || self.approved.is_none() || self.approved != Selection::current(book)
        {
            self.cancel(&ui, true);
            return;
        }
        let Some(input) = self.approved.as_ref().and_then(Selection::encode) else {
            self.approved = None;
            ui.set_state(RelayState::Unsupported);
            return;
        };
        ui.set_state(RelayState::Starting);
        let weak = window.as_weak();
        self.worker = LocalProxy::start(input, move |event| {
            let code = match event {
                Event::Listening(port) => i32::from(port),
                Event::Stopped => 0,
                Event::Unsupported => -1,
                Event::ResolutionFailed => -2,
                Event::Failed => -3,
            };
            let _ = weak
                .upgrade_in_event_loop(move |window| window.global::<Relay>().invoke_event(code));
        });
        if self.worker.is_none() {
            self.approved = None;
            ui.set_state(RelayState::Failed);
        }
    }

    fn event(&mut self, ui: &Relay<'_>, code: i32) {
        if self.worker.is_none() {
            return;
        }
        // A new worker cannot be reserved until the old terminal event is consumed.
        if code > 0 {
            if ui.get_state() == RelayState::Starting && self.approved.is_some() {
                ui.set_port(code);
                ui.set_state(RelayState::Listening);
            }
            return;
        }
        self.worker = None;
        self.approved = None;
        ui.set_port(0);
        ui.set_state(match code {
            _ if self.changed => RelayState::Changed,
            _ if ui.get_state() == RelayState::Stopping => RelayState::Idle,
            0 => RelayState::Idle,
            -1 => RelayState::Unsupported,
            -2 => RelayState::Resolution,
            _ => RelayState::Failed,
        });
    }
}

pub(super) fn bind(window: &AppWindow, session: &Rc<RefCell<Session>>) {
    let ui = window.global::<Relay>();
    session.borrow().relay.borrow_mut().window = window.as_weak();
    let state = session.clone();
    let weak = window.as_weak();
    ui.on_review(move || {
        let Some(window) = weak.upgrade() else { return };
        let state = state.borrow();
        let mut binding = state.relay.borrow_mut();
        if eligible(&window)
            && binding.worker.is_none()
            && let Some(snapshot) = Selection::current(&state.book)
        {
            binding.approved = Some(snapshot);
            binding.changed = false;
            window.global::<Relay>().set_state(RelayState::Review);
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
        press(Key::Tab); // Review (the fixture has no tray)
        press(Key::Return);
        assert!(relay.get_reviewing());
        let review = capture();
        assert!(idle.as_bytes() != review.as_bytes());
        slint::select_bundled_translation("zh-CN").unwrap();
        window.set_appearance(2);
        assert!(review.as_bytes() != capture().as_bytes());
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
        relay.invoke_review();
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

use super::*;
use std::fs;

const INPUT: &[u8] = b"proxies:
  - {name: North, type: http, server: example.invalid, port: 80}
  - {name: South, type: socks5, server: example.invalid, port: 42, password: synthetic-marker}
rules: [ignored-section]
";

fn fixture() -> Vec<Node> {
    parse(INPUT).unwrap()
}

#[test]
fn validate_links_before_fetch_and_keep_errors_generic() {
    for raw in [
        "http://example.invalid",
        "https://",
        "https://u@example.invalid/",
        "https://example.invalid/#frag",
        "https://example.invalid/\n",
        "https://bad\\host",
        "https://a b",
        &"a".repeat(8193),
    ] {
        assert!(!Link(raw.into()).plausible());
    }
    assert!(Link("HTTPS://example.invalid:8443/path?arg=a@b".into()).plausible());
    // Exercise the linked reader without opening a socket.
    assert!(matches!(
        download(&Link("https://127.0.0.1/".into())),
        Err(ProfileStatus::InvalidLink)
    ));
    for (code, expected) in [
        (-4, ProfileStatus::InvalidLink),
        (-5, ProfileStatus::Network),
        (-6, ProfileStatus::Refused),
        (-7, ProfileStatus::Redirect),
    ] {
        assert!(matches!(project(|_| code), Err(actual) if actual == expected));
    }
}

// Run on the existing headless Slint test thread. Fixture requests never use DNS.
pub(crate) fn check_subscription_flow() {
    use slint::Model;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    check_private_preview();
    const FIRST: &str = "https://example.invalid/feed?sample=first";
    const SECOND: &str = "https://example.invalid/feed?sample=second";
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn fake(link: &Link) -> Result<Vec<Node>, ProfileStatus> {
        let call = CALLS.fetch_add(1, Ordering::SeqCst);
        let mut items = if call == 7 {
            let edited = String::from_utf8(INPUT.to_vec())
                .unwrap()
                .replace("synthetic-marker", "replacement-marker");
            parse(edited.as_bytes())?
        } else {
            fixture()
        };
        if call >= 4 {
            items.reverse();
        }
        match (call, link.0.as_str()) {
            (0 | 1 | 3 | 4 | 5 | 7, FIRST) | (6, SECOND) => Ok(items),
            (2, FIRST) => Err(ProfileStatus::Network),
            _ => Err(ProfileStatus::InvalidLink),
        }
    }
    fn finish(ui: &Profiles<'_>) {
        let start = Instant::now();
        while ui.get_busy() {
            assert!(start.elapsed() < Duration::from_secs(10));
            ui.invoke_finish();
            std::thread::yield_now();
        }
    }
    let dir = std::env::temp_dir().join(format!("velora-subscription-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("catalog");
    let launch = || {
        let window = AppWindow::new().unwrap();
        bind(&window, path.clone(), History::load(&path).unwrap(), fake);
        window
    };
    {
        let window = launch();
        let ui = window.global::<Profiles>();
        ui.invoke_refresh();
        ui.invoke_subscribe("invalid".into());
        assert_eq!(ui.get_status(), ProfileStatus::InvalidLink);
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
        ui.set_entering(true);
        ui.invoke_subscribe(FIRST.into());
        assert!(ui.get_busy() && !ui.get_entering());
        ui.invoke_subscribe(SECOND.into());
        finish(&ui);
        assert!(ui.get_reviewing() && ui.get_candidate_linked() && !ui.get_linked());
        assert!(!path.exists());
        ui.invoke_cancel();
        assert!(!ui.get_reviewing() && !path.exists());
        ui.invoke_subscribe(FIRST.into());
        finish(&ui);
        ui.invoke_apply();
        ui.invoke_choose(1);
        assert!(ui.get_linked() && ui.get_has_parameters());
        assert_eq!(ui.get_current_name(), "South");
        let protected = fs::read(&path).unwrap();
        for text in ["example.invalid", "synthetic-marker", "South"] {
            assert!(!protected.windows(text.len()).any(|w| w == text.as_bytes()));
        }
        assert!(
            !protected
                .windows(FIRST.len())
                .any(|s| s == FIRST.as_bytes())
        );
        ui.invoke_refresh();
        finish(&ui);
        assert_eq!(ui.get_status(), ProfileStatus::Network);
        assert_eq!(fs::read(&path).unwrap(), protected);
        ui.invoke_refresh();
        finish(&ui);
        assert_eq!(ui.get_status(), ProfileStatus::Current);
        assert!(!ui.get_reviewing() && !ui.get_restorable());
    }
    let window = launch();
    let ui = window.global::<Profiles>();
    assert!(ui.get_linked());
    assert_eq!(CALLS.load(Ordering::SeqCst), 4);
    assert_eq!(ui.get_selected(), 1);
    ui.invoke_refresh();
    finish(&ui);
    assert!(ui.get_reviewing());
    ui.invoke_cancel();
    assert_eq!(ui.get_selected(), 1);
    ui.invoke_refresh();
    finish(&ui);
    ui.invoke_apply();
    assert_eq!(ui.get_selected(), 0);
    assert_eq!(ui.get_current_name(), "South");
    assert!(ui.get_restorable());
    ui.invoke_subscribe(SECOND.into());
    finish(&ui);
    // Identical nodes with a new URL still require confirmation.
    assert!(ui.get_reviewing());
    let saved_link = || {
        History::load(&path)
            .unwrap()
            .current
            .unwrap()
            .link
            .unwrap()
            .0
    };
    assert!(saved_link() == FIRST);
    ui.invoke_apply();
    assert!(saved_link() == SECOND);
    ui.invoke_restore();
    assert!(saved_link() == FIRST);
    let prior = fs::read(&path).unwrap();
    ui.invoke_refresh();
    finish(&ui);
    assert!(ui.get_reviewing());
    assert_eq!(ui.get_parameter_count(), 1);
    assert_eq!(ui.get_changed_count(), 0);
    let entry = ui.get_review().row_data(0).unwrap();
    assert_eq!(
        (entry.name.as_str(), entry.kind.as_str(), entry.change),
        ("South", "socks5", 3)
    );
    assert_eq!(fs::read(&path).unwrap(), prior);
    ui.invoke_apply();
    let changed = History::load(&path).unwrap();
    assert!(changed.nodes()[0] != fixture()[1]);
    assert!(changed.previous.unwrap().nodes[0] == fixture()[1]);
    ui.invoke_restore();
    assert!(History::load(&path).unwrap().nodes()[0] == fixture()[1]);
    ui.invoke_forget();
    let empty = History::load(&path).unwrap();
    assert!(empty.current.is_none() && empty.previous.is_none());
    drop(window);

    // A metadata-only installation never silently imports credentials.
    let legacy = br#"{"current":{"nodes":[{"name":"North","kind":"http"},{"name":"South","kind":"socks5"}],"selected":1,"link":"https://example.invalid/feed?sample=first"},"previous":null}"#;
    platform::save(&path, legacy).unwrap();
    let saved = fs::read(&path).unwrap();
    let window = AppWindow::new().unwrap();
    bind(&window, path.clone(), History::load(&path).unwrap(), |_| {
        Ok(fixture())
    });
    let ui = window.global::<Profiles>();
    assert!(ui.get_linked() && !ui.get_has_parameters());
    assert_eq!(ui.get_selected(), 1);
    ui.invoke_refresh();
    finish(&ui);
    assert_eq!(ui.get_parameter_count(), 2);
    assert!(ui.get_review().iter().all(|r| r.change == 4));
    ui.invoke_cancel();
    assert_eq!(fs::read(&path).unwrap(), saved);
    ui.invoke_refresh();
    finish(&ui);
    ui.invoke_apply();
    assert!(ui.get_has_parameters() && ui.get_restorable());
    assert!(History::load(&path).unwrap().nodes() == fixture());
    ui.invoke_refresh();
    finish(&ui);
    assert_eq!(ui.get_status(), ProfileStatus::Current);
    assert!(ui.get_restorable());
    ui.invoke_restore();
    assert!(!ui.get_has_parameters() && ui.get_linked());
    assert_eq!(ui.get_selected(), 1);
    assert_eq!(platform::load(&path).unwrap().unwrap(), legacy);
    fs::remove_file(&path).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn check_private_preview() {
    let window = AppWindow::new().unwrap();
    window.global::<crate::Preview>().set_page(2);
    window.window().set_size(slint::PhysicalSize::new(852, 560));
    window.show().unwrap();
    let ui = window.global::<Profiles>();
    let mut state = Session::default();
    let link = Some(Link("https://example.invalid/synthetic".into()));
    let mut nodes = fixture();
    nodes[0].name = "Long example ".repeat(9).trim().into();
    let mut current = nodes.clone();
    for n in &mut current {
        n.params = None;
    }
    state.history.current = Some(state.history.preview(current, link.clone()));
    state.show(&ui);
    let capture = || {
        slint::platform::update_timers_and_animations();
        window.window().take_snapshot().unwrap()
    };
    for (locale, appearance) in [("en", 1), ("zh-CN", 2)] {
        slint::select_bundled_translation(locale).unwrap();
        window.set_appearance(appearance);
        state.show(&ui);
        let legacy = capture();
        state.stage(&ui, nodes.clone(), link.clone());
        assert!(legacy.as_bytes() != capture().as_bytes());
    }
    state.history.current = state.pending.take();
    state.show(&ui);
    let saved = capture();
    let render = |state: &mut Session, value: &str| {
        let yaml = std::str::from_utf8(INPUT)
            .unwrap()
            .replace("synthetic-marker", value);
        let mut candidate = parse(yaml.as_bytes()).unwrap();
        candidate[0].name = nodes[0].name.clone();
        state.stage(&ui, candidate, link.clone());
        assert_eq!(ui.get_parameter_count(), 1);
        capture()
    };
    let a = render(&mut state, "short");
    let b = render(&mut state, "longer-synthetic-credential");
    assert!(a.as_bytes() != saved.as_bytes());
    assert!(a.as_bytes() == b.as_bytes());

    // Tab through navigation and the two review actions in the isolated window.
    use slint::platform::{Key, WindowEvent};
    let applied = Rc::new(std::cell::Cell::new(false));
    let flag = applied.clone();
    ui.on_apply(move || flag.set(true));
    let press = |key: Key| {
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    };
    for _ in 0..8 {
        press(Key::Tab);
    }
    press(Key::Return);
    assert!(applied.get());
    window.hide().unwrap();
}

#[test]
fn private_node_fields_cross_the_abi_but_not_other_sections() {
    let nodes = fixture();
    let data = serde_json::to_string(&nodes).unwrap();
    assert!(data.contains("synthetic-marker") && data.contains("example.invalid"));
    assert!(!data.contains("ignored-section"));
    let legacy = br#"[{"name":"North","kind":"http"}]"#;
    assert!(
        project(|out| {
            out[..legacy.len()].copy_from_slice(legacy);
            legacy.len() as i32
        })
        .is_err()
    );
    for (input, expected) in [
        (&b"proxies: ["[..], ProfileStatus::Invalid),
        (b"proxies: []", ProfileStatus::Unsupported),
        (&vec![0; 1024 * 1024 + 1], ProfileStatus::Limit),
    ] {
        assert!(matches!(parse(input), Err(actual) if actual == expected));
    }
}

#[test]
fn compare_typed_nested_settings_without_exposing_values() {
    let yaml = "proxies: [{name: North, type: http, server: a.invalid, port: 80, password: '0012', opts: {headers: [a, b], tls: true}}]";
    let original = parse(yaml.as_bytes()).unwrap();
    let same = yaml.replace("headers: [a, b], tls: true", "tls: true, headers: [a, b]") + " # note";
    assert!(original == parse(same.as_bytes()).unwrap());
    for (from, to) in [
        ("a.invalid", "b.invalid"),
        ("80", "81"),
        ("'0012'", "0012"),
        ("[a, b]", "[b, a]"),
        ("true", "false"),
    ] {
        let updated = parse(yaml.replace(from, to).as_bytes()).unwrap();
        let changes = diff(&original, &updated);
        assert_eq!(
            (
                changes.added,
                changes.removed,
                changes.types,
                changes.parameters
            ),
            (0, 0, 0, 1)
        );
        let entry = &changes.rows[0];
        assert_eq!(
            (entry.name.as_str(), entry.kind.as_str(), entry.change),
            ("North", "http", 3)
        );
    }
    let mut mixed = fixture();
    mixed[0].params = None;
    assert!(!valid(&mixed));
}

#[test]
fn two_large_parameter_sets_survive_encrypted_restart() {
    let dir = std::env::temp_dir().join(format!("velora-capacity-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("catalog");
    let mut state = Session::default();
    for port in [80, 81] {
        let yaml = format!(
            "proxies: [{{name: North, type: http, server: a.invalid, port: {port}, opts: [{}]}}]",
            "abcdefghij,".repeat(60_000)
        );
        state.pending = Some(state.history.preview(parse(yaml.as_bytes()).unwrap(), None));
        state.commit(&path, Change::Apply).unwrap();
    }
    let restored = History::load(&path).unwrap();
    assert!(restored.nodes() == state.history.nodes());
    assert!(restored.previous.unwrap().nodes == state.history.previous.unwrap().nodes);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn compares_by_name_and_keeps_selection_across_reordering() {
    let current = Catalog {
        nodes: fixture(),
        selected: 1,
        link: None,
    };
    let history = History {
        current: Some(current),
        previous: None,
    };
    let mut incoming = fixture();
    incoming.reverse();
    incoming[0].kind = "http".into();
    incoming[1].name = "East".into();
    let next = history.preview(incoming, None);
    assert_eq!(next.selected, 0);
    let changes = diff(history.nodes(), &next.nodes);
    assert_eq!(
        (
            changes.added,
            changes.removed,
            changes.types,
            changes.parameters
        ),
        (1, 1, 1, 0)
    );
    let rows = changes.rows;
    assert_eq!(
        rows.iter().map(|r| r.change).collect::<Vec<_>>(),
        [2, 1, -1]
    );
    assert_eq!(rows[2].name, "North");
    assert_eq!(history.preview(vec![fixture().remove(0)], None).selected, 0);
}

#[test]
fn restart_failure_and_rollback_keep_the_matching_selection() {
    let dir = std::env::temp_dir().join(format!("velora-history-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("catalog");
    let mut state = Session::default();
    state.pending = Some(state.history.preview(fixture(), None));
    state.commit(&path, Change::Apply).unwrap();
    state.commit(&path, Change::Choose(1)).unwrap();
    let saved = fs::read(&path).unwrap();
    assert!(parse(b"invalid").is_err());
    assert!(state.commit(&path, Change::Choose(2)).is_err());
    state.pending = Some(state.history.preview(vec![fixture().remove(0)], None));
    assert!(state.commit(&path, Change::Choose(0)).is_err());
    assert!(state.commit(&dir, Change::Apply).is_err());
    assert_eq!(state.history.nodes().len(), 2);
    assert_eq!(fs::read(&path).unwrap(), saved);
    state.commit(&path, Change::Apply).unwrap();
    state.pending = Some(state.history.preview(state.history.nodes().to_vec(), None));
    state.commit(&path, Change::Apply).unwrap();
    let mut restarted = Session {
        history: History::load(&path).unwrap(),
        pending: None,
    };
    assert_eq!(restarted.history.nodes().len(), 1);
    restarted.commit(&path, Change::Restore).unwrap();
    let restored = History::load(&path).unwrap();
    assert!(restored.previous.is_none());
    let c = restored.current.unwrap();
    assert_eq!(c.nodes[c.selected].name, "South");
    restarted.commit(&path, Change::Forget).unwrap();
    assert!(History::load(&path).unwrap().current.is_none());
    for data in [
        &br#"{"current":{"nodes":[],"selected":0},"previous":null}"#[..],
        br#"{"current":{"nodes":[{"name":"X","kind":"ss"}],"selected":1},"previous":null}"#,
        br#"{"current":{"nodes":[{"name":"X","kind":"ss","params":{}}],"selected":0},"previous":null}"#,
        br#"{"current":null,"previous":null,"extra":1}"#,
    ] {
        platform::save(&path, data).unwrap();
        assert!(History::load(&path).is_err());
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

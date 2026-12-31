use super::*;
use std::fs;

const INPUT: &[u8] = b"proxies:
  - {name: North, type: http, server: example.invalid, port: 80}
  - {name: South, type: socks5, server: example.invalid, port: 42, password: synthetic-marker}
rules: [ignored-section]
";

fn fixture() -> Vec<Node> {
    parse(INPUT).unwrap().nodes
}

fn report(nodes: Vec<Node>) -> Report {
    Report {
        nodes,
        issues: 0,
        usage: None,
    }
}

fn saved_history(path: &Path) -> History {
    Book::load(path).unwrap().history().clone()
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
    fn fake(link: &Link) -> Result<Report, ProfileStatus> {
        let call = CALLS.fetch_add(1, Ordering::SeqCst);
        let mut items = if call == 7 {
            let edited = String::from_utf8(INPUT.to_vec())
                .unwrap()
                .replace("synthetic-marker", "replacement-marker");
            parse(edited.as_bytes())?.nodes
        } else {
            fixture()
        };
        if call >= 4 {
            items.reverse();
        }
        match (call, link.0.as_str()) {
            (0 | 1 | 3 | 4 | 5 | 7, FIRST) | (6, SECOND) => Ok(report(items)),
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
        bind(&window, path.clone(), fake);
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
    {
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
        let saved_link = || saved_history(&path).current.unwrap().link.unwrap().0;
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
        let changed = saved_history(&path);
        assert!(changed.nodes()[0] != fixture()[1]);
        assert!(changed.previous.unwrap().nodes[0] == fixture()[1]);
        ui.invoke_restore();
        assert!(saved_history(&path).nodes()[0] == fixture()[1]);
        ui.invoke_forget();
        let empty = saved_history(&path);
        assert!(empty.current.is_none() && empty.previous.is_none());
    }

    // A metadata-only installation never silently imports credentials.
    let legacy = br#"{"current":{"nodes":[{"name":"North","kind":"http"},{"name":"South","kind":"socks5"}],"selected":1,"link":"https://example.invalid/feed?sample=first"},"previous":null}"#;
    platform::save(&path, legacy).unwrap();
    let saved = fs::read(&path).unwrap();
    assert!(Book::load(&path).is_ok());
    assert!(platform::lease(&path).is_ok());
    {
        let window = AppWindow::new().unwrap();
        bind(&window, path.clone(), |_| Ok(report(fixture())));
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
        assert!(saved_history(&path).nodes() == fixture());
        ui.invoke_refresh();
        finish(&ui);
        assert_eq!(ui.get_status(), ProfileStatus::Current);
        assert!(ui.get_restorable());
        ui.invoke_restore();
        assert!(!ui.get_has_parameters() && ui.get_linked());
        assert_eq!(ui.get_selected(), 1);
        assert_eq!(serde_json::to_vec(&saved_history(&path)).unwrap(), legacy);
    }
    check_collection(&path, finish);
    fs::remove_file(&path).unwrap();
    fs::remove_file(path.with_extension("lock")).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn check_collection(path: &Path, finish: fn(&Profiles<'_>)) {
    use slint::Model;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    const OTHER: &str = "https://other.invalid/synthetic";
    fn provider(link: &Link) -> Result<Report, ProfileStatus> {
        if link.0 != OTHER {
            return Err(ProfileStatus::InvalidLink);
        }
        let call = REQUESTS.fetch_add(1, Ordering::SeqCst);
        let mut r = report(fixture());
        if call >= 1 {
            r.nodes.reverse();
        }
        r.usage = Some(Usage {
            upload: Some(4_000),
            download: Some(1_000 * call as u64),
            total: Some(10_000_000_000),
            expire: Some(951_782_400),
        });
        Ok(r)
    }
    let launch = || {
        let window = AppWindow::new().unwrap();
        bind(&window, path.to_owned(), provider);
        window
    };
    {
        let window = launch();
        let ui = window.global::<Profiles>();
        let locked = launch();
        assert_eq!(
            locked.global::<Profiles>().get_status(),
            ProfileStatus::Locked
        );
        assert!(!locked.global::<Profiles>().get_available());
        ui.invoke_rename("Primary".into());
        ui.invoke_add_link();
        ui.invoke_subscribe(OTHER.into());
        finish(&ui);
        assert!(ui.get_adding() && ui.get_reviewing());
        assert_eq!(ui.get_added(), 2);
        assert_eq!(ui.get_removed(), 0);
        assert_eq!(ui.get_used(), "4 kB");
        assert_eq!(ui.get_total(), "10 GB");
        assert_eq!(ui.get_expires(), "2000-02-29 00:00 UTC");
        assert_eq!(ui.get_issues(), 0);
        ui.invoke_apply();
        assert_eq!(ui.get_active_index(), 1);
        assert_eq!(ui.get_selected(), 0);
        assert_eq!(ui.get_names().row_count(), 2);
        assert!(!ui.get_restorable());
        for bad in [
            "PRIMARY",
            " ",
            "https://example.invalid",
            "hidden\u{202e}",
            &"X".repeat(49),
        ] {
            ui.invoke_rename(bad.into());
            assert_eq!(ui.get_status(), ProfileStatus::InvalidName);
        }
        ui.invoke_rename("Secondary".into());
        ui.invoke_add_link();
        ui.invoke_subscribe(OTHER.into());
        assert_eq!(ui.get_status(), ProfileStatus::DuplicateLink);
        assert_eq!(REQUESTS.load(Ordering::SeqCst), 1);
        ui.invoke_refresh();
        finish(&ui);
        ui.invoke_apply();
        assert!(ui.get_restorable());
        assert_eq!(ui.get_selected(), 1);
        ui.invoke_refresh();
        finish(&ui);
        assert_eq!(ui.get_status(), ProfileStatus::Current);
        assert_eq!(ui.get_used(), "6 kB");
        assert!(ui.get_restorable());
        ui.invoke_schedule(6, true);
        ui.invoke_switch_to(0);
        assert_eq!(ui.get_title(), "Primary");
        assert_eq!(ui.get_current_name(), "South");
        assert_eq!(ui.get_used(), "");
        assert!(!ui.get_startup() && !ui.get_restorable());
        assert_eq!(ui.get_interval(), 0);
        assert!(!ui.get_has_parameters());
        let raw = fs::read(path).unwrap();
        for value in [OTHER, "Primary", "Secondary", "synthetic-marker"] {
            assert!(!raw.windows(value.len()).any(|w| w == value.as_bytes()));
        }
    }
    let window = launch();
    let ui = window.global::<Profiles>();
    assert_eq!(ui.get_title(), "Primary");
    // Only the opted-in, inactive catalog may refresh on launch.
    let start = Instant::now();
    while REQUESTS.load(Ordering::SeqCst) < 4 {
        assert!(start.elapsed() < Duration::from_secs(10));
        slint::platform::update_timers_and_animations();
        std::thread::yield_now();
    }
    ui.invoke_switch_to(1);
    while ui.get_auto_result() == 5 {
        assert!(start.elapsed() < Duration::from_secs(10));
        ui.invoke_finish();
        std::thread::yield_now();
    }
    assert_eq!(ui.get_auto_result(), 2);
    assert_eq!(ui.get_used(), "7 kB");
    assert_eq!(ui.get_title(), "Secondary");
    assert!(ui.get_startup() && ui.get_restorable());
    assert_eq!(ui.get_interval(), 6);
    check_panels(&window);
    ui.invoke_restore();
    assert_eq!(ui.get_used(), "4 kB");
    assert_eq!(ui.get_current_name(), "North");
    assert_eq!(ui.get_interval(), 0);
    assert!(!ui.get_startup());
    ui.invoke_forget();
    assert_eq!(ui.get_title(), "Primary");
    assert_eq!(ui.get_current_name(), "South");
    assert_eq!(Book::load(path).unwrap().entries.len(), 1);
}

fn check_panels(window: &AppWindow) {
    use slint::platform::{Key, WindowEvent};
    window.global::<crate::Preview>().set_page(2);
    window.window().set_size(slint::PhysicalSize::new(852, 560));
    window.show().unwrap();
    let ui = window.global::<Profiles>();
    let capture = || {
        slint::platform::update_timers_and_animations();
        window.window().take_snapshot().unwrap()
    };
    let press = |key: Key| {
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    };
    slint::select_bundled_translation("en").unwrap();
    window.set_appearance(1);
    let active = capture();
    for _ in 0..12 {
        press(Key::Tab);
    }
    press(Key::Return);
    assert!(ui.get_editing());
    let schedule = capture();
    assert!(schedule.as_bytes() != active.as_bytes());
    slint::select_bundled_translation("zh-CN").unwrap();
    window.set_appearance(2);
    assert!(capture().as_bytes() != schedule.as_bytes());
    ui.invoke_cancel();
    assert!(!ui.get_editing());
    assert!(capture().as_bytes() != active.as_bytes());
    // Activate Delete at the minimum size: the first click must only ask.
    let position = slint::LogicalPosition::new(748., 448.);
    let button = slint::platform::PointerEventButton::Left;
    window
        .window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    window
        .window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(ui.get_editing());
    assert_eq!(ui.get_title(), "Secondary");
    ui.invoke_cancel();
    assert_eq!(ui.get_title(), "Secondary");
    window.hide().unwrap();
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
    let mut legacy = History::default().preview(report(current), link.clone());
    legacy.issues = None;
    state.book.entries.push(collection::Entry {
        history: History {
            current: Some(legacy),
            previous: None,
        },
        ..Default::default()
    });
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
        state.stage(&ui, report(nodes.clone()), link.clone(), false);
        assert!(legacy.as_bytes() != capture().as_bytes());
    }
    state.book.entries[0].history.current = state.pending.take();
    state.show(&ui);
    let saved = capture();
    let render = |state: &mut Session, value: &str| {
        let yaml = std::str::from_utf8(INPUT)
            .unwrap()
            .replace("synthetic-marker", value);
        let mut candidate = parse(yaml.as_bytes()).unwrap();
        candidate.nodes[0].name = nodes[0].name.clone();
        state.stage(&ui, candidate, link.clone(), false);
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
    assert_eq!(parse(INPUT).unwrap().issues, 4);
    assert_eq!(
        parse(b"proxies: [{name: North, type: http, server: a.invalid, port: 80}]")
            .unwrap()
            .issues,
        0
    );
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
    let original = parse(yaml.as_bytes()).unwrap().nodes;
    let same = yaml.replace("headers: [a, b], tls: true", "tls: true, headers: [a, b]") + " # note";
    assert!(original == parse(same.as_bytes()).unwrap().nodes);
    for (from, to) in [
        ("a.invalid", "b.invalid"),
        ("80", "81"),
        ("'0012'", "0012"),
        ("[a, b]", "[b, a]"),
        ("true", "false"),
    ] {
        let updated = parse(yaml.replace(from, to).as_bytes()).unwrap();
        let changes = diff(&original, &updated.nodes);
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
        state.pending = Some(
            state
                .book
                .history()
                .preview(parse(yaml.as_bytes()).unwrap(), None),
        );
        state.commit(&path, Change::Apply).unwrap();
    }
    let restored = saved_history(&path);
    assert!(restored.nodes() == state.book.history().nodes());
    assert!(
        restored.previous.unwrap().nodes == state.book.history().previous.as_ref().unwrap().nodes
    );
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn compares_by_name_and_keeps_selection_across_reordering() {
    let current = Catalog {
        nodes: fixture(),
        selected: 1,
        link: None,
        usage: None,
        issues: None,
    };
    let history = History {
        current: Some(current),
        previous: None,
    };
    let mut incoming = fixture();
    incoming.reverse();
    incoming[0].kind = "http".into();
    incoming[1].name = "East".into();
    let next = history.preview(report(incoming), None);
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
    assert_eq!(
        history
            .preview(report(vec![fixture().remove(0)]), None)
            .selected,
        0
    );
}

#[test]
fn restart_failure_and_rollback_keep_the_matching_selection() {
    let dir = std::env::temp_dir().join(format!("velora-history-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("catalog");
    let mut state = Session::default();
    state.pending = Some(state.book.history().preview(report(fixture()), None));
    state.commit(&path, Change::Apply).unwrap();
    state.commit(&path, Change::Choose(1)).unwrap();
    let saved = fs::read(&path).unwrap();
    assert!(parse(b"invalid").is_err());
    assert!(state.commit(&path, Change::Choose(2)).is_err());
    state.pending = Some(
        state
            .book
            .history()
            .preview(report(vec![fixture().remove(0)]), None),
    );
    assert!(state.commit(&path, Change::Choose(0)).is_err());
    assert!(state.commit(&dir, Change::Apply).is_err());
    assert_eq!(state.book.history().nodes().len(), 2);
    assert_eq!(fs::read(&path).unwrap(), saved);
    state.commit(&path, Change::Apply).unwrap();
    state.pending = Some(
        state
            .book
            .history()
            .preview(report(state.book.history().nodes().to_vec()), None),
    );
    state.commit(&path, Change::Apply).unwrap();
    let mut restarted = Session {
        book: Book::load(&path).unwrap(),
        ..Default::default()
    };
    assert_eq!(restarted.book.history().nodes().len(), 1);
    restarted.commit(&path, Change::Restore).unwrap();
    let restored = saved_history(&path);
    assert!(restored.previous.is_none());
    let c = restored.current.unwrap();
    assert_eq!(c.nodes[c.selected].name, "South");
    restarted.commit(&path, Change::Forget).unwrap();
    assert!(saved_history(&path).current.is_none());
    let legacy = History {
        current: Some(History::default().preview(report(fixture()), None)),
        previous: Some(History::default().preview(
            report(fixture()),
            Some(Link("https://example.invalid/old".into())),
        )),
    };
    platform::save(&path, &serde_json::to_vec(&legacy).unwrap()).unwrap();
    let before = fs::read(&path).unwrap();
    let mut migrated = Book::load(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(migrated.history().nodes() == fixture());
    assert!(migrated.history().previous.as_ref().unwrap().link.is_some());
    migrated.entries[0].startup = true;
    platform::save(&path, &serde_json::to_vec(&migrated).unwrap()).unwrap();
    assert!(Book::load(&path).is_err());
    migrated.entries[0].startup = false;
    migrated.entries.push(migrated.entries[0].clone());
    platform::save(&path, &serde_json::to_vec(&migrated).unwrap()).unwrap();
    assert!(Book::load(&path).is_err());
    for data in [
        &br#"{"current":{"nodes":[],"selected":0},"previous":null}"#[..],
        br#"{}"#,
        br#"{"entries":[],"active":1,"last_id":0}"#,
        br#"{"current":{"nodes":[{"name":"X","kind":"ss"}],"selected":1},"previous":null}"#,
        br#"{"current":{"nodes":[{"name":"X","kind":"ss","params":{}}],"selected":0},"previous":null}"#,
        br#"{"current":null,"previous":null,"extra":1}"#,
    ] {
        platform::save(&path, data).unwrap();
        assert!(Book::load(&path).is_err());
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

use super::*;
use std::fs;

const INPUT: &[u8] = b"proxies:
  - {name: North, type: http, server: example.invalid, port: 80}
  - {name: South, type: socks5, server: example.invalid, port: 42, password: discarded}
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    const FIRST: &str = "https://example.invalid/feed?sample=first";
    const SECOND: &str = "https://example.invalid/feed?sample=second";
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn fake(link: &Link) -> Result<Vec<Node>, ProfileStatus> {
        let call = CALLS.fetch_add(1, Ordering::SeqCst);
        let mut items = fixture();
        if call >= 4 {
            items.reverse();
        }
        match (call, link.0.as_str()) {
            (0 | 1 | 3 | 4 | 5, FIRST) | (6, SECOND) => Ok(items),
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
        assert!(ui.get_linked());
        assert_eq!(ui.get_current_name(), "South");
        let protected = fs::read(&path).unwrap();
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
    ui.invoke_forget();
    let empty = History::load(&path).unwrap();
    assert!(empty.current.is_none() && empty.previous.is_none());
    fs::remove_file(&path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn only_display_fields_cross_the_abi() {
    assert_eq!(
        serde_json::to_string(&fixture()).unwrap(),
        r#"[{"name":"North","kind":"http"},{"name":"South","kind":"socks5"}]"#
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
    let (rows, added, removed, changed) = diff(history.nodes(), &next.nodes);
    assert_eq!((added, removed, changed), (1, 1, 1));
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
        br#"{"current":null,"previous":null,"extra":1}"#,
    ] {
        platform::save(&path, data).unwrap();
        assert!(History::load(&path).is_err());
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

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
    };
    let history = History {
        current: Some(current),
        previous: None,
    };
    let mut incoming = fixture();
    incoming.reverse();
    incoming[0].kind = "http".into();
    incoming[1].name = "East".into();
    let next = history.preview(incoming);
    assert_eq!(next.selected, 0);
    let (rows, added, removed, changed) = diff(history.nodes(), &next.nodes);
    assert_eq!((added, removed, changed), (1, 1, 1));
    assert_eq!(
        rows.iter().map(|r| r.change).collect::<Vec<_>>(),
        [2, 1, -1]
    );
    assert_eq!(rows[2].name, "North");
    assert_eq!(history.preview(vec![fixture().remove(0)]).selected, 0);
}

#[test]
fn restart_failure_and_rollback_keep_the_matching_selection() {
    let dir = std::env::temp_dir().join(format!("velora-history-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("catalog");
    let mut state = Session::default();
    state.pending = Some(state.history.preview(fixture()));
    state.commit(&path, Change::Apply).unwrap();
    state.commit(&path, Change::Choose(1)).unwrap();
    let saved = fs::read(&path).unwrap();
    assert!(parse(b"invalid").is_err());
    assert!(state.commit(&path, Change::Choose(2)).is_err());
    state.pending = Some(state.history.preview(vec![fixture().remove(0)]));
    assert!(state.commit(&path, Change::Choose(0)).is_err());
    assert!(state.commit(&dir, Change::Apply).is_err());
    assert_eq!(state.history.nodes().len(), 2);
    assert_eq!(fs::read(&path).unwrap(), saved);
    state.commit(&path, Change::Apply).unwrap();
    state.pending = Some(state.history.preview(state.history.nodes().to_vec()));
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

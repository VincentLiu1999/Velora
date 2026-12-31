//! Private inline nodes. Only display rows reach Slint; nothing goes to the executor.
use crate::{
    AppWindow, CatalogRow, ProfileStatus, Profiles, preferences, profile_windows as platform,
};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc},
};

// Keep scalar tags and text separate: e.g. a quoted numeric password is not
// an integer. Mapping order is immaterial, sequence order is significant.
// No Debug or Display for these types or their owners.
type Fields = BTreeMap<String, Parameter>;

#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Parameter {
    Scalar(String, String),
    List(Vec<Parameter>),
    Map(Fields),
}

// Share immutable fields across proposed history changes instead of copying
// all credentials (and nested lists) on every selection.
#[derive(Clone, PartialEq, Eq)]
struct Parameters(Arc<Fields>);

impl Serialize for Parameters {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Parameters {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = Fields::deserialize(deserializer)?;
        let server = matches!(fields.get("server"), Some(Parameter::Scalar(tag, text))
            if tag == "!!str" && !text.is_empty() && text.len() <= 254);
        let port = matches!(fields.get("port"), Some(Parameter::Scalar(tag, text))
            if matches!(tag.as_str(), "!!int" | "!!str") && text.bytes().all(|c| c.is_ascii_digit())
                && text.parse::<u16>().is_ok_and(|value| value != 0));
        if !server || !port || fields.contains_key("name") || fields.contains_key("type") {
            return Err(serde::de::Error::custom("invalid node parameters"));
        }
        Ok(Self(Arc::new(fields)))
    }
}

// Best effort for temporary plaintext buffers, not a guarantee about copies
// inside parsers, allocators, the OS or the Go runtime.
struct PrivateBytes(Vec<u8>);

impl Drop for PrivateBytes {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // SAFETY: the vector is exclusively borrowed until the write completes.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    name: String,
    kind: String,
    // Older snapshots have no parameters. Never infer them at startup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    params: Option<Parameters>,
}

fn valid(nodes: &[Node]) -> bool {
    let mut names = HashSet::new();
    (1..=512).contains(&nodes.len()) && nodes.iter().all(|node| {
        node.params.is_some() == nodes[0].params.is_some()
            && node.name.trim() == node.name && (1..=128).contains(&node.name.chars().count())
            && !node.name.chars().any(|c| c.is_control() || matches!(c,
                '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            && names.insert(&node.name)
            && (1..=32).contains(&node.kind.len())
            && node.kind.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

fn parse(bytes: &[u8]) -> Result<Vec<Node>, ProfileStatus> {
    if bytes.len() > 1024 * 1024 {
        return Err(ProfileStatus::Limit);
    }
    project(|output| velora::mihomo::private_catalog_json(bytes, output))
}

fn download(link: &Link) -> Result<Vec<Node>, ProfileStatus> {
    project(|output| velora::mihomo::private_subscription_json(&link.0, output))
}

fn project(reader: impl FnOnce(&mut [u8]) -> i32) -> Result<Vec<Node>, ProfileStatus> {
    let mut output = PrivateBytes(vec![0; platform::NODE_SET_LIMIT]);
    let count = reader(&mut output.0);
    match count {
        -2 => Err(ProfileStatus::Limit),
        -3 => Err(ProfileStatus::Unsupported),
        -4 => Err(ProfileStatus::InvalidLink),
        -5 => Err(ProfileStatus::Network),
        -6 => Err(ProfileStatus::Refused),
        -7 => Err(ProfileStatus::Redirect),
        n if n > 0 && n as usize <= output.0.len() => {
            output.0.truncate(n as usize);
            serde_json::from_slice::<Vec<Node>>(&output.0)
                .ok()
                .filter(|nodes| valid(nodes) && nodes[0].params.is_some())
                .ok_or(ProfileStatus::Invalid)
        }
        _ => Err(ProfileStatus::Invalid),
    }
}

// No Debug or Display. A subscription URL frequently carries a bearer token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
struct Link(String);

impl Link {
    fn plausible(&self) -> bool {
        (9..=8192).contains(&self.0.len())
            && self.0.as_bytes()[..8].eq_ignore_ascii_case(b"https://")
            && self.0.bytes().all(|b| b.is_ascii_graphic())
            && !self.0.contains(['#', '\\'])
            && self.0[8..]
                .split(['/', '?'])
                .next()
                .is_some_and(|host| !host.is_empty() && !host.contains('@'))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    nodes: Vec<Node>,
    selected: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<Link>,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    current: Option<Catalog>,
    previous: Option<Catalog>,
}

impl History {
    fn load(path: &Path) -> Result<Self, ()> {
        let Some(data) = platform::load(path)? else {
            return Ok(Self::default());
        };
        let history: Self = serde_json::from_slice(&PrivateBytes(data).0).map_err(|_| ())?;
        if history.current.is_none() && history.previous.is_some()
            || history.current.iter().chain(&history.previous).any(|c| {
                !valid(&c.nodes)
                    || c.selected >= c.nodes.len()
                    || c.link.as_ref().is_some_and(|l| !l.plausible())
            })
        {
            return Err(());
        }
        Ok(history)
    }

    fn nodes(&self) -> &[Node] {
        self.current.as_ref().map_or(&[], |c| &c.nodes)
    }

    fn link(&self) -> Option<&Link> {
        self.current.as_ref()?.link.as_ref()
    }

    fn matches(&self, candidate: &Catalog) -> bool {
        self.nodes() == candidate.nodes && self.link() == candidate.link.as_ref()
    }

    fn preview(&self, nodes: Vec<Node>, link: Option<Link>) -> Catalog {
        let selected = self
            .current
            .as_ref()
            .and_then(|old| {
                nodes
                    .iter()
                    .position(|n| n.name == old.nodes[old.selected].name)
            })
            .unwrap_or(0);
        Catalog {
            nodes,
            selected,
            link,
        }
    }
}

#[derive(Default)]
struct Session {
    history: History,
    pending: Option<Catalog>,
}

enum Change {
    Apply,
    Choose(usize),
    Restore,
    Forget,
}

impl Session {
    fn commit(&mut self, path: &Path, change: Change) -> Result<(), ()> {
        let mut next = self.history.clone();
        match change {
            Change::Apply => {
                let candidate = self.pending.as_ref().ok_or(())?;
                if !next.matches(candidate) {
                    next.previous = next.current.replace(candidate.clone());
                }
            }
            _ if self.pending.is_some() => return Err(()),
            Change::Choose(index) => {
                let catalog = next.current.as_mut().ok_or(())?;
                if index >= catalog.nodes.len() {
                    return Err(());
                }
                catalog.selected = index;
            }
            Change::Restore => next.current = Some(next.previous.take().ok_or(())?),
            Change::Forget => next = History::default(),
        }
        // One protected write commits the selection and its rollback point together.
        let data = PrivateBytes(serde_json::to_vec(&next).map_err(|_| ())?);
        platform::save(path, &data.0)?;
        self.history = next;
        self.pending = None;
        Ok(())
    }

    fn show(&self, ui: &Profiles<'_>) {
        let index = self.history.current.as_ref().map_or(0, |c| c.selected);
        ui.set_selected(index as i32);
        ui.set_nodes(rows(self.history.nodes().iter().map(|n| row(n, 0))));
        ui.set_restorable(self.history.previous.is_some());
        ui.set_linked(self.history.link().is_some());
        ui.set_has_parameters(
            self.history
                .nodes()
                .first()
                .is_some_and(|n| n.params.is_some()),
        );
        ui.set_candidate_linked(false);
        ui.set_entering(false);
        ui.set_review(ModelRc::default());
        ui.set_next_name(Default::default());
        ui.set_status(ProfileStatus::Idle);
    }

    fn stage(&mut self, ui: &Profiles<'_>, nodes: Vec<Node>, link: Option<Link>) {
        let candidate = self.history.preview(nodes, link);
        if candidate.link.is_some() && self.history.matches(&candidate) {
            ui.set_status(ProfileStatus::Current);
            return;
        }
        ui.set_candidate_linked(candidate.link.is_some());
        let changes = diff(self.history.nodes(), &candidate.nodes);
        ui.set_added(changes.added);
        ui.set_removed(changes.removed);
        ui.set_changed_count(changes.types);
        ui.set_parameter_count(changes.parameters);
        ui.set_next_name(candidate.nodes[candidate.selected].name.as_str().into());
        ui.set_review(rows(changes.rows.into_iter()));
        self.pending = Some(candidate);
        ui.set_status(ProfileStatus::Idle);
    }
}

fn row(node: &Node, change: i32) -> CatalogRow {
    CatalogRow {
        name: node.name.as_str().into(),
        kind: node.kind.as_str().into(),
        change,
    }
}

fn rows(items: impl Iterator<Item = CatalogRow>) -> ModelRc<CatalogRow> {
    Rc::new(VecModel::from(items.collect::<Vec<_>>())).into()
}

#[derive(Default)]
struct Changes {
    rows: Vec<CatalogRow>,
    added: i32,
    removed: i32,
    types: i32,
    parameters: i32,
}

fn diff(old: &[Node], new: &[Node]) -> Changes {
    let mut before: HashMap<_, _> = old.iter().map(|n| (&n.name, n)).collect();
    let mut changes = Changes::default();
    for n in new {
        let change = match before.remove(&n.name) {
            None => {
                changes.added += 1;
                1
            }
            Some(previous) if previous.kind != n.kind => {
                changes.types += 1;
                2
            }
            Some(previous) if previous.params != n.params => {
                changes.parameters += 1;
                if previous.params.is_none() { 4 } else { 3 }
            }
            _ => 0,
        };
        changes.rows.push(row(n, change));
    }
    changes.removed = before.len() as i32;
    changes.rows.extend(
        old.iter()
            .filter(|n| before.contains_key(&n.name))
            .map(|n| row(n, -1)),
    );
    changes
}

fn read(path: PathBuf) -> Result<Vec<Node>, ProfileStatus> {
    let bytes = platform::read_local(&path).map_err(|err| match err {
        platform::ReadError::Invalid => ProfileStatus::Read,
        platform::ReadError::TooLarge => ProfileStatus::Limit,
    })?;
    parse(&PrivateBytes(bytes).0)
}

pub fn setup(window: &AppWindow) {
    let ui = window.global::<Profiles>();
    let Some(path) = preferences::settings_path().map(|p| p.with_file_name("catalog-v1.dat"))
    else {
        ui.set_status(ProfileStatus::Locked);
        return;
    };
    let Ok(history) = History::load(&path) else {
        // Don't overwrite a catalog we can't authenticate or understand.
        ui.set_status(ProfileStatus::Locked);
        return;
    };
    bind(window, path, history, download);
}

type Fetch = fn(&Link) -> Result<Vec<Node>, ProfileStatus>;

enum Source {
    File(PathBuf),
    Remote(Link),
}

impl Source {
    fn fetch(self, download: Fetch) -> Result<(Vec<Node>, Option<Link>), ProfileStatus> {
        match self {
            Self::File(file) => read(file).map(|nodes| (nodes, None)),
            Self::Remote(link) => download(&link).map(|nodes| (nodes, Some(link))),
        }
    }
}

fn bind(window: &AppWindow, path: PathBuf, history: History, download: Fetch) {
    let ui = window.global::<Profiles>();
    let session = Rc::new(RefCell::new(Session {
        history,
        pending: None,
    }));
    session.borrow().show(&ui);
    ui.set_available(true);

    // Wake Slint only when a read finishes. The worker never owns any UI state.
    let (tx, rx) = mpsc::sync_channel(1);
    let weak = window.as_weak();
    let start = Rc::new(move |source: Source| {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if ui.get_busy() || ui.get_reviewing() {
            return;
        }
        let failure = match &source {
            Source::File(_) => {
                ui.set_status(ProfileStatus::Reading);
                ProfileStatus::Read
            }
            Source::Remote(link) => {
                ui.set_entering(false);
                if !link.plausible() {
                    ui.set_status(ProfileStatus::InvalidLink);
                    return;
                }
                ui.set_status(ProfileStatus::Fetching);
                ProfileStatus::Network
            }
        };
        let tx = tx.clone();
        let weak = weak.clone();
        if std::thread::Builder::new()
            .spawn(move || {
                if tx.send(source.fetch(download)).is_ok() {
                    let _ = weak.upgrade_in_event_loop(|w| w.global::<Profiles>().invoke_finish());
                }
            })
            .is_err()
        {
            ui.set_status(failure);
        }
    });
    let import = start.clone();
    ui.on_subscribe(move |value| {
        let value = value.trim();
        let link = if value.len() <= 8192 {
            value.to_owned()
        } else {
            String::new()
        };
        import(Source::Remote(Link(link)));
    });
    let refresh = start.clone();
    let state = session.clone();
    ui.on_refresh(move || {
        if let Some(link) = state.borrow().history.link().cloned() {
            refresh(Source::Remote(link));
        }
    });
    let weak = window.as_weak();
    ui.on_pick(move || {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if ui.get_busy() || ui.get_reviewing() {
            return;
        }
        match platform::pick() {
            Ok(None) => ui.set_status(ProfileStatus::Idle),
            Err(()) => ui.set_status(ProfileStatus::Read),
            Ok(Some(file)) => start(Source::File(file)),
        }
    });
    let weak = window.as_weak();
    let state = session.clone();
    ui.on_finish(move || {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        match rx.try_recv() {
            Ok(Ok((nodes, link))) => state.borrow_mut().stage(&ui, nodes, link),
            Ok(Err(status)) => ui.set_status(status),
            Err(_) => (),
        }
    });
    let weak = window.as_weak();
    let state = session.clone();
    ui.on_cancel(move || {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<Profiles>();
            if !ui.get_busy() {
                state.borrow_mut().pending = None;
                state.borrow().show(&ui);
            }
        }
    });
    let weak = window.as_weak();
    let commit = Rc::new(move |change| {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if ui.get_busy() {
            return;
        }
        let mut state = session.borrow_mut();
        if state.commit(&path, change).is_ok() {
            state.show(&ui);
        } else {
            ui.set_status(ProfileStatus::Storage);
        }
    });
    let apply = commit.clone();
    ui.on_apply(move || apply(Change::Apply));
    let choose = commit.clone();
    ui.on_choose(move |index| choose(Change::Choose(index as usize)));
    let restore = commit.clone();
    ui.on_restore(move || restore(Change::Restore));
    ui.on_forget(move || commit(Change::Forget));
}

#[cfg(test)]
pub(crate) mod tests;

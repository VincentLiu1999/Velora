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
    time::{Duration, Instant},
};

mod automatic;
mod collection;
#[cfg(feature = "local-proxy")]
mod local_proxy;
mod report;
use automatic::Scheduler;
use collection::{Book, Change, Session};
use report::{Report, Usage};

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

fn parse(bytes: &[u8]) -> Result<Report, ProfileStatus> {
    if bytes.len() > 1024 * 1024 {
        return Err(ProfileStatus::Limit);
    }
    project(|output| velora::mihomo::private_catalog_json(bytes, output))
}

fn download(link: &Link) -> Result<Report, ProfileStatus> {
    project(|output| velora::mihomo::private_subscription_json(&link.0, output))
}

fn project(reader: impl FnOnce(&mut [u8]) -> i32) -> Result<Report, ProfileStatus> {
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
            serde_json::from_slice::<Report>(&output.0)
                .ok()
                .filter(|r| valid(&r.nodes) && r.nodes[0].params.is_some() && r.issues <= 15)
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    usage: Option<Usage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    issues: Option<u8>,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    current: Option<Catalog>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    previous: Option<Catalog>,
}

impl History {
    fn valid(&self) -> bool {
        self.current.is_some()
            && self.current.iter().chain(&self.previous).all(|c| {
                valid(&c.nodes)
                    && c.selected < c.nodes.len()
                    && c.link.as_ref().is_none_or(Link::plausible)
                    && (c.usage.is_none() || c.link.is_some())
                    && c.issues.is_none_or(|bits| bits <= 15)
            })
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

    fn same_metadata(&self, candidate: &Catalog) -> bool {
        self.current
            .as_ref()
            .is_some_and(|old| old.usage == candidate.usage && old.issues == candidate.issues)
    }

    fn preview(&self, report: Report, link: Option<Link>) -> Catalog {
        let Report {
            nodes,
            usage,
            issues,
        } = report;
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
            usage,
            issues: Some(issues),
        }
    }

    fn replace(&mut self, candidate: Catalog) {
        if self.matches(&candidate) {
            // Usage and preflight results belong to the latest response. A
            // changing counter alone must never consume the rollback point.
            self.current = Some(candidate);
        } else {
            self.previous = self.current.replace(candidate);
        }
    }
}

impl Session {
    fn show(&self, ui: &Profiles<'_>) {
        #[cfg(feature = "local-proxy")]
        self.relay.borrow_mut().reconcile(&self.book);
        let history = self.book.history();
        let entry = self.book.entries.get(self.book.active);
        ui.set_names(
            Rc::new(VecModel::from(
                self.book
                    .entries
                    .iter()
                    .map(|e| e.name.as_str().into())
                    .collect::<Vec<_>>(),
            ))
            .into(),
        );
        ui.set_active_index(self.book.active as i32);
        ui.set_interval(entry.map_or(0, |e| e.interval));
        ui.set_startup(entry.is_some_and(|e| e.startup));
        ui.set_auto_result(entry.map_or(0, |e| e.runtime.result));
        ui.set_adding(false);
        ui.set_editing(false);
        report::present(ui, history.current.as_ref());
        let index = history.current.as_ref().map_or(0, |c| c.selected);
        ui.set_selected(index as i32);
        ui.set_nodes(rows(history.nodes().iter().map(|n| row(n, 0))));
        ui.set_restorable(history.previous.is_some());
        ui.set_linked(history.link().is_some());
        ui.set_has_parameters(history.nodes().first().is_some_and(|n| n.params.is_some()));
        ui.set_candidate_linked(false);
        ui.set_entering(false);
        ui.set_review(ModelRc::default());
        ui.set_next_name(Default::default());
        ui.set_status(ProfileStatus::Idle);
    }

    fn stage(&mut self, ui: &Profiles<'_>, report: Report, link: Option<Link>, adding: bool) {
        let empty = History::default();
        let history = if adding { &empty } else { self.book.history() };
        let candidate = history.preview(report, link);
        ui.set_adding(adding);
        ui.set_candidate_linked(candidate.link.is_some());
        report::present(ui, Some(&candidate));
        let changes = diff(history.nodes(), &candidate.nodes);
        ui.set_added(changes.added);
        ui.set_removed(changes.removed);
        ui.set_changed_count(changes.types);
        ui.set_parameter_count(changes.parameters);
        ui.set_next_name(candidate.nodes[candidate.selected].name.as_str().into());
        ui.set_review(rows(changes.rows.into_iter()));
        self.pending = Some(candidate);
        self.adding = adding;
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

fn read(path: PathBuf) -> Result<Report, ProfileStatus> {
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
    bind(window, path, download);
}

type Fetch = fn(&Link) -> Result<Report, ProfileStatus>;

enum Source {
    File(PathBuf),
    Remote(Link),
}

impl Source {
    fn fetch(self, download: Fetch) -> Result<(Report, Option<Link>), ProfileStatus> {
        match self {
            Self::File(file) => read(file).map(|nodes| (nodes, None)),
            Self::Remote(link) => download(&link).map(|nodes| (nodes, Some(link))),
        }
    }
}

fn bind(window: &AppWindow, path: PathBuf, download: Fetch) {
    let ui = window.global::<Profiles>();
    let Ok(lease) = platform::lease(&path) else {
        ui.set_status(ProfileStatus::Locked);
        return;
    };
    let Ok(book) = Book::load(&path) else {
        ui.set_status(ProfileStatus::Locked);
        return;
    };
    let session = Rc::new(RefCell::new(Session {
        book,
        ..Default::default()
    }));
    let scheduler = Scheduler::new(window, session.clone(), download);
    #[cfg(feature = "local-proxy")]
    local_proxy::bind(window, &session);
    session.borrow().show(&ui);
    ui.set_available(true);

    // Wake Slint only when a read finishes. The worker never owns any UI state.
    let (tx, rx) = mpsc::sync_channel(1);
    let weak = window.as_weak();
    let state = session.clone();
    let timing = scheduler.clone();
    let start = Rc::new(move |source: Source, adding: bool| {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if ui.get_busy() || ui.get_reviewing() || ui.get_editing() {
            return;
        }
        ui.set_adding(false);
        ui.set_entering(false);
        if adding && state.borrow().book.entries.len() >= platform::MAX_CATALOGS {
            ui.set_status(ProfileStatus::Full);
            return;
        }
        let failure = match &source {
            Source::File(_) => {
                ui.set_status(ProfileStatus::Reading);
                ProfileStatus::Read
            }
            Source::Remote(link) => {
                if !link.plausible() {
                    ui.set_status(ProfileStatus::InvalidLink);
                    return;
                }
                if state.borrow().book.duplicate(link, adding) {
                    ui.set_status(ProfileStatus::DuplicateLink);
                    return;
                }
                ui.set_status(ProfileStatus::Fetching);
                ProfileStatus::Network
            }
        };
        if !adding {
            // Manual requests supersede even an older in-flight check whose
            // response arrives after an unchanged manual result or cancellation.
            let mut session = state.borrow_mut();
            let index = session.book.active;
            if let Some(entry) = session.book.entries.get_mut(index) {
                entry.reset(Instant::now(), false);
                ui.set_auto_result(0);
            }
            drop(session);
            timing.arm();
        }
        let tx = tx.clone();
        let weak = weak.clone();
        if std::thread::Builder::new()
            .spawn(move || {
                if tx.send((adding, source.fetch(download))).is_ok() {
                    let _ = weak.upgrade_in_event_loop(|w| w.global::<Profiles>().invoke_finish());
                }
            })
            .is_err()
        {
            ui.set_status(failure);
        }
    });
    let weak = window.as_weak();
    ui.on_add_link(move || {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if !ui.get_busy() && !ui.get_reviewing() && !ui.get_editing() {
            ui.set_adding(true);
            ui.set_entering(true);
        }
    });
    let import = start.clone();
    let weak = window.as_weak();
    ui.on_subscribe(move |value| {
        let Some(window) = weak.upgrade() else { return };
        let value = value.trim();
        let link = if value.len() <= 8192 {
            value.to_owned()
        } else {
            String::new()
        };
        import(
            Source::Remote(Link(link)),
            window.global::<Profiles>().get_adding(),
        );
    });
    let refresh = start.clone();
    let state = session.clone();
    ui.on_refresh(move || {
        let link = state.borrow().book.history().link().cloned();
        if let Some(link) = link {
            refresh(Source::Remote(link), false);
        }
    });
    let weak = window.as_weak();
    let pick = Rc::new(move |adding| {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if ui.get_busy() || ui.get_reviewing() {
            return;
        }
        ui.set_editing(true);
        let selected = platform::pick();
        ui.set_editing(false);
        match selected {
            Ok(None) => ui.set_status(ProfileStatus::Idle),
            Err(()) => ui.set_status(ProfileStatus::Read),
            Ok(Some(file)) => start(Source::File(file), adding),
        }
    });
    let replace = pick.clone();
    ui.on_pick(move || replace(false));
    ui.on_add_file(move || pick(true));
    let weak = window.as_weak();
    let state = session.clone();
    let background = scheduler.clone();
    let file = path.clone();
    ui.on_finish(move || {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        background.finish(&file, &ui);
        match rx.try_recv() {
            Ok((adding, Ok((report, link)))) => {
                let mut session = state.borrow_mut();
                session.stage(&ui, report, link, adding);
                let candidate = session.pending.as_ref().unwrap();
                if !adding && candidate.link.is_some() && session.book.history().matches(candidate)
                {
                    let saved = if session.book.history().same_metadata(candidate) {
                        Ok(())
                    } else {
                        session.commit(&file, Change::Apply)
                    };
                    session.pending = None;
                    session.show(&ui);
                    ui.set_status(saved.err().unwrap_or(ProfileStatus::Current));
                    drop(session);
                    background.arm();
                }
            }
            Ok((_, Err(status))) => ui.set_status(status),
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
                state.borrow_mut().adding = false;
                state.borrow().show(&ui);
            }
        }
    });
    let weak = window.as_weak();
    let commit = Rc::new(move |change| {
        let _lease = &lease;
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if ui.get_busy() || ui.get_entering() {
            return;
        }
        let mut state = session.borrow_mut();
        match state.commit(&path, change) {
            Ok(()) => state.show(&ui),
            Err(status) => ui.set_status(status),
        }
        drop(state);
        scheduler.arm();
    });
    let switch = commit.clone();
    ui.on_switch_to(move |i| switch(Change::Switch(i as usize)));
    let rename = commit.clone();
    ui.on_rename(move |name| rename(Change::Rename(name.to_string())));
    let schedule = commit.clone();
    ui.on_schedule(move |hours, startup| schedule(Change::Schedule(hours, startup)));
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

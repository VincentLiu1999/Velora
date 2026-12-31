//! Offline catalog only. Never pass user input to the Mihomo executor.
use crate::{
    AppWindow, CatalogRow, ProfileStatus, Profiles, preferences, profile_windows as platform,
};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    name: String,
    kind: String,
}

fn valid(nodes: &[Node]) -> bool {
    let mut names = HashSet::new();
    (1..=512).contains(&nodes.len()) && nodes.iter().all(|node| {
        node.name.trim() == node.name && (1..=128).contains(&node.name.chars().count())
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
    let mut output = vec![0; 512 * 1024];
    let count = velora::mihomo::catalog_json(bytes, &mut output);
    match count {
        -2 => Err(ProfileStatus::Limit),
        -3 => Err(ProfileStatus::Unsupported),
        n if n > 0 && n as usize <= output.len() => {
            serde_json::from_slice::<Vec<Node>>(&output[..n as usize])
                .ok()
                .filter(|nodes| valid(nodes))
                .ok_or(ProfileStatus::Invalid)
        }
        _ => Err(ProfileStatus::Invalid),
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    nodes: Vec<Node>,
    selected: usize,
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
        let history: Self = serde_json::from_slice(&data).map_err(|_| ())?;
        if history.current.is_none() && history.previous.is_some()
            || history
                .current
                .iter()
                .chain(&history.previous)
                .any(|c| !valid(&c.nodes) || c.selected >= c.nodes.len())
        {
            return Err(());
        }
        Ok(history)
    }

    fn nodes(&self) -> &[Node] {
        self.current.as_ref().map_or(&[], |c| &c.nodes)
    }

    fn preview(&self, nodes: Vec<Node>) -> Catalog {
        let selected = self
            .current
            .as_ref()
            .and_then(|old| {
                nodes
                    .iter()
                    .position(|n| n.name == old.nodes[old.selected].name)
            })
            .unwrap_or(0);
        Catalog { nodes, selected }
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
                if candidate.nodes != next.nodes() {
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
        platform::save(path, &serde_json::to_vec(&next).map_err(|_| ())?)?;
        self.history = next;
        self.pending = None;
        Ok(())
    }

    fn show(&self, ui: &Profiles<'_>) {
        let index = self.history.current.as_ref().map_or(0, |c| c.selected);
        ui.set_selected(index as i32);
        ui.set_nodes(rows(self.history.nodes().iter().map(|n| row(n, 0))));
        ui.set_restorable(self.history.previous.is_some());
        ui.set_review(ModelRc::default());
        ui.set_next_name(Default::default());
        ui.set_status(ProfileStatus::Idle);
    }

    fn stage(&mut self, ui: &Profiles<'_>, nodes: Vec<Node>) {
        let candidate = self.history.preview(nodes);
        let (changes, added, removed, changed) = diff(self.history.nodes(), &candidate.nodes);
        ui.set_added(added);
        ui.set_removed(removed);
        ui.set_changed_count(changed);
        ui.set_next_name(candidate.nodes[candidate.selected].name.as_str().into());
        ui.set_review(rows(changes.into_iter()));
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

fn diff(old: &[Node], new: &[Node]) -> (Vec<CatalogRow>, i32, i32, i32) {
    let mut before: HashMap<_, _> = old.iter().map(|n| (&n.name, &n.kind)).collect();
    let (mut added, mut changed) = (0, 0);
    let mut changes: Vec<_> = new
        .iter()
        .map(|n| match before.remove(&n.name) {
            None => {
                added += 1;
                row(n, 1)
            }
            Some(kind) if kind != &n.kind => {
                changed += 1;
                row(n, 2)
            }
            _ => row(n, 0),
        })
        .collect();
    changes.extend(
        old.iter()
            .filter(|n| before.contains_key(&n.name))
            .map(|n| row(n, -1)),
    );
    (changes, added, before.len() as i32, changed)
}

fn read(path: PathBuf) -> Result<Vec<Node>, ProfileStatus> {
    let bytes = platform::read_local(&path).map_err(|err| match err {
        platform::ReadError::Invalid => ProfileStatus::Read,
        platform::ReadError::TooLarge => ProfileStatus::Limit,
    })?;
    parse(&bytes)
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
    bind(window, path, history);
}

fn bind(window: &AppWindow, path: PathBuf, history: History) {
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
    ui.on_pick(move || {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        if ui.get_busy() || ui.get_reviewing() {
            return;
        }
        ui.set_status(ProfileStatus::Reading);
        match platform::pick() {
            Ok(None) => ui.set_status(ProfileStatus::Idle),
            Err(()) => ui.set_status(ProfileStatus::Read),
            Ok(Some(file)) => {
                let tx = tx.clone();
                let weak = weak.clone();
                if std::thread::Builder::new()
                    .spawn(move || {
                        if tx.send(read(file)).is_ok() {
                            let _ = weak
                                .upgrade_in_event_loop(|w| w.global::<Profiles>().invoke_finish());
                        }
                    })
                    .is_err()
                {
                    ui.set_status(ProfileStatus::Read);
                }
            }
        }
    });
    let weak = window.as_weak();
    let state = session.clone();
    ui.on_finish(move || {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Profiles>();
        match rx.try_recv() {
            Ok(Ok(nodes)) => state.borrow_mut().stage(&ui, nodes),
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
mod tests;

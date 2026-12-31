use super::*;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub id: u64,
    pub name: String,
    pub history: History,
    pub interval: i32,
    pub startup: bool,
    #[serde(skip)]
    pub runtime: automatic::Runtime,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Book {
    pub entries: Vec<Entry>,
    pub active: usize,
    last_id: u64,
}

fn valid_name(name: &str) -> bool {
    name.trim() == name && (1..=48).contains(&name.chars().count())
        && !name.contains("://")
        && !name.chars().any(|c| c.is_control() || matches!(c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

impl Book {
    pub fn load(path: &Path) -> Result<Self, ()> {
        let Some(bytes) = platform::load(path)?.map(PrivateBytes) else {
            return Ok(Self::default());
        };
        let book = if let Ok(book) = serde_json::from_slice::<Self>(&bytes.0) {
            book
        } else {
            // Opening a legacy catalog never rewrites it or enables downloads.
            let history: History = serde_json::from_slice(&bytes.0).map_err(|_| ())?;
            let mut book = Self::default();
            if history.current.is_some() || history.previous.is_some() {
                book.push(history).map_err(|_| ())?;
            }
            book
        };
        if book.active >= book.entries.len().max(1) || book.entries.len() > platform::MAX_CATALOGS {
            return Err(());
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for e in &book.entries {
            if e.id == 0
                || e.id > book.last_id
                || !ids.insert(e.id)
                || !e.history.valid()
                || (!e.name.is_empty()
                    && (!valid_name(&e.name) || !names.insert(e.name.to_lowercase())))
                || !matches!(e.interval, 0 | 1 | 6 | 12 | 24)
                || (e.interval != 0 || e.startup) && e.history.link().is_none()
            {
                return Err(());
            }
        }
        book.check_links().map_err(|_| ())?;
        Ok(book)
    }

    pub fn history(&self) -> &History {
        static EMPTY: History = History {
            current: None,
            previous: None,
        };
        self.entries.get(self.active).map_or(&EMPTY, |e| &e.history)
    }

    fn push(&mut self, history: History) -> Result<(), ProfileStatus> {
        if self.entries.len() >= platform::MAX_CATALOGS {
            return Err(ProfileStatus::Full);
        }
        self.last_id = self.last_id.checked_add(1).ok_or(ProfileStatus::Full)?;
        self.active = self.entries.len();
        self.entries.push(Entry {
            id: self.last_id,
            history,
            ..Default::default()
        });
        Ok(())
    }

    pub fn duplicate(&self, link: &Link, adding: bool) -> bool {
        self.entries
            .iter()
            .enumerate()
            .any(|(i, e)| (adding || i != self.active) && e.history.link() == Some(link))
    }

    fn check_links(&self) -> Result<(), ProfileStatus> {
        let mut links = HashSet::new();
        if self
            .entries
            .iter()
            .filter_map(|e| e.history.link())
            .any(|l| !links.insert(&l.0))
        {
            return Err(ProfileStatus::DuplicateLink);
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<(), ProfileStatus> {
        self.check_links()?;
        let data = PrivateBytes(serde_json::to_vec(self).map_err(|_| ProfileStatus::Storage)?);
        platform::save(path, &data.0).map_err(|_| ProfileStatus::Storage)
    }
}

#[derive(Default)]
pub(super) struct Session {
    pub book: Book,
    #[cfg(feature = "local-proxy")]
    pub relay: RefCell<local_proxy::Binding>,
    pub pending: Option<Catalog>,
    pub adding: bool,
}

pub(super) enum Change {
    Apply,
    Choose(usize),
    Restore,
    Forget,
    Switch(usize),
    Rename(String),
    Schedule(i32, bool),
}

impl Session {
    pub fn commit(&mut self, path: &Path, change: Change) -> Result<(), ProfileStatus> {
        let mut next = self.book.clone();
        let index = next.active;
        let bad = ProfileStatus::Storage;
        match change {
            Change::Apply => {
                let candidate = self.pending.as_ref().ok_or(bad)?;
                if self.adding || next.entries.is_empty() {
                    next.push(History::default())?;
                }
                let entry = &mut next.entries[next.active];
                if entry.history.link() != candidate.link.as_ref() {
                    // Consent never follows a replacement URL or a local file.
                    entry.interval = 0;
                    entry.startup = false;
                }
                entry.history.replace(candidate.clone());
                entry.reset(Instant::now(), false);
            }
            _ if self.pending.is_some() || index >= next.entries.len() => return Err(bad),
            Change::Choose(selected) => {
                let catalog = next.entries[index].history.current.as_mut().ok_or(bad)?;
                if selected >= catalog.nodes.len() {
                    return Err(bad);
                }
                catalog.selected = selected;
            }
            Change::Restore => {
                let entry = &mut next.entries[index];
                entry.history.current = Some(entry.history.previous.take().ok_or(bad)?);
                // Leave the restored version in place until the user opts in again.
                entry.interval = 0;
                entry.startup = false;
                entry.reset(Instant::now(), false);
            }
            Change::Forget => {
                next.entries.remove(index);
                next.active = index.min(next.entries.len().saturating_sub(1));
            }
            Change::Switch(i) => {
                if i >= next.entries.len() {
                    return Err(bad);
                }
                next.active = i;
            }
            Change::Rename(name) => {
                let name = name.trim();
                if !valid_name(name)
                    || next
                        .entries
                        .iter()
                        .enumerate()
                        .any(|(i, e)| i != index && e.name.to_lowercase() == name.to_lowercase())
                {
                    return Err(ProfileStatus::InvalidName);
                }
                next.entries[index].name = name.to_owned();
            }
            Change::Schedule(hours, startup) => {
                let entry = &mut next.entries[index];
                if !matches!(hours, 0 | 1 | 6 | 12 | 24) || entry.history.link().is_none() {
                    return Err(bad);
                }
                entry.interval = hours;
                entry.startup = startup;
                entry.reset(Instant::now(), false);
            }
        }
        next.save(path)?;
        self.book = next;
        self.pending = None;
        self.adding = false;
        Ok(())
    }
}

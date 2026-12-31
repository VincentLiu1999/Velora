//! A single one-shot timer and at most one background request. Only the UI
//! thread can change the collection. Workers receive a copy of one link.
use super::*;
use collection::Entry;
use std::cell::Cell;

const UPDATED: i32 = 1;
const CURRENT: i32 = 2;
const FAILED: i32 = 3;
const MANUAL: i32 = 4;
const CHECKING: i32 = 5;

#[derive(Clone, Default)]
pub(super) struct Runtime {
    generation: u64,
    due: Option<Instant>,
    pub result: i32,
}

impl Entry {
    fn next_due(&self, now: Instant) -> Option<Instant> {
        (self.interval > 0).then(|| now + Duration::from_secs(self.interval as u64 * 3600))
    }

    pub fn reset(&mut self, now: Instant, launching: bool) {
        self.runtime.generation += 1;
        self.runtime.result = 0;
        self.runtime.due = if launching && self.startup {
            Some(now)
        } else {
            self.next_due(now)
        };
    }
}

struct Ticket {
    id: u64,
    generation: u64,
    link: Link,
}

impl Book {
    fn take_due(&mut self, now: Instant) -> Option<Ticket> {
        let entry = self
            .entries
            .iter_mut()
            .filter(|e| e.runtime.due.is_some_and(|time| time <= now))
            .min_by_key(|e| e.runtime.due)?;
        entry.runtime.due = entry.next_due(now);
        entry.runtime.result = CHECKING;
        Some(Ticket {
            id: entry.id,
            generation: entry.runtime.generation,
            link: entry.history.link()?.clone(),
        })
    }

    // Resolve by stable identity, never the position that was active at launch.
    fn complete(
        &mut self,
        path: &Path,
        ticket: Ticket,
        result: Result<Report, ProfileStatus>,
        interacting: bool,
    ) -> Option<usize> {
        let i = self.entries.iter().position(|e| {
            e.id == ticket.id
                && e.runtime.generation == ticket.generation
                && e.history.link() == Some(&ticket.link)
        })?;
        let history = &self.entries[i].history;
        let Ok(report) = result else {
            self.entries[i].runtime.result = FAILED;
            return Some(i);
        };
        let candidate = history.preview(report, Some(ticket.link));
        let same = history.matches(&candidate);
        let names: HashSet<_> = candidate.nodes.iter().map(|node| &node.name).collect();
        if (interacting && self.active == i)
            || candidate.issues != Some(0)
            || history
                .nodes()
                .iter()
                .any(|old| old.params.is_none() || !names.contains(&old.name))
        {
            self.entries[i].runtime.result = MANUAL;
            return Some(i);
        }
        if same && history.same_metadata(&candidate) {
            self.entries[i].runtime.result = CURRENT;
            return Some(i);
        }
        let mut next = self.clone();
        next.entries[i].history.replace(candidate);
        if next.save(path).is_ok() {
            *self = next;
            self.entries[i].runtime.result = if same { CURRENT } else { UPDATED };
        } else {
            self.entries[i].runtime.result = FAILED;
        }
        Some(i)
    }
}

type Reply = (Ticket, Result<Report, ProfileStatus>);

pub(super) struct Scheduler {
    window: slint::Weak<AppWindow>,
    timer: slint::Timer,
    session: Rc<RefCell<Session>>,
    fetch: Fetch,
    tx: mpsc::SyncSender<Reply>,
    rx: mpsc::Receiver<Reply>,
    running: Cell<bool>,
}

impl Scheduler {
    pub fn new(window: &AppWindow, session: Rc<RefCell<Session>>, fetch: Fetch) -> Rc<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let now = Instant::now();
        for entry in &mut session.borrow_mut().book.entries {
            entry.reset(now, true);
        }
        let scheduler = Rc::new(Self {
            window: window.as_weak(),
            timer: Default::default(),
            session,
            fetch,
            tx,
            rx,
            running: Cell::new(false),
        });
        scheduler.arm();
        scheduler
    }

    pub fn arm(self: &Rc<Self>) {
        self.timer.stop();
        if self.running.get() {
            return;
        }
        let next = self
            .session
            .borrow()
            .book
            .entries
            .iter()
            .filter_map(|e| e.runtime.due)
            .min();
        if let Some(due) = next {
            let weak = Rc::downgrade(self);
            self.timer.start(
                slint::TimerMode::SingleShot,
                due.saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(1)),
                move || {
                    if let Some(scheduler) = weak.upgrade() {
                        scheduler.start();
                    }
                },
            );
        }
    }

    fn start(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let current = self.session.borrow_mut().book.take_due(Instant::now());
        let Some(ticket) = current else {
            self.arm();
            return;
        };
        let active = {
            let book = &self.session.borrow().book;
            book.entries[book.active].id == ticket.id
        };
        let id = ticket.id;
        if active {
            window.global::<Profiles>().set_auto_result(CHECKING);
        }
        let tx = self.tx.clone();
        let weak = self.window.clone();
        let fetch = self.fetch;
        self.running.set(true);
        if std::thread::Builder::new()
            .spawn(move || {
                let result = fetch(&ticket.link);
                if tx.send((ticket, result)).is_ok() {
                    let _ = weak.upgrade_in_event_loop(|w| w.global::<Profiles>().invoke_finish());
                }
            })
            .is_err()
        {
            self.running.set(false);
            if let Some(e) = self
                .session
                .borrow_mut()
                .book
                .entries
                .iter_mut()
                .find(|e| e.id == id)
            {
                e.runtime.result = FAILED;
            }
            if active {
                window.global::<Profiles>().set_auto_result(FAILED);
            }
            self.arm();
        }
    }

    pub fn finish(self: &Rc<Self>, path: &Path, ui: &Profiles<'_>) {
        let Ok((ticket, result)) = self.rx.try_recv() else {
            return;
        };
        self.running.set(false);
        let interacting =
            ui.get_busy() || ui.get_reviewing() || ui.get_editing() || ui.get_entering();
        let mut state = self.session.borrow_mut();
        if state.book.complete(path, ticket, result, interacting) == Some(state.book.active) {
            let result = state.book.entries[state.book.active].runtime.result;
            if !interacting && matches!(result, UPDATED | CURRENT) {
                state.show(ui);
            } else {
                ui.set_auto_result(result);
            }
        }
        drop(state);
        self.arm();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn data(port: u16) -> Report {
        parse(format!("proxies: [{{name: A, type: http, server: a.invalid, port: {port}}}, {{name: B, type: http, server: b.invalid, port: 80}}]").as_bytes()).unwrap()
    }

    fn add(state: &mut Session, path: &Path, slot: usize) -> Result<(), ProfileStatus> {
        state.adding = true;
        state.pending = Some(History::default().preview(
            data(80),
            Some(Link(format!("https://example.invalid/{slot}"))),
        ));
        state.commit(path, Change::Apply)
    }

    #[test]
    fn automatic_refresh_respects_deadlines_identity_and_consent() {
        let dir = std::env::temp_dir().join(format!("velora-auto-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("catalog");
        let mut session = Session::default();
        add(&mut session, &path, 0).unwrap();
        let hour = Duration::from_secs(3600);
        assert!(session.book.take_due(Instant::now() + hour * 48).is_none());
        assert!(session.commit(&path, Change::Schedule(2, true)).is_err());
        session.commit(&path, Change::Schedule(1, false)).unwrap();
        let now = Instant::now();
        session.book.entries[0].reset(now, true);
        assert!(
            session
                .book
                .take_due(now + hour - Duration::from_millis(1))
                .is_none()
        );
        let first = session.book.take_due(now + hour).unwrap();
        session.commit(&path, Change::Choose(1)).unwrap();
        add(&mut session, &path, 1).unwrap();
        assert_eq!(
            session.book.complete(&path, first, Ok(data(81)), false),
            Some(0)
        );
        let book = Book::load(&path).unwrap();
        assert_eq!(book.active, 1);
        assert!(book.history().previous.is_none());
        let refreshed = &book.entries[0].history;
        assert_eq!(refreshed.current.as_ref().unwrap().selected, 1);
        assert!(refreshed.nodes() == data(81).nodes);
        assert!(refreshed.previous.as_ref().unwrap().nodes == data(80).nodes);
        session.commit(&path, Change::Switch(0)).unwrap();
        let before = fs::read(&path).unwrap();
        let mut removed = data(82);
        removed.nodes.pop();
        let mut warning = data(82);
        warning.issues = 2;
        for (i, (result, expected)) in [
            (Err(ProfileStatus::Network), FAILED),
            (Ok(removed), MANUAL),
            (Ok(warning), MANUAL),
            (Ok(data(82)), MANUAL),
            (Ok(data(82)), FAILED),
        ]
        .into_iter()
        .enumerate()
        {
            let request = session.book.take_due(now + hour * (2 + i as u32)).unwrap();
            session
                .book
                .complete(if i == 4 { &dir } else { &path }, request, result, i == 3);
            assert_eq!(session.book.entries[0].runtime.result, expected);
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        let stale = session.book.take_due(now + hour * 7).unwrap();
        session.commit(&path, Change::Schedule(0, true)).unwrap();
        assert!(
            session
                .book
                .complete(&path, stale, Ok(data(82)), false)
                .is_none()
        );
        assert!(session.book.take_due(now + hour * 48).is_none());
        session.book.entries[0].reset(now, true);
        let deleted = session.book.take_due(now).unwrap();
        session.commit(&path, Change::Forget).unwrap();
        add(&mut session, &path, 0).unwrap();
        assert!(
            session
                .book
                .complete(&path, deleted, Ok(data(82)), false)
                .is_none()
        );
        assert!(session.book.history().nodes() == data(80).nodes);
        for i in 2..platform::MAX_CATALOGS {
            add(&mut session, &path, i).unwrap();
        }
        assert_eq!(add(&mut session, &path, 99), Err(ProfileStatus::Full));
        assert_eq!(
            Book::load(&path).unwrap().entries.len(),
            platform::MAX_CATALOGS
        );
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

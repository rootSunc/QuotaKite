//! Single owner of scheduler state. Local discovery never queues behind a
//! network operation. CLI commands share one slot, including HTTP fallbacks.
use super::*;
use notify::{RecursiveMode, Watcher};
use qk_core::model::Cache;
use qk_core::scheduler::{Query, Scan, Scheduler, Trigger};
use qk_core::store::Writer;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    Manual,
    Wake,
    Overflow,
    Cancel(Provider),
    Quit,
}

enum Message {
    Action(Action),
    Preferences(Box<Settings>),
    Paths,
    Local(Scan, Option<Discovered>),
    Remote(Query, Fetch),
}

#[derive(Clone)]
pub struct Control {
    tx: mpsc::Sender<Message>,
    paths: Arc<Mutex<Option<BTreeSet<PathBuf>>>>,
}
impl Control {
    /// Only the engine owns discovery cutoffs. UI snapshots can be older.
    pub fn apply(&self, settings: Settings) {
        let _ = self.tx.send(Message::Preferences(Box::new(settings)));
    }
    pub fn send(&self, action: Action) {
        let _ = self.tx.send(Message::Action(action));
    }
    /// At most one wakeup is pending, even for a burst of thousands of events.
    pub fn changed(&self, paths: impl IntoIterator<Item = PathBuf>) {
        let mut pending = self.paths.lock().unwrap();
        let Some(batch) = pending.as_mut() else {
            return;
        };
        let notify = batch.is_empty();
        for path in paths {
            batch.insert(path);
            if batch.len() > 1024 {
                *pending = None;
                break;
            }
        }
        if notify {
            let _ = self.tx.send(Message::Paths);
        }
    }
}

fn cli(p: Provider) -> bool {
    matches!(
        p,
        Provider::Claude
            | Provider::Codex
            | Provider::Antigravity
            | Provider::Copilot
            | Provider::Amp
            | Provider::Grok
    )
}

// Reserve both slots for providers that may use both transports in one query.
fn http_slot(p: Provider) -> bool {
    !cli(p) || matches!(p, Provider::Copilot | Provider::Grok)
}

pub struct Engine {
    pub scheduler: Scheduler,
    control: Control,
    rx: mpsc::Receiver<Message>,
}
impl Engine {
    pub fn new(settings: Settings, cache: Cache) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            scheduler: Scheduler::new(settings, cache),
            control: Control {
                tx,
                paths: Arc::new(Mutex::new(Some(BTreeSet::new()))),
            },
            rx,
        }
    }
    pub fn control(&self) -> Control {
        self.control.clone()
    }

    /// Populate a fresh snapshot from local files, discarding query requests.
    pub fn local<B: Backend>(&mut self, sources: &Sources<B>) {
        let now = sources.backend.now();
        let root = sources.paths.home.join(".codex");
        self.scheduler.refresh(Trigger::Timer, now);
        while let Some(scan) = self.scheduler.next_scan(now) {
            let p = scan.provider;
            let found = sources.scan(p, &self.scheduler.settings, None);
            self.scheduler
                .merge(scan, found, &root.to_string_lossy(), now);
            self.scheduler.cancel(p);
        }
    }

    /// One cycle for a command-line snapshot. The application uses watch()
    /// to keep deadlines and directory subscriptions active between cycles.
    pub fn once<B: Backend>(
        &mut self,
        sources: &Sources<B>,
        trigger: Trigger,
        writer: Option<&mut Writer<'_>>,
    ) -> io::Result<()> {
        self.scheduler.refresh(trigger, sources.backend.now());
        self.drive(sources, writer.map(Mutex::new).as_ref(), false, |_, _| {})
    }

    pub fn watch<B: Backend>(
        &mut self,
        sources: &Sources<B>,
        writer: Option<&mut Writer<'_>>,
        publish: impl FnMut(&Scheduler, Time),
    ) -> io::Result<()> {
        self.scheduler.start(sources.backend.now());
        self.drive(sources, writer.map(Mutex::new).as_ref(), true, publish)
    }

    /// One profile lock shared with the independent token scanner. No I/O
    /// against a service or log file occurs under the checkpoint mutex.
    pub fn watch_desktop<B: Backend>(
        &mut self,
        sources: &Sources<B>,
        writer: &Mutex<&mut Writer<'_>>,
        publish: impl FnMut(&Scheduler, Time),
    ) -> io::Result<()> {
        self.scheduler.start(sources.backend.now());
        self.drive(sources, Some(writer), true, publish)
    }

    fn drive<B: Backend>(
        &mut self,
        sources: &Sources<B>,
        writer: Option<&Mutex<&mut Writer<'_>>>,
        watch: bool,
        mut publish: impl FnMut(&Scheduler, Time),
    ) -> io::Result<()> {
        if self.scheduler.settings.platform() != sources.paths.platform() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let default_codex = sources
            .paths
            .home
            .join(".codex")
            .to_string_lossy()
            .into_owned();
        let mut dirs = sources.watched();
        let mut watcher = if watch {
            Some(subscribe(&dirs, self.control())?)
        } else {
            None
        };
        let mut rewatch = sources.backend.now() + TimeDelta::minutes(5);
        let mut local = false;
        let (mut commands, mut http) = (0usize, 0usize);
        let mut dirty = false;
        let mut emit = true;
        let mut stopping = false;
        thread::scope(|scope| {
            loop {
                let now = sources.backend.now();
                if !stopping {
                    if watch {
                        self.scheduler.tick(now);
                        if now >= rewatch {
                            dirs = sources.watched();
                            watcher = Some(subscribe(&dirs, self.control())?);
                            rewatch = now + TimeDelta::minutes(5);
                            emit = true;
                        }
                    }
                    if !local && let Some(scan) = self.scheduler.next_scan(now) {
                        local = true;
                        let tx = self.control.tx.clone();
                        let settings = self.scheduler.settings.clone();
                        thread::Builder::new().spawn_scoped(scope, move || {
                            let found = catch_unwind(AssertUnwindSafe(|| {
                                sources.scan(scan.provider, &settings, scan.paths.as_ref())
                            }))
                            .ok();
                            let _ = tx.send(Message::Local(scan, found));
                        })?;
                    }
                    while let Some(q) = self.scheduler.next_matching(|p| {
                        (!cli(p) || commands == 0) && (!http_slot(p) || http < 2)
                    }) {
                        commands += usize::from(cli(q.account.provider));
                        http += usize::from(http_slot(q.account.provider));
                        let tx = self.control.tx.clone();
                        thread::Builder::new().spawn_scoped(scope, move || {
                            let result =
                                catch_unwind(AssertUnwindSafe(|| sources.remote(&q.account)))
                                    .unwrap_or(Err((Failure::QueryFailed, None)));
                            let _ = tx.send(Message::Remote(q, result));
                        })?;
                    }
                }
                if emit {
                    publish(&self.scheduler, now);
                    emit = false;
                }
                let done = (!watch || stopping) && !local && commands + http == 0;
                if dirty {
                    if let Some(writer) = writer {
                        let mut w = writer.lock().unwrap();
                        w.settings.seen.clone_from(&self.scheduler.settings.seen);
                        w.save_settings()?;
                    }
                    dirty = false;
                }
                if done || self.scheduler.save_due().is_some_and(|at| at <= now) {
                    self.scheduler.flush(|cache| -> io::Result<()> {
                        if let Some(writer) = writer {
                            let mut w = writer.lock().unwrap();
                            w.cache.clone_from(cache);
                            w.save_cache()?;
                        }
                        Ok(())
                    })?;
                }
                if done {
                    drop(watcher);
                    return Ok(());
                }
                let delay = if watch && !stopping {
                    let next = self
                        .scheduler
                        .next_deadline()
                        .unwrap_or(rewatch)
                        .min(rewatch);
                    (next - now).to_std().unwrap_or_default()
                } else {
                    Duration::from_secs(60)
                };
                let message = match self.rx.recv_timeout(delay) {
                    Ok(msg) => msg,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => return Err(io::ErrorKind::BrokenPipe.into()),
                };
                let now = sources.backend.now();
                match message {
                    Message::Preferences(mut settings) => {
                        if settings.platform() != sources.paths.platform() {
                            continue;
                        }
                        settings.seen.clone_from(&self.scheduler.settings.seen);
                        if let Some(writer) = writer {
                            let mut w = writer.lock().unwrap();
                            let disable = w.settings.counts_tokens && !settings.counts_tokens;
                            w.settings = (*settings).clone();
                            if disable {
                                w.disable_and_clear()?
                            } else {
                                w.save_settings()?
                            }
                        }
                        // Display-only changes must not cancel an in-flight quota query.
                        let old = &self.scheduler.settings;
                        let accounts_changed = !old
                            .cursor
                            .iter()
                            .map(|s| (&s.id, &s.label))
                            .eq(settings.cursor.iter().map(|s| (&s.id, &s.label)))
                            || !old
                                .keys
                                .iter()
                                .map(|s| (s.provider, &s.login.id, &s.login.label))
                                .eq(settings
                                    .keys
                                    .iter()
                                    .map(|s| (s.provider, &s.login.id, &s.login.label)));
                        let refresh = accounts_changed
                            || old.language != settings.language
                            || old.terminal_defaults != settings.terminal_defaults
                            || old.hidden != settings.hidden
                            || old.menu_bar != settings.menu_bar;
                        self.scheduler.settings = *settings;
                        if accounts_changed {
                            for p in [
                                Provider::Cursor,
                                Provider::Kimi,
                                Provider::GLM,
                                Provider::OpenCodeGo,
                            ] {
                                self.scheduler.cancel(p);
                            }
                        }
                        if refresh {
                            self.scheduler.refresh(Trigger::Timer, now);
                        }
                        emit = true;
                    }
                    Message::Action(action) => match action {
                        Action::Open => self.scheduler.refresh(Trigger::Open, now),
                        Action::Manual => {
                            self.scheduler.refresh(Trigger::Manual, now);
                            emit = true;
                        }
                        Action::Wake => self.scheduler.wake(now),
                        Action::Overflow => self.scheduler.refresh(Trigger::Timer, now),
                        Action::Cancel(p) => self.scheduler.cancel(p),
                        Action::Quit => stopping = true,
                    },
                    Message::Paths => {
                        let paths = self.control.paths.lock().unwrap().replace(BTreeSet::new());
                        if let Some(paths) = paths {
                            for path in paths {
                                for (p, dir) in &dirs {
                                    if path.starts_with(dir) {
                                        let changed = if path == *dir || path.is_dir() {
                                            None
                                        } else {
                                            path.to_str().map(str::to_owned)
                                        };
                                        self.scheduler.request(*p, Trigger::Event, now, changed)
                                    }
                                }
                            }
                        } else {
                            self.scheduler.refresh(Trigger::Timer, now)
                        }
                    }
                    Message::Local(scan, found) => {
                        local = false;
                        let Some(found) = found else {
                            self.scheduler.cancel(scan.provider);
                            continue;
                        };
                        let changed = scan.provider == Provider::Codex
                            && found.iter().any(|(a, _)| {
                                let path = a.home.as_deref().unwrap_or(&default_codex);
                                self.scheduler
                                    .settings
                                    .seen
                                    .get(path)
                                    .is_none_or(|old| old.id != a.id)
                            });
                        emit = self.scheduler.merge(scan, found, &default_codex, now);
                        dirty = emit && changed;
                    }
                    Message::Remote(q, result) => {
                        commands -= usize::from(cli(q.account.provider));
                        http -= usize::from(http_slot(q.account.provider));
                        emit = self.scheduler.finish(q, result, now);
                    }
                }
            }
        })
    }
}
fn subscribe(
    dirs: &[(Provider, PathBuf)],
    control: Control,
) -> io::Result<notify::RecommendedWatcher> {
    let mut watcher =
        notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
            Ok(e) if !e.need_rescan() => {
                if !e.kind.is_access() && !e.paths.is_empty() {
                    control.changed(e.paths)
                }
            }
            _ => control.send(Action::Overflow),
        })
        .map_err(io::Error::other)?;
    for (_, dir) in dirs {
        // A missing login or a disappearing folder must not disable the timer.
        if dir.is_dir() {
            let _ = watcher.watch(dir, RecursiveMode::Recursive);
        }
    }
    Ok(watcher)
}

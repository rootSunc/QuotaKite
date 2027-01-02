use super::*;
use notify::{RecursiveMode, Watcher};
use qk_core::settings::{Release, Saved, SavedKey};
use qk_core::{
    store::{Store, Writer},
    tokens::{LogRoots, TokenEngine},
};
use qk_providers::{
    Paths, Sources, System,
    engine::{Action as Trigger, Control, Engine},
};
use qk_terminal::live::Directory;
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

pub(crate) enum Job {
    Key(Provider, Option<&'static str>, String, String),
    Setup(Provider),
    Remove(Account),
    Plugin(bool),
    Cursor(bool),
    Shell(usize, bool),
    Check,
    Update(Release),
}
pub(crate) enum Change {
    Key(SavedKey),
    Cursor(Saved),
    Remove(Account),
    Inspect,
    ShellRemoved,
    Release(Option<Release>),
    #[cfg(target_os = "macos")]
    Restart,
    Login,
}
enum Event {
    Quotas(Box<Desktop>),
    Usage(u64, Box<Stats>, bool),
    Sessions,
    Job {
        plugin: bool,
        update: Option<Release>,
        result: io::Result<Change>,
    },
    Failed,
}
#[derive(Clone)]
struct Output {
    tx: mpsc::Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl Output {
    fn send(&self, event: Event) {
        if self.tx.send(event).is_ok() {
            (self.wake)()
        }
    }
}
enum Scan {
    Refresh,
    Reconcile,
    Paths,
    Enabled(bool),
    Quit,
}
struct Service {
    control: Control,
    tx: mpsc::Sender<Scan>,
    rx: mpsc::Receiver<Event>,
    out: Output,
    epoch: Arc<AtomicU64>,
    directory: Directory,
    _watch: Option<notify::RecommendedWatcher>,
    owner: Option<thread::JoinHandle<()>>,
}
impl Drop for Service {
    fn drop(&mut self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        let _ = self.tx.send(Scan::Quit);
        self.control.send(Trigger::Quit);
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}
fn compact(stats: &Stats) -> Stats {
    let mut result = Stats::default();
    let today = Local::now().date_naive();
    for i in 0..30 {
        let date = today - Days::new(i);
        let totals = stats.daily(date);
        if !totals.is_empty() {
            result.days.insert(date, totals);
        }
    }
    result
}
/// A slow full scan must not queue an unbounded copy of each write event.
#[derive(Default)]
struct Changes {
    paths: BTreeSet<PathBuf>,
    overflow: bool,
}
impl Changes {
    fn push(&mut self, paths: impl IntoIterator<Item = PathBuf>, overflow: bool) -> bool {
        if self.overflow {
            return false;
        }
        let idle = self.paths.is_empty();
        self.overflow = overflow;
        if !self.overflow {
            for path in paths {
                self.paths.insert(path);
                if self.paths.len() > 1024 {
                    self.paths.clear();
                    self.overflow = true;
                    break;
                }
            }
        }
        idle && (self.overflow || !self.paths.is_empty())
    }
}
struct TokenWorker<'a> {
    epoch: Arc<AtomicU64>,
    tx: mpsc::Sender<Scan>,
    rx: mpsc::Receiver<Scan>,
    writer: &'a Mutex<&'a mut Writer<'a>>,
    out: Output,
}
impl TokenWorker<'_> {
    fn drive(self, src: &Sources<System>, mut stats: Stats, mut enabled: bool) {
        let mut engine = TokenEngine::new(Platform::NATIVE, now());
        let mut version = 0;
        let mut watcher = None;
        let mut next = now();
        let mut rewatch = next;
        let pending = Arc::new(Mutex::new(Changes::default()));
        let mut roots = None;
        loop {
            if enabled && next <= now() && self.epoch.load(Ordering::Acquire) == version {
                if roots.is_none() || watcher.is_none() || now() >= rewatch {
                    rewatch = now() + TimeDelta::minutes(5);
                    roots = LogRoots::profile(&src.paths.home, &src.paths.store).ok();
                    let tx = self.tx.clone();
                    let changed = pending.clone();
                    watcher =
                        notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
                            let send = match ev {
                                Ok(e) if !e.need_rescan() && e.kind.is_access() => false,
                                Ok(e) if !e.need_rescan() && !e.paths.is_empty() => {
                                    changed.lock().unwrap().push(e.paths, false)
                                }
                                _ => changed.lock().unwrap().push([], true),
                            };
                            if send {
                                let _ = tx.send(Scan::Paths);
                            }
                        })
                        .ok();
                    if let (Some(w), Some(roots)) = (&mut watcher, &roots) {
                        for dir in roots.directories().filter(|d| d.is_dir()) {
                            let _ = w.watch(dir, RecursiveMode::Recursive);
                        }
                    }
                }
                let cancelled = || self.epoch.load(Ordering::Acquire) != version;
                if let Some(paths) = roots.as_ref() {
                    self.out
                        .send(Event::Usage(version, Box::new(compact(&stats)), true));
                    let result = engine.refresh(
                        now(),
                        paths,
                        &mut stats,
                        &mut src.token_feeds(),
                        cancelled,
                        |s| {
                            let writer = self.writer.lock().unwrap();
                            if cancelled() {
                                return Err(io::ErrorKind::Interrupted.into());
                            }
                            writer.write_history(s)
                        },
                    );
                    if !cancelled() {
                        self.out
                            .send(Event::Usage(version, Box::new(compact(&stats)), false));
                    }
                    next = if result.is_err() {
                        now() + TimeDelta::seconds(30)
                    } else {
                        engine.deadline(now())
                    };
                } else {
                    next = now() + TimeDelta::minutes(5)
                }
            }
            let delay = if enabled && self.epoch.load(Ordering::Acquire) == version {
                (next - now()).to_std().unwrap_or_default()
            } else {
                Duration::from_secs(3600)
            };
            let cmd = match self.rx.recv_timeout(delay) {
                Ok(v) => v,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => continue,
            };
            match cmd {
                Scan::Quit => break,
                Scan::Enabled(on) => {
                    version += 1;
                    enabled = on;
                    if !on {
                        stats = Stats::default();
                        watcher = None;
                        roots = None;
                    }
                    engine = TokenEngine::new(Platform::NATIVE, now());
                }
                Scan::Reconcile => {
                    engine.reconcile();
                    roots = None;
                }
                Scan::Paths => {
                    let Changes { paths, overflow } = std::mem::take(&mut *pending.lock().unwrap());
                    if overflow || paths.iter().any(|p| p.is_dir()) {
                        engine.reconcile();
                        roots = None
                    } else {
                        for path in paths {
                            engine.changed(path)
                        }
                    }
                }
                Scan::Refresh => engine.reconcile(),
            }
            next = engine.deadline(now());
        }
    }
}

impl Desktop {
    fn project(s: &Scheduler, at: Time) -> Self {
        let mut data = Self::new(s.settings.clone(), s.cache.clone());
        data.loaded = s.loaded();
        data.refreshing = s.refreshing();
        data.accounts = s.accounts().cloned().collect();
        data.errors = s
            .rows(at)
            .into_iter()
            .filter_map(|r| Some((data.key(r.account), r.error?)))
            .collect();
        data
    }
    pub fn cached(store: &Store, zh: bool) -> io::Result<Self> {
        let mut data = Self::new(store.settings()?, store.cache()?);
        if zh {
            data.settings.language = Language::Zh
        }
        for key in data.cache.keys() {
            let Some((kind, id)) = key.split_once(':') else {
                continue;
            };
            let Some(provider) = Provider::parse(data.platform(), kind) else {
                continue;
            };
            let saved = data
                .settings
                .keys
                .iter()
                .find(|k| k.provider == provider && k.login.id == id)
                .map(|k| &k.login)
                .or_else(|| {
                    data.settings
                        .cursor
                        .iter()
                        .find(|s| provider == Provider::Cursor && s.id == id)
                });
            data.accounts.push(Account {
                provider,
                id: id.into(),
                label: saved.map_or_else(|| provider.name().into(), |s| s.label.clone()),
                current: false,
                home: None,
                desktop: false,
            });
        }
        data.accounts.sort_by_key(|a| a.provider);
        Ok(data)
    }
}
impl Service {
    fn start(
        paths: Paths,
        d: &Desktop,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let (send, rx) = mpsc::channel();
        let out = Output {
            tx: send,
            wake: Arc::new(wake),
        };
        let (tx, scans) = mpsc::channel();
        let directory = Directory::new(&paths.store);
        let mut engine = Engine::new(d.settings.clone(), d.cache.clone());
        let control = engine.control();
        let epoch = Arc::new(AtomicU64::new(0));
        let (notify, events, generation) = (out.clone(), tx.clone(), epoch.clone());
        let (ready, start) = mpsc::sync_channel(1);
        let owner = thread::Builder::new().name("quota".into()).spawn(move || {
            let run = || -> io::Result<()> {
                let sources = Sources::new(paths, System::default());
                let mut writer = sources.paths.store.writer_with_lock(|| {
                    let _ = ready.send(());
                })?;
                let stats = std::mem::take(&mut writer.history);
                let enabled = writer.settings.counts_tokens;
                let shared = Mutex::new(&mut writer);
                thread::scope(|scope| {
                    let worker = TokenWorker {
                        epoch: generation.clone(),
                        tx: events.clone(),
                        rx: scans,
                        writer: &shared,
                        out: notify.clone(),
                    };
                    let src = &sources;
                    scope.spawn(move || worker.drive(src, stats, enabled));
                    let mut loaded = false;
                    let result = engine.watch_desktop(src, &shared, |s, at| {
                        loaded |= s.loaded();
                        if loaded || s.accounts().next().is_some() {
                            let mut d = Desktop::project(s, at);
                            d.loaded = loaded;
                            notify.send(Event::Quotas(Box::new(d)));
                        }
                    });
                    generation.fetch_add(1, Ordering::SeqCst);
                    let _ = events.send(Scan::Quit);
                    result
                })
            };
            if run().is_err() {
                notify.send(Event::Failed)
            }
        })?;
        // A second instance must never edit an active profile.
        start
            .recv()
            .map_err(|_| io::Error::other("QuotaKite profile unavailable"))?;
        let publisher = out.clone();
        let mut watch = notify::recommended_watcher(move |_: notify::Result<notify::Event>| {
            publisher.send(Event::Sessions)
        })
        .ok();
        if let Some(w) = &mut watch {
            std::fs::create_dir_all(&directory.root)?;
            let _ = w.watch(&directory.root, RecursiveMode::NonRecursive);
        }
        Ok(Self {
            control,
            tx,
            rx,
            out,
            epoch,
            directory,
            _watch: watch,
            owner: Some(owner),
        })
    }
}
pub struct App {
    pub desktop: Desktop,
    pub view: View,
    pub frame: Frame,
    pub open: bool,
    service: Option<Service>,
    counting: bool,
    checking: bool,
}
impl App {
    pub fn isolated(d: Desktop) -> Self {
        Self {
            counting: d.settings.counts_tokens,
            desktop: d,
            view: View::default(),
            frame: Frame::default(),
            open: false,
            service: None,
            checking: false,
        }
    }
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let args: Vec<_> = std::env::args_os().collect();
        let flag = |name: &str| args.iter().any(|a| a == name);
        let zh = flag("--zh");
        if let Some(i) = args.iter().position(|a| a == "--data-root") {
            let base = args.get(i + 1).ok_or(io::ErrorKind::InvalidInput)?;
            let store = Store::resolve(std::path::Path::new(base), Platform::NATIVE)?;
            let mut d = Desktop::cached(&store, zh)?;
            d.loaded = true;
            d.usage = compact(&store.history()?);
            return Ok(Self::isolated(d));
        }
        if flag("--demo")
            || flag("--probe")
            || flag("--empty")
            || flag("--png")
            || flag("--ui-test")
        {
            return Ok(Self::isolated(Desktop::demo(
                Platform::NATIVE,
                zh,
                flag("--empty"),
                now(),
            )));
        }
        let paths = Paths::native()?;
        let d = Desktop::cached(&paths.store, false)?;
        let service = Service::start(paths, &d, wake)?;
        let mut app = Self::isolated(d);
        app.service = Some(service);
        Ok(app)
    }
    pub fn live(&self) -> bool {
        self.service.is_some()
    }
    pub fn initialize(&mut self, native: &impl Native) {
        if self.live() {
            self.inspect(native);
            if self.desktop.settings.login_item_set.is_none()
                && setup::installed()
                && (self.desktop.integrations.login == Some(true)
                    || native.login(Some(true)) == Some(true))
            {
                self.desktop.settings.login_item_set = Some(true);
                self.desktop.integrations.login = Some(true);
                self.save();
            }
            self.check();
            thread::spawn(setup::upgrade_plugin);
        }
    }
    pub fn check(&mut self) {
        let s = &self.desktop.settings;
        if self.live()
            && (cfg!(windows) || setup::packaged())
            && !self.checking
            && s.checks_for_updates
            && update::due(s.last_update_check, now())
        {
            self.checking = true;
            self.desktop.settings.last_update_check = Some(now());
            self.save();
            self.submit(Job::Check)
        }
    }
    pub fn wake(&self) {
        if let Some(s) = &self.service {
            s.control.send(Trigger::Wake);
            let _ = s.tx.send(Scan::Reconcile);
        }
    }
    pub fn show(&mut self, page: Page) {
        let page = if page == Page::Usage && !self.desktop.settings.counts_tokens {
            Page::Quotas
        } else {
            page
        };
        self.view = View {
            page,
            ..View::default()
        };
        self.open = true;
        self.sessions();
        self.refresh(false);
        if page == Page::Usage {
            self.recount()
        }
    }
    pub fn draw(&mut self, limit: f64, measure: &Measure<'_>) {
        let t = now();
        self.frame = self.desktop.frame(&self.view, t, limit, measure);
        self.view.offset = self.view.offset.min(self.frame.limit());
    }
    pub(crate) fn inspect(&mut self, host: &impl Native) {
        if self.live()
            && let Ok(paths) = Paths::native()
        {
            let busy = self.desktop.integrations.busy;
            self.desktop.integrations = setup::inspect(&paths);
            self.desktop.integrations.busy = busy;
            self.desktop.integrations.login = host.login(None);
        }
    }
    fn sessions(&mut self) {
        if let Some(s) = &self.service {
            let d = &mut self.desktop;
            d.sessions = s.directory.options(&d.settings, &d.accounts);
        }
    }
    pub fn session_tick(&mut self) -> bool {
        if !self.open
            || self.view.page != Page::Quotas
            || self.desktop.settings.terminal_accounts.len() < 2
        {
            return false;
        }
        let Some(s) = &self.service else { return false };
        let sessions = s
            .directory
            .options(&self.desktop.settings, &self.desktop.accounts);
        if sessions == self.desktop.sessions {
            return false;
        }
        self.desktop.sessions = sessions;
        true
    }
    pub fn shutdown(&mut self) {
        self.service.take();
    }
    pub(crate) fn cancel(&mut self, key: &str) {
        if let Some(s) = &self.service {
            s.directory.cancel_involving(key)
        }
        self.sessions();
    }
    pub(crate) fn perform(&mut self, c: &Choice) -> bool {
        if let Some(s) = &self.service {
            let ok = s
                .directory
                .options(&self.desktop.settings, &self.desktop.accounts)
                .contains(c)
                && s.directory.perform(c);
            self.sessions();
            ok
        } else if let Some(o) = self.desktop.sessions.iter_mut().find(|o| *o == c) {
            o.cancel = !o.cancel;
            true
        } else {
            false
        }
    }
    pub(crate) fn refresh(&self, manual: bool) {
        if let Some(s) = &self.service {
            s.control.send(if manual {
                Trigger::Manual
            } else {
                Trigger::Open
            });
        }
    }
    pub fn recount(&self) {
        if let Some(s) = &self.service
            && self.desktop.settings.counts_tokens
        {
            let _ = s.tx.send(Scan::Refresh);
        }
    }
    pub(crate) fn save(&mut self) {
        if let Some(s) = &self.service {
            let enabled = self.desktop.settings.counts_tokens;
            s.control.apply(self.desktop.settings.clone());
            if enabled != self.counting {
                s.epoch.fetch_add(1, Ordering::SeqCst);
                self.counting = enabled;
                let _ = s.tx.send(Scan::Enabled(enabled));
            }
            self.sessions();
        }
    }
    fn submit(&self, job: Job) {
        let Some(s) = &self.service else { return };
        let out = s.out.clone();
        let control = s.control.clone();
        thread::spawn(move || {
            let plugin = matches!(job, Job::Plugin(_));
            let update = if let Job::Update(r) = &job {
                Some(r.clone())
            } else {
                None
            };
            let result = setup::execute(job);
            if matches!(
                result,
                Ok(Change::Login | Change::Cursor(_) | Change::Remove(_))
            ) {
                control.send(Trigger::Overflow);
            }
            if matches!(result, Ok(Change::Login | Change::Cursor(_))) {
                thread::spawn(move || {
                    let mut previous = 0;
                    for n in [15, 30, 60, 120, 240] {
                        thread::sleep(Duration::from_secs(n - previous));
                        previous = n;
                        control.send(Trigger::Overflow)
                    }
                });
            }
            out.send(Event::Job {
                plugin,
                update,
                result,
            })
        });
    }
    pub(crate) fn run(&mut self, job: Job, host: &impl Native) {
        if !self.live() {
            host.alert(
                "QuotaKite",
                self.desktop.l(
                    "Preview mode keeps your sign-ins and system settings unchanged.",
                    "预览模式不会更改登录信息和系统设置。",
                ),
            );
            return;
        }
        match job {
            Job::Plugin(_) => self.desktop.integrations.busy = true,
            Job::Update(ref r) if r.digest.is_some() => self.desktop.updating = true,
            _ => {}
        }
        self.submit(job)
    }
    pub fn poll(&mut self, host: &impl Native) -> Option<Outcome> {
        let mut changed = false;
        while let Some(event) = self.service.as_ref().and_then(|s| s.rx.try_recv().ok()) {
            changed = true;
            let d = &mut self.desktop;
            match event {
                Event::Quotas(q) => {
                    d.loaded |= q.loaded;
                    d.refreshing = q.refreshing;
                    d.settings.seen = q.settings.seen;
                    d.accounts = q.accounts;
                    d.cache = q.cache;
                    d.errors = q.errors;
                    if self.open {
                        self.sessions()
                    }
                }
                Event::Usage(g, stats, busy) => {
                    if d.settings.counts_tokens
                        && self.service.as_ref().unwrap().epoch.load(Ordering::Acquire) == g
                    {
                        d.usage = *stats;
                        d.scanning = busy;
                    }
                }
                Event::Sessions => {
                    self.session_tick();
                }
                Event::Failed => {
                    host.alert(
                        "QuotaKite",
                        d.l(
                            "Could not save your profile. Reopen QuotaKite.",
                            "无法保存配置，请重新打开 QuotaKite。",
                        ),
                    );
                    return Some(Outcome::Quit);
                }
                Event::Job {
                    plugin,
                    update,
                    result,
                } => {
                    if plugin {
                        d.integrations.busy = false;
                    }
                    if update.is_some() {
                        d.updating = false;
                    }
                    match result {
                        Err(error) => {
                            if let Some(mut r) = update
                                && r.digest.is_some()
                            {
                                let detail = if error.kind() == io::ErrorKind::InvalidData {
                                    d.l(
                                        "The update failed verification. Nothing was installed.",
                                        "更新包校验失败，未安装更新。",
                                    )
                                } else {
                                    d.l(
                                        "Try again or download the update from GitHub.",
                                        "请重试，或前往 GitHub 手动下载更新。",
                                    )
                                };
                                if host
                                    .ask(&d.dialog(
                                        d.l("Couldn't Update QuotaKite", "无法更新 QuotaKite"),
                                        detail,
                                        d.l("Open Release Page", "打开发布页"),
                                        Input::Confirm,
                                    ))
                                    .is_some()
                                {
                                    r.digest = None;
                                    self.submit(Job::Update(r))
                                }
                                continue;
                            }
                            host.alert("QuotaKite",d.l("The operation failed. Check the installation, permissions and sign-in.","操作失败，请检查安装、权限和登录状态。"));
                            continue;
                        }
                        #[cfg(target_os = "macos")]
                        Ok(Change::Restart) => return Some(Outcome::Quit),
                        Ok(Change::Release(r)) => {
                            self.checking = false;
                            if let Some(r) = r {
                                d.settings.latest_release = Some(r)
                            } else {
                                continue;
                            }
                        }
                        Ok(Change::Key(k)) => {
                            d.settings
                                .keys
                                .retain(|v| v.provider != k.provider || v.login.id != k.login.id);
                            d.settings.keys.push(k);
                        }
                        Ok(Change::Cursor(a)) => {
                            d.settings.cursor.retain(|v| v.id != a.id);
                            d.settings.cursor.push(a);
                        }
                        Ok(Change::Remove(a)) => {
                            d.settings.forget(&a);
                            d.settings
                                .keys
                                .retain(|v| v.provider != a.provider || v.login.id != a.id);
                            if a.provider == Provider::Cursor {
                                d.settings.cursor.retain(|v| v.id != a.id)
                            }
                            self.cancel(&a.key(Platform::NATIVE));
                        }
                        Ok(Change::ShellRemoved) => {
                            self.inspect(host);
                            if !self.desktop.integrations.shells.iter().any(|s| s.1) {
                                self.desktop.settings.terminal_defaults.clear()
                            }
                        }
                        Ok(Change::Inspect | Change::Login) => {
                            self.inspect(host);
                        }
                    }
                    self.save();
                }
            }
        }
        changed.then_some(Outcome::Render)
    }
}

#[derive(Clone, Copy)]
pub enum Key {
    Escape,
    Tab,
    Previous,
    Up,
    Down,
    Left,
    Right,
    Enter,
    MoveUp,
    MoveDown,
    Menu,
    Settings,
    Refresh,
    Quit,
}
impl App {
    pub fn key(&mut self, key: Key, host: &impl Native) -> Outcome {
        use Key::*;
        let action = match key {
            Escape => Some(Action::Close),
            Menu => Some(Action::Menu),
            Settings => Some(Action::Settings),
            Refresh => Some(Action::Refresh),
            Quit => Some(Action::Quit),
            Enter
                if self.view.page == Page::Quotas
                    && self.frame.hits.iter().any(|h| h.action == Action::Add) =>
            {
                Some(Action::Add)
            }
            Enter => self.view.focus.clone(),
            Left if self.view.page == Page::Usage => Some(Action::Back),
            Right if self.view.page == Page::Quotas && self.desktop.settings.counts_tokens => {
                Some(Action::Usage)
            }
            MoveUp | MoveDown => match &self.view.focus {
                Some(Action::Share(a)) if self.desktop.settings.switching(a.provider).custom => {
                    Some(Action::Move(
                        a.clone(),
                        if matches!(key, MoveUp) { -1 } else { 1 },
                    ))
                }
                _ => None,
            },
            Left | Right => self
                .desktop
                .tab_key(&self.view, if matches!(key, Left) { -1 } else { 1 }),
            Tab | Previous | Up | Down => {
                self.view.navigate(
                    &self.frame,
                    if matches!(key, Previous | Up) { -1 } else { 1 },
                );
                None
            }
        };
        action.map_or(Outcome::Render, |a| self.act(a, host))
    }
    pub fn pointer(&mut self, x: f64, y: f64) -> bool {
        self.view.point(&self.frame, x, y)
    }
    pub fn scroll(&mut self, delta: f64) -> bool {
        self.view.scroll(&self.frame, delta)
    }
    pub fn tick(&mut self) {
        self.check();
        if self.open && self.view.page == Page::Usage {
            self.recount()
        }
    }
}
/// Dispatch non-graphical entry points before touching the status bar or taking
/// the profile lock. A command-line snapshot must never rewrite saved totals.
pub fn command() -> io::Result<bool> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(first) = args.first() {
        if first == "--quota-hook" {
            let _ = qk_terminal::live::hook(args.get(1).and_then(|v| v.to_str()));
            return Ok(true);
        }
        if first == "--terminal" {
            std::process::exit(qk_terminal::run(&args))
        }
    }
    let flag = |name: &str| args.iter().any(|a| a == name);
    if !flag("--once") && !flag("--tokens") {
        return Ok(false);
    }
    let d = if flag("--demo") || flag("--empty") || flag("--data-root") {
        App::start(|| {})?.desktop
    } else {
        snapshot(!flag("--tokens"), flag("--tokens"), flag("--zh"))?
    };
    if flag("--tokens") {
        for &p in Provider::ALL {
            let sum = |n| d.usage.total(Local::now().date_naive(), n, Some(p));
            if sum(30).total() != 0 {
                println!(
                    "{} tokens {}",
                    p.name(),
                    [1, 7, 30]
                        .map(|n| format!(
                            "{n}d={} ({} new)",
                            short(sum(n).total()),
                            short(sum(n).new)
                        ))
                        .join(" ")
                );
            }
        }
    } else {
        let rows = d.rows(now());
        if d.win() {
            println!("QuotaKite {}", include_str!("../../../VERSION").trim());
            for provider in Provider::ALL {
                if !rows.iter().any(|r| r.account.provider == *provider) {
                    println!("{}: {}", provider.name(), d.l("not signed in", "未登录"));
                }
            }
        }
        for r in rows {
            let quotas = r
                .reading
                .map(|v| {
                    v.windows
                        .iter()
                        .map(|w| w.current(now()).map_or("-".into(), |u| format!("{u:.1}%")))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let failure = r.error.map(|e| d.failure(Some(e))).unwrap_or_default();
            let plan = r.reading.and_then(|r| r.plan.as_deref()).unwrap_or("-");
            println!(
                "{} [***] {plan} {quotas} {failure}",
                r.account.provider.name()
            );
        }
    }
    Ok(true)
}
pub fn snapshot(quotas: bool, tokens: bool, zh: bool) -> io::Result<Desktop> {
    let paths = Paths::native()?;
    let mut settings = paths.store.settings()?;
    settings.language = if zh { Language::Zh } else { Language::En };
    let src = Sources::new(paths, System::default());
    let mut d = if quotas {
        let mut engine = Engine::new(settings, Cache::new());
        engine.once(&src, qk_core::scheduler::Trigger::Manual, None)?;
        Desktop::project(&engine.scheduler, now())
    } else {
        Desktop::new(settings, Cache::new())
    };
    if tokens {
        let roots = LogRoots::profile(&src.paths.home, &src.paths.store)?;
        TokenEngine::new(Platform::NATIVE, now()).refresh(
            now(),
            &roots,
            &mut d.usage,
            &mut src.token_feeds(),
            || false,
            |_| Ok(()),
        )?;
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_change_bursts_schedule_one_wakeup_then_fall_back_to_reconciliation() {
        let mut batch = Changes::default();
        assert!(!batch.push([], false));
        assert!(batch.push(["fixture.jsonl".into()], false));
        for _ in 0..5000 {
            assert!(!batch.push(["fixture.jsonl".into()], false))
        }
        assert_eq!(batch.paths.len(), 1);
        assert!(!batch.push((0..1025).map(|i| format!("{i}.jsonl").into()), false));
        assert!(batch.paths.is_empty() && batch.overflow);
        assert!(!batch.push([], true));
        let _ = std::mem::take(&mut batch);
        assert!(batch.push([], true));
    }
}

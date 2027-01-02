use super::*;
use bridge::Bridge;
use live::{Directory, Publisher};
use notify::{RecursiveMode, Watcher};
use process::{Running, console};
use qk_providers::{Paths, System};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;
use turn::{Phase, Point, Turn};

#[cfg(unix)]
fn executable(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|f| {
            f.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}
fn original(mut cmd: Command, args: &[OsString]) -> i32 {
    cmd.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = cmd.exec();
        126
    }
    #[cfg(windows)]
    {
        cmd.status().map_or(1, process::code)
    }
}

pub fn run(argv: &[OsString]) -> i32 {
    #[cfg(unix)]
    let [flag, name, args @ ..] = argv else {
        return 127;
    };
    #[cfg(unix)]
    if flag != "--terminal" {
        return 127;
    }
    #[cfg(windows)]
    let [name, exe, args @ ..] = argv else {
        return 127;
    };
    let Some(name) = name.to_str().filter(|s| policy::COMMANDS.contains(s)) else {
        return 127;
    };
    #[cfg(unix)]
    let Some(exe) = executable(name) else {
        let lang = Paths::native()
            .and_then(|p| p.store.settings())
            .map(|s| s.language)
            .unwrap_or_default();
        eprintln!("{name}: {}", text(lang, "Command not found", "未找到命令"));
        return 127;
    };
    #[cfg(windows)]
    let exe = PathBuf::from(exe);
    #[cfg(windows)]
    if !exe.is_absolute() || !exe.is_file() {
        return 127;
    }
    #[cfg(windows)]
    console();
    let mut cmd = Command::new(&exe);
    let pass = |cmd| original(cmd, args);
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return pass(cmd);
    }
    let Some(strings) = args
        .iter()
        .map(|s| s.to_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
    else {
        return pass(cmd);
    };
    let Some(p) = policy::provider(name, &strings) else {
        return pass(cmd);
    };
    if !policy::eligible(p, &strings, |key| {
        std::env::var_os(key).map(|s| !s.is_empty())
    }) {
        return pass(cmd);
    }
    let Ok(paths) = Paths::native() else { return 1 };
    if name == "agent" {
        #[cfg(unix)]
        let cursor = executable("cursor-agent");
        #[cfg(windows)]
        let cursor = qk_providers::find(&paths, "cursor-agent");
        if !cursor.is_some_and(|path| {
            turn::same(
                Platform::NATIVE,
                &path.canonicalize().unwrap_or(path).to_string_lossy(),
                &exe.canonicalize()
                    .unwrap_or_else(|_| exe.clone())
                    .to_string_lossy(),
            )
        }) {
            return pass(cmd);
        }
    }
    let Ok(settings) = paths.store.settings() else {
        eprintln!("QuotaKite · Cannot read account settings. 无法读取账户配置。");
        return 1;
    };
    let lang = settings.language;
    let sources = Sources::new(paths, System::default());
    let plan = policy::plan(p, &settings, || sources.discover(p, &settings));
    let current = match &plan {
        policy::Plan::Original => return pass(cmd),
        policy::Plan::Missing => {
            eprintln!(
                "{}",
                text(
                    lang,
                    "QuotaKite · Selected account unavailable. Choose another account in the quota panel.",
                    "QuotaKite · 所选账户不可用，请在额度面板中切换账户。"
                )
            );
            return 1;
        }
        policy::Plan::Selected(a) | policy::Plan::Managed(a) => a,
    };
    if let Some(service) = policy::service(&strings)
        && !policy::matches(current, service)
    {
        return pass(cmd);
    }
    let host = Host {
        dir: Directory::new(&sources.paths.store),
        sources,
        exe,
        args: strings,
        lang,
    };
    if matches!(plan, policy::Plan::Managed(_)) {
        if let Ok(prepared) = host.prepare(current, None) {
            console();
            return host.drive(current.clone(), prepared).unwrap_or_else(|_| {
                eprintln!(
                    "{}",
                    text(
                        lang,
                        "QuotaKite could not start the session.",
                        "QuotaKite 无法启动会话。"
                    )
                );
                if cfg!(windows) { 1 } else { 126 }
            });
        }
        eprintln!(
            "{}",
            text(
                lang,
                "QuotaKite could not prepare session switching.",
                "QuotaKite 无法准备会话切换。"
            )
        );
    }
    if launch::variables(&host.sources, &mut cmd, current, &host.args, None).is_err()
        || !host.available(current)
    {
        eprintln!(
            "{}",
            text(
                lang,
                "QuotaKite · Selected sign-in unavailable.",
                "QuotaKite · 无法使用所选账户登录。"
            )
        );
        return 1;
    }
    pass(cmd)
}

struct Host<B> {
    dir: Directory,
    sources: Sources<B>,
    exe: PathBuf,
    args: Vec<String>,
    lang: Language,
}

struct Prepared {
    cmd: Command,
    bridge: Option<Bridge>,
    events: mpsc::SyncSender<()>,
    rx: mpsc::Receiver<()>,
    folder: tempfile::TempDir,
}
impl Prepared {
    fn raw(&self) -> Option<Turn> {
        match &self.bridge {
            Some(b) => b.turn(),
            None => live::marker(self.folder.path()),
        }
    }
    fn turn(&self, home: &Path) -> Option<Turn> {
        self.raw().map(|t| t.check(home))
    }
    fn valid(&self) -> bool {
        self.bridge.as_ref().is_none_or(Bridge::connected)
    }
}

/// Subscribe before reading the initial state. A single pending wakeup covers
/// a burst, including atomic renames. Degrade to polling only on watcher errors.
struct Changes {
    watcher: Option<notify::RecommendedWatcher>,
    failed: Arc<AtomicBool>,
    log: Option<PathBuf>,
}
impl Changes {
    fn new(session: &Prepared, dir: &Directory) -> Self {
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let tx = session.events.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_err() {
                flag.store(true, Ordering::Relaxed)
            }
            let _ = tx.try_send(());
        })
        .ok()
        .and_then(|mut w| {
            w.watch(session.folder.path(), RecursiveMode::NonRecursive)
                .ok()?;
            w.watch(&dir.root, RecursiveMode::NonRecursive).ok()?;
            Some(w)
        });
        Self {
            watcher,
            failed,
            log: None,
        }
    }
    fn follow(&mut self, log: Option<PathBuf>) {
        if self.log == log {
            return;
        }
        if let Some(w) = &mut self.watcher {
            if let Some(path) = self.log.take() {
                let _ = w.unwatch(&path);
            }
            if let Some(path) = log {
                if w.watch(&path, RecursiveMode::NonRecursive).is_ok() {
                    self.log = Some(path)
                } else {
                    self.failed.store(true, Ordering::Relaxed)
                }
            }
        }
    }
    fn wait(&self, rx: &mpsc::Receiver<()>) {
        if self.watcher.is_some() && !self.failed.load(Ordering::Relaxed) {
            let _ = rx.recv();
        } else {
            let _ = rx.recv_timeout(Duration::from_millis(300));
        }
    }
}
impl<B: Backend> Host<B> {
    fn available(&self, a: &Account) -> bool {
        self.sources
            .paths
            .store
            .settings()
            .is_ok_and(|s| self.sources.discover(a.provider, &s).contains(a))
    }
    fn prepare(&self, a: &Account, from: Option<&Point>) -> io::Result<Prepared> {
        let folder = tempfile::Builder::new().prefix("QuotaKite-").tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o700))?;
        }
        let mut cmd = Command::new(&self.exe);
        cmd.env("QUOTAKITE_SESSION", folder.path())
            .env("QUOTAKITE_CWD", std::env::current_dir()?);
        let args = if from.is_none() || a.provider.uses_open_code() {
            self.args.as_slice()
        } else {
            &[]
        };
        launch::variables(&self.sources, &mut cmd, a, args, Some(folder.path()))?;
        let (events, rx) = mpsc::sync_channel(1);
        let bridge = if a.provider == Provider::Codex {
            Some(Bridge::start(
                &mut cmd,
                folder.path(),
                from,
                self.lang,
                events.clone(),
            )?)
        } else {
            launch::configure(
                &mut cmd,
                a.provider,
                folder.path(),
                from,
                &self.sources.paths.home,
                self.lang,
                self.dir.platform,
            )?;
            None
        };
        cmd.args(args);
        Ok(Prepared {
            cmd,
            bridge,
            events,
            rx,
            folder,
        })
    }
    fn choose(
        &self,
        current: &Account,
        point: &Point,
        request: Option<&str>,
        visited: &BTreeSet<String>,
    ) -> Option<Account> {
        let s = self.sources.paths.store.settings().ok()?;
        if request.is_none() && !s.switching(current.provider).enabled {
            return None;
        }
        let accounts = self.sources.discover(current.provider, &s);
        match request {
            Some(key) => policy::manual(&s, current, &accounts, key).cloned(),
            None => policy::destination(&self.sources, &s, current, &accounts, point, visited),
        }
    }
    fn approved(&self, current: &Account, next: &Account, auto: bool) -> bool {
        let Ok(s) = self.sources.paths.store.settings() else {
            return false;
        };
        if auto && !s.switching(current.provider).enabled {
            return false;
        }
        let accounts = self.sources.discover(current.provider, &s);
        policy::manual(&s, current, &accounts, &next.key(s.platform())) == Some(next)
    }
    fn drive(&self, mut current: Account, mut session: Prepared) -> io::Result<i32> {
        let home = &self.sources.paths.home;
        let cwd = std::env::current_dir()?;
        let mut visited = BTreeSet::new();
        directory(&self.dir.root)?;
        'launch: loop {
            if !self.available(&current) || !session.valid() {
                return Err(invalid());
            }
            let mut changes = Changes::new(&session, &self.dir);
            let mut child = Running::spawn(&mut session.cmd, session.events.clone())?;
            visited.insert(current.key(self.dir.platform));
            let mut live = Publisher::new(&self.dir);
            let mut handled = None;
            let mut poll = true;
            loop {
                if !poll {
                    changes.wait(&session.rx)
                }
                poll = false;
                if let Some(code) = child.status()? {
                    return Ok(code);
                }
                let raw = session.raw();
                changes.follow(raw.as_ref().and_then(|t| t.log(home)));
                let state = raw.map(|t| t.check(home));
                live.update(state.as_ref(), &current, &cwd);
                let Some(turn) = state else { continue };
                if turn.phase == Phase::Working {
                    continue;
                }
                let request = self.dir.requested(turn.token);
                let auto = request.is_none();
                if !auto && turn.busy() {
                    continue;
                }
                if auto {
                    if !matches!(turn.phase, Phase::Limited | Phase::Retrying) {
                        handled = None;
                        continue;
                    }
                    if handled.as_ref() == Some(&turn) {
                        continue;
                    }
                    handled = Some(turn.clone());
                }
                let point = &turn.point;
                let cancel = || {
                    if !auto && self.dir.requested(turn.token) == request {
                        self.dir.cancel(turn.token);
                        eprintln!(
                            "{}",
                            text(
                                self.lang,
                                "QuotaKite · Could not switch. Check the session and approved accounts.",
                                "QuotaKite · 未能切换，请检查会话和已授权的账户。"
                            )
                        );
                    }
                };
                if !point.valid(&current, home, self.dir.platform) {
                    cancel();
                    continue;
                }
                let Some(next) = self.choose(&current, point, request.as_deref(), &visited) else {
                    cancel();
                    continue;
                };
                let mut waiting = |child: &mut Running| -> io::Result<bool> {
                    if !self.approved(&current, &next, auto) {
                        return Ok(false);
                    }
                    if session.turn(home).as_ref() != Some(&turn) {
                        if turn.phase == Phase::Retrying {
                            handled = None;
                        }
                        return Ok(false);
                    }
                    Ok(self.dir.requested(turn.token) == request
                        && point.valid(&current, home, self.dir.platform)
                        && child.status()?.is_none())
                };
                if !waiting(&mut child)? {
                    cancel();
                    continue;
                }
                let Ok(prepared) = self.prepare(&next, Some(point)) else {
                    if auto {
                        visited.insert(next.key(self.dir.platform));
                        handled = None;
                        poll = true;
                    }
                    cancel();
                    continue;
                };
                // Recheck identity, consent, request, process and turn after any
                // blocking credential lookup or fork, before stopping the CLI.
                if !waiting(&mut child)? || !prepared.valid() || !child.stop()? {
                    cancel();
                    continue;
                }
                let msg = if auto {
                    text(
                        self.lang,
                        "QuotaKite · Quota reached. Continuing with another account…",
                        "QuotaKite · 额度已用完，正在切换账户继续任务…",
                    )
                } else {
                    text(
                        self.lang,
                        "QuotaKite · Continuing with the selected account…",
                        "QuotaKite · 正在用所选账户继续任务…",
                    )
                };
                eprintln!("\x1b[?1049l\x1b[?25h\r\n{msg}");
                drop(live);
                drop(changes);
                current = next;
                session = prepared;
                continue 'launch;
            }
        }
    }
}

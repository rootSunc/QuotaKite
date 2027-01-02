//! Native hook markers and panel requests. Only opaque turn addresses and
//! account keys cross the public session directory.
use super::*;
use turn::{Phase, Point, Turn};

impl Turn {
    pub fn encode(&self, p: Platform) -> Value {
        let t = token(self.token, p);
        let point = &self.point;
        // Both native encoders use an integer literal for whole milliseconds.
        let error_at = self.model_error_at.map(|n| {
            if n.fract() == 0. && n.abs() < (1u64 << 53) as f64 {
                json!(n as i64)
            } else {
                json!(n)
            }
        });
        if p == Platform::Windows {
            return json!({"Token":t,"Point":{"Id":point.id,"Path":point.path,"ExplicitLimit":point.explicit,"Model":point.model},
                "Phase":self.phase as u8,"TurnId":self.turn_id,"ModelErrorAt":error_at});
        }
        let mut v = json!({"token":t,"point":{"id":point.id,"path":point.path,"explicitLimit":point.explicit},
            "phase":(["working","retrying","ready","limited"][self.phase as usize])});
        if let Some(x) = &point.model {
            v["point"]["model"] = json!(x)
        }
        if let Some(x) = &self.turn_id {
            v["turnID"] = json!(x)
        }
        if let Some(x) = error_at {
            v["modelErrorAt"] = json!(x)
        }
        v
    }
    pub fn decode(p: Platform, v: &Value) -> Option<Self> {
        let mac = p == Platform::Mac;
        let (token, point, phase, id, at) = if mac {
            let phase = match v["phase"].as_str()? {
                "working" => 0,
                "retrying" => 1,
                "ready" => 2,
                "limited" => 3,
                _ => return None,
            };
            (
                &v["token"],
                &v["point"],
                phase,
                &v["turnID"],
                &v["modelErrorAt"],
            )
        } else {
            (
                &v["Token"],
                &v["Point"],
                v["Phase"].as_u64()?,
                &v["TurnId"],
                &v["ModelErrorAt"],
            )
        };
        let [i, path, explicit, model] = if mac {
            ["id", "path", "explicitLimit", "model"]
        } else {
            ["Id", "Path", "ExplicitLimit", "Model"]
        };
        Some(Self {
            token: Uuid::parse_str(token.as_str()?).ok()?,
            point: Point {
                id: point[i].as_str()?.into(),
                path: point[path].as_str()?.into(),
                explicit: point[explicit].as_bool()?,
                model: point[model].as_str().map(str::to_owned),
            },
            phase: match phase {
                0 => Phase::Working,
                1 => Phase::Retrying,
                2 => Phase::Ready,
                3 => Phase::Limited,
                _ => return None,
            },
            turn_id: id.as_str().map(str::to_owned),
            model_error_at: at.as_f64(),
        })
    }
}
pub(crate) fn marker(folder: &Path) -> Option<Turn> {
    Turn::decode(Platform::NATIVE, &read(&folder.join("turn"))?)
}
pub fn hook(name: Option<&str>) -> io::Result<()> {
    use std::io::Read;
    let Some(dir) = std::env::var_os("QUOTAKITE_SESSION") else {
        return Ok(());
    };
    let Ok(cwd) = std::env::var("QUOTAKITE_CWD") else {
        return Ok(());
    };
    let name = if let Some(action) = name.and_then(|s| s.strip_prefix("cursor-")) {
        if std::env::var_os("QUOTAKITE_CURSOR_SESSION").as_ref() != Some(&dir) {
            return Ok(());
        }
        Some(action)
    } else {
        name
    };
    let folder = PathBuf::from(dir);
    if !folder.is_absolute() || !folder.is_dir() {
        return Ok(());
    }
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes)?;
    let v = match serde_json::from_slice::<Value>(
        bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
    ) {
        Ok(v) if v.is_object() => v,
        _ if Platform::NATIVE == Platform::Mac => return Ok(()),
        _ => Value::Null,
    };
    // Copilot can issue sessionStart concurrently with the first prompt.
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(".turn.lock"))?;
    lock.lock()?;
    let old = marker(&folder);
    let next = Turn::hook(Platform::NATIVE, name, &v, &cwd, old.clone());
    if next == old {
        return Ok(());
    }
    let path = folder.join("turn");
    if let Some(t) = next {
        write(
            &path,
            &serde_json::to_vec(&t.encode(Platform::NATIVE))?,
            true,
        )
    } else {
        fs::remove_file(path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub token: Uuid,
    pub provider: Provider,
    pub source: String,
    pub project: String,
    pub pid: u32,
    pub busy: bool,
}
impl Session {
    pub fn encode(&self, p: Platform) -> Value {
        let id = token(self.token, p);
        let provider = self.provider.id(p);
        if p == Platform::Mac {
            json!({"token":id,"provider":provider,"source":self.source,"project":self.project,"pid":self.pid,"busy":self.busy})
        } else {
            json!({"Token":id,"Provider":provider,"Source":self.source,"Project":self.project,"Pid":self.pid,"Busy":self.busy})
        }
    }
    fn decode(p: Platform, v: &Value) -> Option<Self> {
        let [id, provider, source, project, pid, busy] = if p == Platform::Mac {
            ["token", "provider", "source", "project", "pid", "busy"]
        } else {
            ["Token", "Provider", "Source", "Project", "Pid", "Busy"]
        };
        let pid = u32::try_from(v[pid].as_u64()?).ok()?;
        if pid == 0 || pid > i32::MAX as u32 {
            return None;
        }
        Some(Self {
            token: Uuid::parse_str(v[id].as_str()?).ok()?,
            provider: Provider::parse(p, v[provider].as_str()?)?,
            source: v[source].as_str()?.into(),
            project: v[project].as_str()?.into(),
            pid,
            busy: v[busy].as_bool()?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub session: Session,
    pub destination: String,
    pub cancel: bool,
}
impl Choice {
    pub fn label(&self, language: Language) -> String {
        let title = if self.cancel {
            text(language, "Cancel", "取消接续")
        } else if self.session.busy {
            text(language, "After turn", "本轮后接续")
        } else {
            text(language, "Continue", "接续")
        };
        format!(
            "{} · PID {} · {title}",
            self.session.project, self.session.pid
        )
    }
}
#[derive(Clone)]
pub struct Directory {
    pub root: PathBuf,
    pub platform: Platform,
}
impl Directory {
    pub fn new(store: &qk_core::store::Store) -> Self {
        Self {
            root: store.support.join("terminal-sessions"),
            platform: store.platform(),
        }
    }
    fn path(&self, id: Uuid, ext: &str) -> PathBuf {
        self.root.join(token(id, self.platform)).with_extension(ext)
    }
    pub fn publish(&self, s: &Session) -> io::Result<()> {
        write(
            &self.path(s.token, "json"),
            &serde_json::to_vec(&s.encode(self.platform))?,
            true,
        )
    }
    pub fn requested(&self, id: Uuid) -> Option<String> {
        let raw = fs::read_to_string(self.path(id, "request")).ok()?;
        if self.platform == Platform::Mac {
            Some(raw)
        } else {
            serde_json::from_str(&raw).ok()
        }
    }
    pub fn cancel(&self, id: Uuid) {
        let _ = fs::remove_file(self.path(id, "request"));
    }
    pub fn remove(&self, id: Uuid) {
        let _ = fs::remove_file(self.path(id, "json"));
        self.cancel(id)
    }
    fn sessions(&self) -> Vec<Session> {
        let mut files: Vec<_> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s == "json"))
            .collect();
        files.sort();
        files
            .into_iter()
            .filter_map(|file| {
                let s = Session::decode(self.platform, &read(&file)?)?;
                if self.path(s.token, "json") != file {
                    return None;
                }
                if !alive(s.pid) {
                    self.remove(s.token);
                    return None;
                }
                Some(s)
            })
            .collect()
    }
    pub fn cancel_involving(&self, key: &str) {
        for s in self.sessions() {
            if s.source == key || self.requested(s.token).as_deref() == Some(key) {
                self.cancel(s.token)
            }
        }
    }
    pub fn options(&self, settings: &Settings, accounts: &[Account]) -> Vec<Choice> {
        let mut choices = vec![];
        if settings.terminal_accounts.len() < 2 {
            return choices;
        }
        // Preserve discovery order for manual choices. Custom priority only
        // governs automatic recovery.
        let mut seen = std::collections::BTreeSet::new();
        let allowed: Vec<_> = accounts
            .iter()
            .filter(|a| a.is_terminal())
            .map(|a| (a, a.key(self.platform)))
            .filter(|(_, key)| {
                settings.terminal_accounts.contains(key)
                    && (self.platform == Platform::Mac || seen.insert(key.clone()))
            })
            .collect();
        if allowed.len() < 2 {
            return choices;
        }
        for s in self.sessions() {
            let Some((source, _)) = allowed
                .iter()
                .find(|(a, key)| a.provider == s.provider && *key == s.source)
            else {
                continue;
            };
            let pending = self.requested(s.token);
            for (target, key) in &allowed {
                if pending.as_ref().is_none_or(|v| v == key) && source.can_continue(target) {
                    choices.push(Choice {
                        session: s.clone(),
                        destination: key.clone(),
                        cancel: pending.is_some(),
                    })
                }
            }
        }
        choices
    }
    pub fn perform(&self, option: &Choice) -> bool {
        let s = &option.session;
        let id = s.token;
        let Some(live) =
            read(&self.path(id, "json")).and_then(|v| Session::decode(self.platform, &v))
        else {
            return false;
        };
        if live.token != id
            || live.source != s.source
            || live.pid != s.pid
            || live.provider != s.provider
        {
            return false;
        }
        let key = &option.destination;
        if option.cancel {
            if self.requested(id).as_ref() != Some(key) {
                return false;
            }
            self.cancel(id);
            return self.requested(id).is_none();
        }
        let data = if self.platform == Platform::Mac {
            key.clone()
        } else {
            json!(key).to_string()
        };
        if write(&self.path(id, "request"), data.as_bytes(), false).is_err() {
            return false;
        }
        if !self.path(id, "json").exists() {
            self.cancel(id);
            return false;
        }
        self.requested(id).as_ref() == Some(key)
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // Signal zero tests liveness without affecting the process.
    unsafe {
        libc::kill(pid as i32, 0) == 0
            || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
}
#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::{Foundation::*, System::Threading::*};
    // Access denied gives no evidence that a session has ended.
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        let running = WaitForSingleObject(h, 0) != WAIT_OBJECT_0;
        CloseHandle(h);
        running
    }
}

pub(crate) struct Publisher<'a> {
    pub dir: &'a Directory,
    session: Option<Session>,
}
impl<'a> Publisher<'a> {
    pub fn new(dir: &'a Directory) -> Self {
        Self { dir, session: None }
    }
    pub fn update(&mut self, turn: Option<&Turn>, a: &Account, cwd: &Path) {
        if let Some(s) = &self.session
            && Some(s.token) != turn.map(|t| t.token)
        {
            self.dir.remove(s.token);
            self.session = None;
        }
        if let Some(t) = turn {
            let s = Session {
                token: t.token,
                provider: a.provider,
                source: a.key(self.dir.platform),
                project: cwd
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
                pid: std::process::id(),
                busy: t.busy(),
            };
            if self.session.as_ref() != Some(&s) && self.dir.publish(&s).is_ok() {
                self.session = Some(s)
            }
        }
    }
}
impl Drop for Publisher<'_> {
    fn drop(&mut self) {
        if let Some(s) = &self.session {
            self.dir.remove(s.token)
        }
    }
}

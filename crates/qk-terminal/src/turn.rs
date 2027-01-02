//! Only the private turn marker contains a checkpoint. Events from unrelated
//! threads or generations must never release the active turn.
use super::*;
use Phase::*;
use std::io::{Read, Seek, SeekFrom};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub id: String,
    pub path: String,
    pub explicit: bool,
    pub model: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Working,
    Retrying,
    Ready,
    Limited,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub token: Uuid,
    pub point: Point,
    pub phase: Phase,
    pub turn_id: Option<String>,
    pub model_error_at: Option<f64>,
}

fn uuid(s: &str) -> bool {
    s.len() == 36 && Uuid::parse_str(s).is_ok()
}
fn open_id(s: &str) -> bool {
    s.strip_prefix("ses_").is_some_and(|id| {
        (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}
fn resolved(s: &str) -> PathBuf {
    fs::canonicalize(s).unwrap_or_else(|_| PathBuf::from(s))
}
pub(crate) fn same(p: Platform, a: &str, b: &str) -> bool {
    if p == Platform::Mac {
        return resolved(a) == resolved(b);
    }
    fn normal(s: &str) -> String {
        let text = s.replace('/', r"\").to_lowercase();
        if let Some(s) = text.strip_prefix(r"\\?\unc\") {
            format!(r"\\{s}")
        } else {
            text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
        }
    }
    normal(a) == normal(b)
}
#[test]
fn windows_paths_accept_mixed_separators_without_matching_siblings() {
    let win = Platform::Windows;
    assert!(same(
        win,
        r"\\?\C:\Work/.claude/projects",
        r"c:\work\.claude\projects"
    ));
    assert!(same(
        win,
        r"\\?\UNC\Server\Share/work",
        r"\\server\share\work"
    ));
    assert!(!same(win, r"C:\Work/project", r"C:\Work\project2"));
}

impl Point {
    pub fn new(id: &str, path: &str) -> Self {
        Self {
            id: id.to_owned(),
            path: path.to_owned(),
            explicit: false,
            model: None,
        }
    }
    pub fn valid(&self, a: &Account, home: &Path, p: Platform) -> bool {
        use Provider::*;
        if a.provider.uses_open_code() {
            return self.path.is_empty() && open_id(&self.id);
        }
        if !uuid(&self.id) {
            return false;
        }
        if matches!(a.provider, Cursor | Copilot) {
            return self.path.is_empty();
        }
        let path = Path::new(&self.path);
        if !path.is_absolute() || !path.is_file() {
            return false;
        }
        let Some(file) = path.canonicalize().ok() else {
            return false;
        };
        let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        let home = a
            .home
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| match a.provider {
                Claude => home.join(".claude"),
                Codex => home.join(".codex"),
                _ => home.to_owned(),
            });
        let Some(root) = home.canonicalize().ok() else {
            return false;
        };
        let folder = match a.provider {
            Claude if name == format!("{}.jsonl", self.id) => home.join("projects"),
            Codex if name.ends_with(&format!("-{}.jsonl", self.id)) => home.join("sessions"),
            Antigravity if matches!(name, "transcript.jsonl" | "transcript_full.jsonl") => {
                if !["antigravity-cli", "antigravity"].iter().any(|d| {
                    let logs = root
                        .join(".gemini")
                        .join(d)
                        .join("brain")
                        .join(&self.id)
                        .join(".system_generated")
                        .join("logs");
                    file.parent() == Some(&logs)
                }) {
                    return false;
                }
                home
            }
            _ => return false,
        };
        let Ok(real) = folder.canonicalize() else {
            return false;
        };
        if !real.starts_with(&root)
            || !file.starts_with(&real)
            || (a.provider != Antigravity && real == root)
        {
            return false;
        }
        if p == Platform::Windows {
            for part in path.ancestors() {
                if part.symlink_metadata().map_or(true, |m| link(&m)) {
                    return false;
                }
                if same(p, &part.to_string_lossy(), &folder.to_string_lossy()) {
                    return true;
                }
            }
            return false;
        }
        true
    }
}
fn number(p: Platform, v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| {
            if p == Platform::Mac {
                v.as_bool()
                    .map(|b| u8::from(b) as f64)
                    .or_else(|| v.as_str()?.parse().ok())
            } else {
                v.as_str()?.trim().parse().ok()
            }
        })
        .filter(|n| n.is_finite())
}
fn present(p: Platform, v: &Value, key: &str) -> bool {
    v.get(key)
        .is_some_and(|x| p == Platform::Mac || !x.is_null())
}
fn yes(p: Platform, v: &Value) -> bool {
    v == true || p == Platform::Mac && v.as_f64() == Some(1.)
}
impl Turn {
    pub fn new(point: Point, phase: Phase) -> Self {
        Self {
            token: Uuid::new_v4(),
            point,
            phase,
            turn_id: None,
            model_error_at: None,
        }
    }
    pub fn busy(&self) -> bool {
        matches!(self.phase, Working | Retrying)
    }
    pub fn hook(
        p: Platform,
        name: Option<&str>,
        v: &Value,
        cwd: &str,
        old: Option<Self>,
    ) -> Option<Self> {
        let here = v["cwd"].as_str().is_some_and(|dir| same(p, dir, cwd));
        let Some(name) = name else {
            if present(p, v, "agent_id") {
                return old;
            }
            let event = v["hook_event_name"].as_str()?;
            if !here
                || !matches!(
                    event,
                    "UserPromptSubmit" | "Stop" | "StopFailure" | "Interrupt"
                )
            {
                return None;
            }
            let mut point = Point::new(v["session_id"].as_str()?, v["transcript_path"].as_str()?);
            if event == "UserPromptSubmit" {
                return Some(Self::new(point, Working));
            }
            if old
                .as_ref()
                .is_some_and(|t| t.point.id != point.id || t.point.path != point.path)
            {
                return old;
            }
            let limited = event == "StopFailure" && v["error"] == "rate_limit";
            if limited {
                let message = format!(
                    "{} {}",
                    v["error_details"].as_str().unwrap_or_default(),
                    v["last_assistant_message"].as_str().unwrap_or_default()
                )
                .to_lowercase();
                point.explicit = [
                    "usage limit reached",
                    "hit your limit",
                    "hit your usage limit",
                    "hit your session limit",
                    "weekly limit reached",
                    "session limit reached",
                ]
                .iter()
                .any(|s| message.contains(s));
            }
            let mut t = Self::new(point, if limited { Limited } else { Ready });
            if let Some(prev) = old {
                t.token = prev.token
            }
            return Some(t);
        };
        if name == "sessionStart"
            && let Some(id) = v["sessionId"].as_str()
            && old.as_ref().is_none_or(|t| t.point.id == id)
        {
            return old;
        }
        if ["parentAgentId", "parent_id", "subagent_id"]
            .iter()
            .any(|k| v[*k].is_string())
        {
            return old;
        }
        if !here
            && !v["workspace_roots"].as_array().is_some_and(|roots| {
                (p == Platform::Windows || roots.iter().all(Value::is_string))
                    && roots
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|s| same(p, s, cwd))
            })
        {
            return None;
        }
        if name == "agy" {
            let id = v["conversation_id"].as_str()?;
            let path = v["transcript_path"].as_str()?;
            let status = v["agent_state"].as_str()?;
            let pending = number(p, &v["pending_input_count"]).unwrap_or_default();
            if !uuid(id)
                || path.is_empty()
                || !matches!(
                    status,
                    "working" | "tool_use" | "reviewing" | "idle" | "error"
                )
                || pending > 0.
                || p == Platform::Mac && pending != 0.
            {
                return None;
            }
            let busy = !matches!(status, "idle" | "error")
                || yes(p, &v["tool_confirmation_pending"])
                || number(p, &v["task_count"]).is_some_and(|n| n > 0.)
                || v["subagents"].as_array().is_some_and(|list| {
                    (p == Platform::Windows || list.iter().all(Value::is_object))
                        && list.iter().any(|s| s["status"] == "running")
                });
            let mut point = Point::new(id, path);
            point.model = v["model"]["id"]
                .as_str()
                .filter(|s| Reading::model_group(s).is_some())
                .map(str::to_owned);
            let mut t = Self::new(point, if busy { Working } else { Ready });
            if let Some(prev) = old
                && prev.point == t.point
                && (!busy || prev.phase == Working)
            {
                t.token = prev.token;
                if !busy
                    && status == "error"
                    && t.point.model.is_some()
                    && matches!(prev.phase, Working | Limited)
                {
                    t.phase = Limited
                }
            }
            return Some(t);
        }
        let id = match name {
            "beforeSubmitPrompt" | "stop" => v["conversation_id"].as_str().filter(|s| uuid(s)),
            "userPromptSubmitted" | "agentStop" | "errorOccurred" => {
                v["sessionId"].as_str().filter(|s| uuid(s))
            }
            "openCodePrompt" | "openCodeIdle" | "openCodeRetry" | "openCodeBusy" => {
                v["sessionID"].as_str().filter(|s| open_id(s))
            }
            _ => None,
        }?;
        let generation = v["generation_id"].as_str();
        if matches!(
            name,
            "beforeSubmitPrompt" | "userPromptSubmitted" | "openCodePrompt"
        ) {
            let mut t = Self::new(Point::new(id, ""), Working);
            t.turn_id = generation.map(str::to_owned);
            return Some(t);
        }
        let mut t = old?;
        if t.point.id != id
            || !t.busy()
            || t.turn_id
                .as_deref()
                .zip(generation)
                .is_some_and(|(a, b)| a != b)
        {
            return Some(t);
        }
        if name == "errorOccurred" {
            if v["errorContext"] == "model_call"
                && let Some(at) = number(p, &v["timestamp"]).filter(|n| *n > 0.)
            {
                t.model_error_at = Some(at)
            }
            return Some(t);
        }
        t.model_error_at = None;
        t.point.explicit = name == "openCodeIdle" && v["failure"] == "quota";
        t.phase = match name {
            "stop" if v["status"] == "error" => Limited,
            "openCodeRetry" => Retrying,
            "openCodeBusy" => Working,
            "openCodeIdle" if t.point.explicit || v["failure"] == "check" => Limited,
            _ => Ready,
        };
        Some(t)
    }
    pub fn codex(v: &Value, root: &Point, old: Option<Self>) -> Option<Self> {
        let params = &v["params"];
        if params["threadId"] != root.id {
            return old;
        }
        let t = &params["turn"];
        let id = t["id"].as_str();
        let prev = old.as_ref();
        match v["method"].as_str() {
            Some("thread/status/changed")
                if params["status"]["type"] == "active"
                    && !prev.is_some_and(|t| t.phase == Working) =>
            {
                Some(Self::new(root.clone(), Working))
            }
            Some("turn/started") => {
                if id.is_some() && prev.and_then(|t| t.turn_id.as_deref()) == id {
                    return old;
                }
                let mut next = Self::new(root.clone(), Working);
                next.turn_id = id.map(str::to_owned);
                if let Some(t) = prev
                    && t.phase == Working
                    && t.turn_id.is_none()
                {
                    next.token = t.token
                }
                Some(next)
            }
            Some("turn/completed")
                if matches!(
                    t["status"].as_str(),
                    Some("completed" | "interrupted" | "failed")
                ) =>
            {
                if prev.is_some_and(|t| {
                    t.turn_id.is_some() && (t.turn_id.as_deref() != id || t.phase != Working)
                }) {
                    return old;
                }
                let fail =
                    t["status"] == "failed" && t["error"]["codexErrorInfo"] == "usageLimitExceeded";
                let mut next = Self::new(root.clone(), if fail { Limited } else { Ready });
                if let Some(t) = prev {
                    next.token = t.token
                }
                next.turn_id = id.map(str::to_owned);
                Some(next)
            }
            _ => old,
        }
    }

    pub fn completion(mut self, p: Platform, tail: &[u8]) -> Self {
        let Some(at) = self.model_error_at else {
            return self;
        };
        for line in tail.split(|b| *b == b'\n').rev().filter(|l| !l.is_empty()) {
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                return self;
            };
            if matches!(
                v["type"].as_str(),
                Some("hook.start" | "hook.end" | "session.usage_checkpoint")
            ) {
                continue;
            }
            let d = &v["data"];
            if v["type"] != "session.error"
                || present(p, &v, "agentId")
                || present(p, d, "parentToolCallId")
                || yes(p, &d["eligibleForAutoSwitch"])
            {
                return self;
            }
            let Some(stamp) = v["timestamp"].as_str() else {
                return self;
            };
            let Ok(date) = chrono::DateTime::parse_from_rfc3339(stamp) else {
                return self;
            };
            let millis = if p == Platform::Mac {
                if !stamp.contains('.') {
                    return self;
                }
                (date.timestamp_micros() as f64 / 1000.).round()
            } else {
                date.timestamp_millis() as f64
            };
            if millis < at {
                return self;
            }
            let Some(kind) = d["errorType"].as_str() else {
                return self;
            };
            let code = d["errorCode"]
                .as_str()
                .or_else(|| d["providerErrorCode"].as_str());
            let explicit = matches!(code, Some("quota_exceeded" | "session_quota_exceeded"));
            let limited = kind == "quota" && (explicit || code.is_none())
                || kind == "query" && explicit && number(p, &d["statusCode"]) == Some(402.);
            self.phase = if limited { Limited } else { Ready };
            self.point.explicit = limited && explicit;
            self.model_error_at = None;
            self.turn_id = None;
            break;
        }
        self
    }
    pub(crate) fn log(&self, home: &Path) -> Option<PathBuf> {
        (self.phase == Working && self.model_error_at.is_some() && uuid(&self.point.id)).then(
            || {
                home.join(".copilot/session-state")
                    .join(&self.point.id)
                    .join("events.jsonl")
            },
        )
    }
    pub(crate) fn check(self, home: &Path) -> Self {
        let tail = || -> io::Result<Vec<u8>> {
            let mut f = fs::File::open(self.log(home).ok_or_else(invalid)?)?;
            let size = f.metadata()?.len();
            f.seek(SeekFrom::Start(size.saturating_sub(65536)))?;
            let mut bytes = Vec::new();
            f.take(65536).read_to_end(&mut bytes)?;
            Ok(bytes)
        };
        match tail() {
            Ok(bytes) => self.completion(Platform::NATIVE, &bytes),
            Err(_) => self,
        }
    }
}

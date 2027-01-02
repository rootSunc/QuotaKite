//! Shared quota rules. Callers supply the clock and the native storage convention.
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Time = DateTime<Utc>;
pub type Cache = BTreeMap<String, Reading>;
pub(crate) type Extra = BTreeMap<String, serde_json::Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
}

impl Platform {
    pub const NATIVE: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Mac
    };
}

macro_rules! providers {
    ($($provider:ident => ($mac:literal, $name:literal)),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum Provider { $(#[serde(alias=$mac)] $provider),+ }

        impl Provider {
            pub const ALL: &'static [Self] = &[$(Self::$provider),+];
            pub fn id(self, platform: Platform) -> &'static str {
                match (self,platform) {
                    $((Self::$provider,Platform::Mac) => $mac,
                      (Self::$provider,Platform::Windows) => stringify!($provider)),+
                }
            }
            pub fn name(self) -> &'static str {
                match self { $(Self::$provider => $name),+ }
            }
        }
    };
}

providers! {
    Claude => ("claude", "Claude"),
    Codex => ("codex", "Codex"),
    Cursor => ("cursor", "Grok / Cursor"),
    Antigravity => ("antigravity", "Antigravity"),
    Copilot => ("copilot", "Copilot"),
    Windsurf => ("windsurf", "Windsurf"),
    Kiro => ("kiro", "Kiro"),
    Amp => ("amp", "Amp"),
    Grok => ("grok", "Grok CLI"),
    Kimi => ("kimi", "Kimi Code"),
    WorkBuddy => ("workBuddy", "WorkBuddy"),
    GLM => ("glm", "GLM"),
    OpenCodeGo => ("openCodeGo", "OpenCode Go"),
}

impl Provider {
    pub fn parse(platform: Platform, id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|p| p.id(platform) == id)
    }
    pub fn uses_home(self) -> bool {
        matches!(self, Self::Claude | Self::Codex | Self::Antigravity)
    }
    pub fn uses_open_code(self) -> bool {
        matches!(self, Self::Kimi | Self::GLM | Self::OpenCodeGo)
    }
    pub fn terminal(self) -> bool {
        self.uses_home() || self.uses_open_code() || matches!(self, Self::Cursor | Self::Copilot)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub provider: Provider,
    pub id: String,
    pub label: String,
    pub home: Option<String>,
    pub current: bool,
    pub desktop: bool,
}

impl Account {
    pub fn key(&self, platform: Platform) -> String {
        format!("{}:{}", self.provider.id(platform), self.id)
    }
    fn host(&self) -> Option<&str> {
        self.id.split('@').filter(|part| !part.is_empty()).nth(1)
    }
    pub fn is_terminal(&self) -> bool {
        !self.desktop
            && self.provider.terminal()
            && if self.provider.uses_open_code() {
                self.id.starts_with("key-")
                    && (self.provider != Provider::GLM
                        || matches!(self.host(), Some("api.z.ai" | "open.bigmodel.cn")))
            } else {
                self.provider.uses_home() || self.home.is_none()
            }
    }
    pub fn can_continue(&self, other: &Self) -> bool {
        self.provider == other.provider
            && self.id != other.id
            && self.is_terminal()
            && other.is_terminal()
            && (!self.provider.uses_home() || self.home != other.home)
            && (self.provider != Provider::GLM || self.host() == other.host())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    FiveHour,
    Daily,
    Weekly,
    Monthly,
    Other,
}

impl Kind {
    pub fn from_seconds(seconds: f64) -> Self {
        if seconds <= 0.0 {
            Self::Other
        } else if seconds <= 21600.0 {
            Self::FiveHour
        } else if seconds <= 129600.0 {
            Self::Daily
        } else if seconds <= 691200.0 {
            Self::Weekly
        } else {
            Self::Monthly
        }
    }
    // Nominal length and the interval in which unused quota is about to reset.
    fn hours(self) -> (i64, i64) {
        match self {
            Self::FiveHour => (5, 1),
            Self::Daily => (24, 4),
            Self::Weekly => (168, 24),
            _ => (720, 72),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub kind: Kind,
    pub group: Option<String>,
    pub used: Option<f64>,
    pub resets_at: Option<Time>,
    pub credits: Option<f64>,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Normal,
    High,
    Critical,
}

impl Window {
    pub fn new(kind: Kind, used: Option<f64>, resets_at: Option<Time>) -> Self {
        Self {
            kind,
            used,
            resets_at,
            group: None,
            credits: None,
            extra: Extra::new(),
        }
    }
    pub fn expired(&self, now: Time) -> bool {
        self.resets_at.is_some_and(|t| t <= now)
    }
    pub fn current(&self, now: Time) -> Option<f64> {
        self.used.map(|u| if self.expired(now) { 0.0 } else { u })
    }
    pub fn idle(&self, now: Time) -> bool {
        self.current(now).is_some_and(|u| u.round() <= 0.0)
    }
    pub fn level(&self, now: Time) -> Level {
        let used = self.current(now).unwrap_or_default();
        if used >= 95.0 {
            Level::Critical
        } else if used >= 80.0 {
            Level::High
        } else {
            Level::Normal
        }
    }
    pub fn ending(&self, now: Time) -> bool {
        self.used.is_some_and(|u| u < 99.5)
            && self
                .resets_at
                .is_some_and(|t| t > now && t - now <= TimeDelta::hours(self.kind.hours().1))
    }
    pub fn not_started(&self, now: Time) -> bool {
        self.idle(now)
            && self.resets_at.is_none_or(|t| {
                t - now >= TimeDelta::seconds(self.kind.hours().0 * 3600 * 98 / 100)
            })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub windows: Vec<Window>,
    pub at: Time,
    pub plan: Option<String>,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

impl Reading {
    pub fn new(windows: Vec<Window>, at: Time) -> Self {
        Self {
            windows,
            at,
            plan: None,
            extra: Extra::new(),
        }
    }

    pub fn model_group(model: &str) -> Option<&'static str> {
        if model.len() > 128
            || !model
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return None;
        }
        let id = model.to_ascii_lowercase();
        if id.starts_with("gemini-") {
            Some("Gemini")
        } else if id.starts_with("gpt-") || id.starts_with("claude-") {
            Some("Claude/GPT")
        } else {
            None
        }
    }

    pub fn handoff_usage(&self, now: Time, provider: Provider, model: Option<&str>) -> Option<f64> {
        if !(TimeDelta::zero()..=TimeDelta::minutes(15)).contains(&(now - self.at)) {
            return None;
        }
        let group = if provider == Provider::Antigravity {
            Some(Self::model_group(model?)?)
        } else {
            None
        };
        let valid = self.windows.iter().filter(|w| !w.expired(now));
        if provider == Provider::Copilot {
            let mut probe = valid.clone();
            if probe
                .next()
                .is_some_and(|w| w.kind == Kind::Monthly && w.used.is_none())
                && probe.next().is_none()
            {
                return Some(0.0);
            }
        }
        valid
            .filter(|w| group.is_none() || w.group.as_deref() == group)
            .filter(|w| provider != Provider::GLM || w.group.as_deref() != Some("MCP"))
            .filter_map(|w| w.used)
            .filter(|u| (0.0..=100.0).contains(u))
            .reduce(f64::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    MissingTool(&'static str),
    SignedOut,
    QueryFailed,
    Timeout,
    BadFormat,
    Offline,
    Limited,
    TooFrequent,
    NoCopilot,
    NoPlan,
    Renew(&'static str),
    Status(u16),
    TokensOnly,
    Failed,
}

#[derive(Debug)]
pub struct Row<'a> {
    pub account: &'a Account,
    pub name: &'a str,
    pub active: bool,
    pub included: bool,
    pub stale: bool,
    pub error: Option<Failure>,
    pub reading: Option<&'a Reading>,
}

impl<'a> Row<'a> {
    pub fn windows(&self) -> &'a [Window] {
        self.reading.map_or(&[], |r| &r.windows)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Refresh,
    Failed,
}

#[derive(Default, Debug)]
pub struct Summary<'a> {
    pub headline: Option<(&'a Window, f64)>,
    pub high: Vec<&'a Window>,
    pub ending: Vec<&'a Window>,
    pub idle: Vec<&'a Window>,
    pub problem: Option<Problem>,
}

fn highest<'a>(windows: impl Iterator<Item = &'a Window>, now: Time) -> Option<(&'a Window, f64)> {
    windows
        .filter_map(|w| Some((w, w.current(now)?)))
        .reduce(|a, b| if b.1 > a.1 { b } else { a })
}

impl<'a> Summary<'a> {
    pub fn new(rows: &[Row<'a>], platform: Platform, now: Time) -> Self {
        let windows = || rows.iter().flat_map(Row::windows);
        let headline = highest(
            rows.iter().filter(|r| r.included).flat_map(Row::windows),
            now,
        )
        .or_else(|| highest(windows(), now));
        let mut result = Self {
            headline,
            ..Self::default()
        };
        for w in windows() {
            // Swift compares window values. The Windows UI excludes only the selected object.
            let selected = headline.is_some_and(|(h, _)| match platform {
                Platform::Mac => h == w,
                Platform::Windows => std::ptr::eq(h, w),
            });
            if !selected && w.level(now) != Level::Normal {
                result.high.push(w);
            }
            if w.ending(now) {
                result.ending.push(w);
            }
            if w.idle(now) {
                result.idle.push(w);
            }
        }
        result.ending.sort_by_key(|w| w.resets_at);
        result.problem = if rows.iter().any(|r| r.stale) || windows().any(|w| w.expired(now)) {
            Some(Problem::Refresh)
        } else if rows
            .iter()
            .any(|r| r.error.is_some_and(|e| e != Failure::TokensOnly))
        {
            Some(Problem::Failed)
        } else {
            None
        };
        result
    }
}

#[derive(Debug, Default)]
pub struct Status {
    pub top: Option<(Provider, i32)>,
    pub visible: Vec<(Provider, i32)>,
}

impl Status {
    pub fn new(rows: &[Row<'_>], now: Time) -> Self {
        let mut bars = BTreeMap::<Provider, i32>::new();
        let mut top = None;
        let mut best = -1.0;
        for row in rows.iter().filter(|r| r.included) {
            for w in row.windows() {
                let Some(u) = w.current(now) else { continue };
                let rounded = u.round() as i32;
                let provider = row.account.provider;
                let bar = bars.entry(provider).or_insert(rounded);
                *bar = (*bar).max(rounded);
                if !w.expired(now) && u > best {
                    best = u;
                    top = Some((provider, rounded));
                }
            }
        }
        let mut visible: Vec<_> = bars.into_iter().collect();
        visible.sort_by_key(|b| std::cmp::Reverse(b.1));
        visible.truncate(4);
        visible.sort_by_key(|b| b.0);
        Self { top, visible }
    }
}

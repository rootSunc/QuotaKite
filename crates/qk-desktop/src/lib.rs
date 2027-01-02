//! Shared presentation and interaction for the two native desktop hosts.
mod actions;
mod format;
mod layout;
mod preferences;
mod quota;
mod runtime;
mod setup;
pub mod update;
mod usage;
pub use actions::*;
use chrono::{Days, Local, TimeDelta, Utc};
pub use format::{countdown, short};
pub use layout::*;
use qk_core::history::Stats;
pub use qk_core::model::*;
use qk_core::scheduler::Scheduler;
pub use qk_core::settings::{Language, Settings};
use qk_core::tokens::Tokens;
pub use qk_terminal::live::Choice;
pub use runtime::*;
use std::collections::{BTreeMap, BTreeSet};

pub const TERMINAL: [Provider; 8] = {
    use Provider::*;
    [
        Claude,
        Codex,
        Cursor,
        Copilot,
        Antigravity,
        OpenCodeGo,
        Kimi,
        GLM,
    ]
};

#[derive(Default, Clone)]
pub struct Integration {
    pub login: Option<bool>,
    pub shells: Vec<(&'static str, bool, bool)>,
    pub plugin: bool,
    pub busy: bool,
    pub cursor: bool,
}

pub struct Desktop {
    pub settings: Settings,
    pub accounts: Vec<Account>,
    pub cache: Cache,
    pub errors: BTreeMap<String, Failure>,
    pub loaded: bool,
    pub refreshing: bool,
    pub scanning: bool,
    pub updating: bool,
    pub usage: Stats,
    pub integrations: Integration,
    pub sessions: Vec<Choice>,
}

impl Desktop {
    pub fn new(settings: Settings, cache: Cache) -> Self {
        Self {
            settings,
            cache,
            accounts: vec![],
            errors: BTreeMap::new(),
            loaded: false,
            refreshing: false,
            scanning: false,
            updating: false,
            usage: Stats::default(),
            integrations: Integration::default(),
            sessions: vec![],
        }
    }
    pub fn platform(&self) -> Platform {
        self.settings.platform()
    }
    pub fn win(&self) -> bool {
        self.platform() == Platform::Windows
    }
    pub fn zh(&self) -> bool {
        self.settings.language == Language::Zh
    }
    pub fn l<'a>(&self, en: &'a str, zh: &'a str) -> &'a str {
        if self.zh() { zh } else { en }
    }
    pub fn key(&self, a: &Account) -> String {
        a.key(self.platform())
    }
    pub fn name<'a>(&'a self, a: &'a Account) -> &'a str {
        let name = self.settings.names.get(&self.key(a)).unwrap_or(&a.label);
        if name.is_empty() {
            self.l("Default account", "默认账户")
        } else {
            name
        }
    }
    pub fn rows(&self, now: Time) -> Vec<Row<'_>> {
        self.accounts
            .iter()
            .filter_map(|a| {
                let key = self.key(a);
                if self.settings.hidden.contains(&key) {
                    return None;
                }
                let reading = self.cache.get(&key);
                Some(Row {
                    account: a,
                    name: self.name(a),
                    active: self.settings.active(a),
                    included: self
                        .settings
                        .menu_bar
                        .get(&key)
                        .copied()
                        .unwrap_or_else(|| self.settings.monitors(a)),
                    stale: reading.is_some_and(|r| self.settings.stale(a, r, now)),
                    reading,
                    error: self.errors.get(&key).copied(),
                })
            })
            .collect()
    }
    pub fn demo(p: Platform, zh: bool, empty: bool, now: Time) -> Self {
        use Kind::*;
        use Provider::*;
        let mut d = Self::new(Settings::new(p), Cache::new());
        if zh {
            d.settings.language = Language::Zh;
        }
        d.loaded = true;
        let shells = if d.win() {
            ["PowerShell 7", "Windows PowerShell"]
        } else {
            ["Zsh", "Bash"]
        };
        d.integrations = Integration {
            login: Some(true),
            shells: vec![(shells[0], true, false), (shells[1], false, false)],
            ..Default::default()
        };
        if empty {
            return d;
        }
        let default = d.l("Default account", "默认账户");
        let mut add = |provider: Provider,
                       name: &str,
                       plan: &str,
                       current: bool,
                       minutes: i64,
                       windows: &[(Kind, f64, f64, &str)]| {
            let a = Account {
                provider,
                id: name.to_owned(),
                label: name.to_owned(),
                current,
                home: (!current).then(|| "/sample".to_owned()),
                desktop: false,
            };
            let key = d.key(&a);
            if windows.is_empty() {
                d.errors.insert(key, Failure::TokensOnly);
            } else {
                let mut r = Reading::new(
                    windows
                        .iter()
                        .map(|&(kind, n, h, g)| {
                            let mut w = Window::new(
                                kind,
                                Some(n),
                                Some(now + TimeDelta::seconds((3600. * h) as i64)),
                            );
                            w.group = (!g.is_empty()).then(|| g.to_owned());
                            w
                        })
                        .collect(),
                    now - TimeDelta::minutes(minutes),
                );
                r.plan = (!plan.is_empty()).then(|| plan.to_owned());
                d.cache.insert(key, r);
            }
            if provider == Claude {
                d.settings.allow_sharing(&a)
            }
            d.accounts.push(a);
        };
        add(
            Claude,
            "work@example.com",
            "Team",
            true,
            0,
            &[(FiveHour, 48., 2.4, ""), (Weekly, 65., 73., "")],
        );
        add(
            Claude,
            "me@example.com",
            "Pro",
            false,
            130,
            &[(FiveHour, 0., 5., ""), (Weekly, 33., 120., "")],
        );
        add(
            Codex,
            "me@example.com",
            "Pro",
            true,
            1,
            &[(FiveHour, 35., 0.7, ""), (Weekly, 85., 60., "")],
        );
        add(
            Cursor,
            "me@example.com",
            "Super",
            true,
            1,
            &[(Weekly, 70., 90., "")],
        );
        add(
            Antigravity,
            default,
            "",
            true,
            1,
            &[
                (FiveHour, 20., 3., "Gemini"),
                (Weekly, 96., 50., "Gemini"),
                (FiveHour, 0., 5., "Claude/GPT"),
                (Weekly, 0., 168., "Claude/GPT"),
            ],
        );
        add(
            Kimi,
            default,
            "",
            true,
            6,
            &[(FiveHour, 42., 1.6, ""), (Weekly, 58., 100., "")],
        );
        add(WorkBuddy, "WorkBuddy", "", true, 1, &[]);
        d.settings.update_switching(Claude, |r| r.enabled = true);
        d.settings.set_custom(Claude, true, &d.accounts);
        d.sessions.push(Choice {
            session: qk_terminal::live::Session {
                token: uuid::Uuid::nil(),
                provider: Claude,
                source: d.key(&d.accounts[0]),
                project: "Sample".into(),
                pid: 1234,
                busy: true,
            },
            destination: d.key(&d.accounts[1]),
            cancel: false,
        });
        let today = now.with_timezone(&Local).date_naive();
        for (provider, values) in [
            (
                Claude,
                &[
                    18., 24., 14., 9., 3., 11., 16., 12., 8., 5., 2., 7., 13., 10.,
                ][..],
            ),
            (Codex, &[7., 15., 12., 6., 0., 4., 9., 8., 3.]),
            (Cursor, &[2., 1., 3., 0., 0., 2.]),
            (Antigravity, &[4., 3., 8., 2., 5.]),
            (Kimi, &[3., 5., 2., 4., 1.]),
            (WorkBuddy, &[1.4, 0.8, 2.1, 0., 0.6, 1.2]),
        ] {
            for (back, &v) in values.iter().enumerate() {
                d.usage
                    .days
                    .entry(today - Days::new(back as u64))
                    .or_default()
                    .insert(
                        provider,
                        Tokens {
                            new: (v * 5e4) as u64,
                            cached: (v * 95e4) as u64,
                        },
                    );
            }
        }
        d
    }
}
pub fn now() -> Time {
    Utc::now()
}

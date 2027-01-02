//! Immutable presentation data for AppKit and Win32.
use crate::labels::{EN, Labels, ZH};
use crate::model::{Account, Level, Platform, Problem, Provider, Status, Summary, Time};
use crate::scheduler::Scheduler;
use crate::settings::Language;
use crate::store::Store;
use chrono::{Days, Local, Utc};
use std::io;
use std::path::Path;

pub struct Entry {
    pub provider: Provider,
    pub value: String,
    pub detail: String,
    pub level: Level,
}

impl Entry {
    pub fn title(&self, expanded: bool) -> String {
        format!(
            "{}  {}",
            if expanded { "▾" } else { "▸" },
            self.provider.name()
        )
    }

    pub fn icon(&self) -> &'static [u8] {
        self.provider.icon()
    }
}

impl Provider {
    pub fn icon(self) -> &'static [u8] {
        macro_rules! icon {
            ($id:literal) => {
                include_bytes!(concat!("../../../shared/ProviderIcons/", $id, ".png"))
            };
        }
        match self {
            Provider::Claude => icon!("claude"),
            Provider::Codex => icon!("openai"),
            Provider::Cursor => icon!("cursor"),
            Provider::Antigravity => icon!("antigravity"),
            Provider::Copilot => icon!("copilot"),
            Provider::Windsurf => icon!("windsurf"),
            Provider::Kiro => icon!("kiro"),
            Provider::Amp => icon!("amp"),
            Provider::Grok => icon!("grok"),
            Provider::Kimi => icon!("kimi"),
            Provider::WorkBuddy => icon!("workBuddy"),
            Provider::GLM => icon!("glm"),
            Provider::OpenCodeGo => icon!("openCodeGo"),
        }
    }
}

pub struct Panel {
    pub labels: Labels,
    pub rows: Vec<Entry>,
    pub bars: [u8; 14],
    pub status: Status,
    pub show_usage: bool,
}

fn percent(used: Option<f64>) -> String {
    used.map_or_else(|| "—".into(), |u| format!("{}%", u.round() as i32))
}

impl Panel {
    pub fn from_args() -> io::Result<Self> {
        let zh = std::env::args_os().any(|a| a == "--zh");
        let mut args = std::env::args_os().skip(1);
        let now = Utc::now();
        if args.any(|a| a == "--data-root") {
            let base = args
                .next()
                .ok_or_else(|| io::Error::other("Missing --data-root directory"))?;
            let store = Store::resolve(Path::new(&base), Platform::NATIVE)?;
            return Self::cached(&store, now, zh);
        }
        Ok(crate::demo::preview(
            now,
            zh,
            std::env::args_os().any(|a| a == "--empty"),
        ))
    }

    /// Cache files contain no CLI login state. Only saved choices and explicit
    /// menu overrides can mark a cached identity as selected.
    pub fn cached(store: &Store, now: Time, zh: bool) -> io::Result<Self> {
        let mut settings = store.settings()?;
        if zh {
            settings.language = Language::Zh;
        }
        let cache = store.cache()?;
        let accounts: Vec<_> = cache
            .keys()
            .filter_map(|key| {
                let (prefix, id) = key.split_once(':')?;
                let provider = Provider::parse(settings.platform(), prefix)?;
                let saved = settings
                    .keys
                    .iter()
                    .find(|k| k.provider == provider && k.login.id == id)
                    .map(|k| &k.login)
                    .or_else(|| {
                        settings
                            .cursor
                            .iter()
                            .find(|s| provider == Provider::Cursor && s.id == id)
                    });
                let label = saved.map_or_else(|| provider.name().to_owned(), |s| s.label.clone());
                Some(Account {
                    provider,
                    id: id.into(),
                    label,
                    current: false,
                    desktop: false,
                    home: None,
                })
            })
            .collect();
        let stats = store.read_history(settings.counts_tokens)?;
        let today = now.with_timezone(&Local).date_naive();
        let totals: [u64; 14] = std::array::from_fn(|i| {
            stats
                .total(today - Days::new(13 - i as u64), 1, None)
                .total()
        });
        let peak = totals.iter().copied().max().unwrap_or_default().max(1);
        let bars = totals.map(|n| {
            if n == 0 {
                0
            } else {
                (44.0 * n as f64 / peak as f64).round().max(1.) as u8
            }
        });
        let state = Scheduler::new(settings, cache).with_accounts(accounts);
        Ok(Self::snapshot(&state, now, bars))
    }

    pub fn snapshot(state: &Scheduler, now: Time, bars: [u8; 14]) -> Self {
        let labels = if state.settings.language == Language::Zh {
            ZH
        } else {
            EN
        };
        let all = state.rows(now);
        let status = Status::new(&all, now);
        let mut rows = vec![];
        for group in all.chunk_by(|a, b| a.account.provider == b.account.provider) {
            let summary = Summary::new(group, state.settings.platform(), now);
            let mut details = vec![];
            if let Some(problem) = summary.problem {
                details.push(
                    match problem {
                        Problem::Refresh => labels.refresh,
                        Problem::Failed => labels.failed,
                    }
                    .to_owned(),
                );
            }
            for row in group {
                let max = row
                    .windows()
                    .iter()
                    .filter_map(|w| w.current(now))
                    .reduce(f64::max);
                let value = if max.is_none() && !row.windows().is_empty() {
                    labels.unlimited.into()
                } else {
                    percent(max)
                };
                details.push(format!("{}   {value}", row.name));
            }
            rows.push(Entry {
                provider: group[0].account.provider,
                value: percent(summary.headline.map(|(_, u)| u)),
                detail: details.join("     ·     "),
                level: summary
                    .headline
                    .map_or(Level::Normal, |(w, _)| w.level(now)),
            });
        }
        Self {
            labels,
            rows,
            bars,
            status,
            show_usage: state.settings.counts_tokens,
        }
    }

    pub fn stride(&self) -> i32 {
        if self.rows.len() > 8 { 46 } else { 60 }
    }
    pub fn height(&self) -> i32 {
        if self.rows.is_empty() {
            96
        } else {
            (self.rows.len() as i32 - 1) * self.stride() + if self.show_usage { 186 } else { 108 }
        }
    }
    pub fn status_title(&self) -> String {
        let bars: String = self
            .status
            .visible
            .iter()
            .map(|(_, used)| {
                let height = (*used).clamp(0, 100);
                ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][(height as usize * 7 + 50) / 100]
            })
            .collect();
        match self.status.top {
            Some((_, used)) => format!("{bars} {used}%"),
            None if bars.is_empty() => "QK".into(),
            None => bars,
        }
    }
    pub fn tooltip(&self) -> String {
        let mut text = "QuotaKite".to_owned();
        for (p, value) in &self.status.visible {
            text.push_str(&format!("  ·  {} {value}%", p.name()));
        }
        text
    }
}

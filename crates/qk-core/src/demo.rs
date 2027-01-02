//! Fixed accounts for the native preview and panel benchmarks.
use crate::model::{Account, Cache, Kind, Provider, Reading, Time, Window};
use crate::panel::Panel;
use crate::scheduler::Scheduler;
use crate::settings::{Language, Settings};

pub fn preview(now: Time, zh: bool, empty: bool) -> Panel {
    let mut settings = Settings::default();
    if zh {
        settings.language = Language::Zh;
    }
    let mut cache = Cache::new();
    let mut accounts = vec![];
    if !empty {
        for (provider, label, used) in [
            (Provider::Claude, "work@example.com", 65.),
            (Provider::Claude, "me@example.com", 33.),
            (Provider::Codex, "work@example.com", 85.),
        ] {
            let a = Account {
                provider,
                id: label.into(),
                label: label.into(),
                home: None,
                current: true,
                desktop: false,
            };
            cache.insert(
                a.key(settings.platform()),
                Reading::new(vec![Window::new(Kind::Weekly, Some(used), None)], now),
            );
            accounts.push(a);
        }
    }
    let state = Scheduler::new(settings, cache).with_accounts(accounts);
    Panel::snapshot(
        &state,
        now,
        [14, 33, 22, 38, 19, 9, 17, 26, 13, 35, 44, 21, 28, 40],
    )
}

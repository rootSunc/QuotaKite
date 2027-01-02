use qk_core::store::Store;
use qk_desktop::*;
use std::cell::{Cell, RefCell};

#[derive(Default)]
struct Host {
    choice: RefCell<Option<Action>>,
    answer: RefCell<Option<String>>,
    alerts: Cell<usize>,
}
impl Native for Host {
    fn ask(&self, d: &Dialog) -> Option<String> {
        assert!(!d.title.is_empty() && !d.cancel.is_empty() && !d.accept.is_empty());
        self.answer.take()
    }
    fn menu(&self, items: &[Item]) -> Option<Action> {
        fn offers(items: &[Item], a: &Action) -> bool {
            items
                .iter()
                .any(|i| i.action.as_ref() == Some(a) || offers(&i.children, a))
        }
        let selected = self.choice.take()?;
        assert!(offers(items, &selected));
        Some(selected)
    }
    fn alert(&self, _: &str, _: &str) {
        self.alerts.set(self.alerts.get() + 1)
    }
    fn login(&self, _: Option<bool>) -> Option<bool> {
        panic!("preview used system settings")
    }
}
fn draw(app: &mut App, limit: f64) {
    app.draw(limit, &|s, n, _| s.chars().count() as f64 * n * 0.6)
}
fn run(f: impl Fn(&mut App, &Host)) {
    for p in [Platform::Mac, Platform::Windows] {
        for zh in [false, true] {
            let mut app = App::isolated(Desktop::demo(p, zh, false, now()));
            app.show(Page::Quotas);
            f(&mut app, &Host::default());
        }
    }
}
#[test]
fn headers_and_keyboard_controls_survive_scrolling() {
    run(|app, host| {
        draw(app, 230.);
        let width = if app.desktop.win() { 372. } else { 360. };
        assert_eq!(app.frame.width, width);
        assert!(app.frame.limit() > 0.);
        app.key(Key::Tab, host);
        assert_eq!(app.view.focus, Some(Action::Expand(Provider::Claude)));
        app.key(Key::Enter, host);
        assert!(app.view.expanded.contains(&Provider::Claude));
        draw(app, 230.);
        assert!(app.scroll(5000.));
        draw(app, 230.);
        for action in [Action::Usage, Action::Refresh, Action::Menu] {
            let hit = app.frame.hits.iter().find(|h| h.action == action).unwrap();
            let r = hit.area;
            assert_eq!(app.frame.hit(r.x + 5., r.y + 5.).unwrap().action, action)
        }
        app.key(Key::Right, host);
        draw(app, 260.);
        assert_eq!(app.view.page, Page::Usage);
        assert!(app.pointer(18., 120.));
        assert_eq!(app.view.day, Some(0));
        assert!(app.pointer(width - 17., 120.));
        assert_eq!(app.view.day, Some(13));
        assert!(app.scroll(1000.));
        draw(app, 260.);
        assert!(
            app.frame
                .tips
                .iter()
                .all(|(r, _)| r.y >= app.frame.top && r.y + r.h <= 260.)
        );
        app.key(Key::Left, host);
        assert_eq!(app.view.page, Page::Quotas);
        assert_eq!(app.view.offset, 0.);
        assert!(matches!(app.key(Key::Escape, host), Outcome::Close));
    })
}
#[test]
fn settings_tabs_and_account_order_use_the_same_actions_as_the_mouse() {
    run(|app, host| {
        app.key(Key::Settings, host);
        draw(app, 290.);
        app.key(Key::Tab, host);
        assert_eq!(app.view.focus, Some(Action::Language));
        host.choice.replace(Some(Action::Locale(Language::Zh)));
        app.key(Key::Enter, host);
        assert!(app.desktop.zh());
        for t in [
            Tab::Accounts,
            Tab::Terminal,
            Tab::Integrations,
            Tab::General,
        ] {
            app.key(Key::Right, host);
            draw(app, 290.);
            assert_eq!(app.view.page, Page::Settings(t));
            for h in &app.frame.hits {
                assert!(!h.label.is_empty())
            }
            app.key(Key::Previous, host);
            draw(app, 290.);
            let hit = app
                .frame
                .hits
                .iter()
                .find(|h| Some(&h.action) == app.view.focus.as_ref())
                .unwrap();
            assert!(app.frame.visible_area(hit).is_some());
        }
        let first = app.desktop.accounts[0].clone();
        app.act(Action::Tab(Tab::Terminal), host);
        app.view.focus = Some(Action::Share(first.clone()));
        app.key(Key::MoveDown, host);
        let approved = app
            .desktop
            .settings
            .approved(Provider::Claude, &app.desktop.accounts);
        assert_eq!(approved[1], &first);
        app.act(Action::Share(first.clone()), host);
        let key = app.desktop.key(&first);
        assert!(!app.desktop.settings.terminal_accounts.contains(&key));
        app.act(Action::Share(first.clone()), host);
        assert!(!app.desktop.settings.terminal_accounts.contains(&key));
        host.answer.replace(Some(String::new()));
        app.act(Action::Share(first), host);
        assert!(app.desktop.settings.terminal_accounts.contains(&key));
    })
}
#[test]
fn account_state_and_stale_menu_selection() {
    run(|app, host| {
        let a = app.desktop.accounts[1].clone();
        let k = app.desktop.key(&a);
        app.act(Action::Switch(a.clone()), host);
        assert!(app.desktop.settings.active(&a));
        host.answer.replace(Some("  QA Team  ".into()));
        host.choice.replace(Some(Action::Rename(a.clone())));
        app.act(Action::Account(a.clone()), host);
        assert_eq!(app.desktop.name(&a), "QA Team");
        app.act(Action::Bar(a.clone()), host);
        assert!(!app.desktop.settings.menu_bar[&k]);
        app.act(Action::Hide(a.clone()), host);
        assert!(app.desktop.rows(now()).iter().all(|r| r.account != &a));
        app.act(Action::Reset(a.provider), host);
        assert!(!app.desktop.settings.active(&a));
        app.desktop.accounts.remove(1);
        app.act(Action::Switch(a.clone()), host);
        assert!(!app.desktop.settings.active(&a));
    })
}
#[test]
fn isolated_actions_cannot_change_system_settings_or_credentials() {
    run(|app, host| {
        let keys = app.desktop.settings.keys.len();
        host.answer.replace(Some("fixture-only-example".into()));
        app.act(Action::Key(Provider::Kimi, None), host);
        assert_eq!(app.desktop.settings.keys.len(), keys);
        assert_eq!(host.alerts.get(), 1);
        app.act(Action::Login, host);
        assert_eq!(app.desktop.integrations.login, Some(false));
        app.act(Action::Usage, host);
        app.act(Action::Tokens, host);
        assert_eq!(app.view.page, Page::Quotas);
        assert!(app.desktop.usage.days.is_empty());
        assert!(
            !app.desktop
                .menu()
                .iter()
                .any(|i| i.action == Some(Action::Usage))
        );
        app.act(Action::Tokens, host);
        assert!(app.desktop.usage.days.is_empty());
    })
}
#[test]
fn empty_state_is_distinct_from_loading_and_setup_is_bilingual() {
    for p in [Platform::Mac, Platform::Windows] {
        for zh in [false, true] {
            let mut a = App::isolated(Desktop::demo(p, zh, true, now()));
            draw(&mut a, 600.);
            assert!(a.frame.hits.iter().any(|h| h.action == Action::Add));
            let tools = a.desktop.tools(None);
            assert_eq!(
                tools.iter().filter(|i| i.action.is_some()).count(),
                Provider::ALL.len() + 1
            );
            a.desktop.loaded = false;
            draw(&mut a, 600.);
            assert!(!a.frame.hits.iter().any(|h| h.action == Action::Add));
            assert!(a.frame.items.iter().any(
                |item| matches!(item,Draw::Text(_,s,..) if s==if zh{"正在读取…"}else{"Loading…"})
            ));
        }
    }
}
#[test]
fn snapshots_use_the_original_store_without_migrating_or_writing() {
    for p in [Platform::Mac, Platform::Windows] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::resolve(dir.path(), p).unwrap();
        let d = Desktop::demo(p, true, false, now());
        {
            let mut w = store.writer().unwrap();
            w.settings = d.settings;
            w.cache = d.cache;
            w.save_settings().unwrap();
            w.save_cache().unwrap();
        }
        let file = store.support.join("settings.json");
        let before = std::fs::read(&file).unwrap();
        let d = Desktop::cached(&store, false).unwrap();
        assert_eq!(d.accounts.len(), 6);
        assert!(d.zh());
        assert_eq!(std::fs::read(file).unwrap(), before);
    }
}

use chrono::TimeDelta as Span;
use qk_core::model::*;
use qk_core::scheduler::{Scheduler, Trigger};
use qk_core::settings::Settings;
use std::collections::BTreeSet;

fn at(seconds: i64) -> Time {
    Time::from_timestamp(1798200000 + seconds, 0).unwrap()
}
fn account(provider: Provider, id: &str) -> Account {
    Account {
        provider,
        id: id.into(),
        label: id.into(),
        current: true,
        desktop: false,
        home: None,
    }
}
fn reading(used: f64, t: i64) -> Reading {
    Reading::new(vec![Window::new(Kind::Weekly, Some(used), None)], at(t))
}
fn scheduler() -> Scheduler {
    Scheduler::new(Settings::new(Platform::Mac), Cache::new())
}
fn scan(s: &mut Scheduler, a: &Account, trigger: Trigger, second: i64) {
    s.request(a.provider, trigger, at(second), None);
    let work = s.next_scan(at(second)).unwrap();
    assert!(s.merge(work, vec![(a.clone(), None)], "default", at(second)));
}

#[test]
fn classification_and_levels_do_not_round_before_comparison() {
    for (seconds, kind) in [
        (0., Kind::Other),
        (21600., Kind::FiveHour),
        (21600.1, Kind::Daily),
        (129600., Kind::Daily),
        (129601., Kind::Weekly),
        (691200., Kind::Weekly),
        (691201., Kind::Monthly),
    ] {
        assert_eq!(Kind::from_seconds(seconds), kind);
    }
    for (used, level) in [
        (79.99, Level::Normal),
        (80., Level::High),
        (94.99, Level::High),
        (95., Level::Critical),
    ] {
        assert_eq!(reading(used, 0).windows[0].level(at(0)), level);
    }
}

#[test]
fn handoff_requires_fresh_relevant_quota() {
    let mut r = reading(100., 0);
    r.windows[0].group = Some("MCP".into());
    let mut w = Window::new(Kind::Daily, Some(21.), Some(at(901)));
    w.group = Some("Gemini".into());
    r.windows.push(w);
    r.windows.push(Window::new(Kind::Other, Some(101.), None));
    assert_eq!(r.handoff_usage(at(900), Provider::GLM, None), Some(21.));
    assert_eq!(
        r.handoff_usage(at(900), Provider::Antigravity, Some("Gemini-3.1")),
        Some(21.)
    );
    for name in [None, Some("gemini-unknown/model"), Some("gpt-5")] {
        assert_eq!(r.handoff_usage(at(0), Provider::Antigravity, name), None);
    }
    let unlimited = Reading::new(vec![Window::new(Kind::Monthly, None, None)], at(0));
    assert_eq!(
        unlimited.handoff_usage(at(0), Provider::Copilot, None),
        Some(0.)
    );
    assert_eq!(unlimited.handoff_usage(at(0), Provider::Claude, None), None);
}

#[test]
fn approval_priority_and_default_are_independent() {
    for platform in [Platform::Mac, Platform::Windows] {
        let p = Provider::Claude;
        let mut settings = Settings::new(platform);
        let a = account(p, "a");
        let b = Account {
            home: Some("second".into()),
            current: false,
            ..account(p, "b")
        };
        let c = Account {
            home: Some("third".into()),
            current: false,
            ..account(p, "c")
        };
        let accounts = [a.clone(), b.clone(), c.clone(), b.clone()];
        let visited = BTreeSet::new();
        let quota = |a: &Account| {
            Some(match a.id.as_str() {
                "a" => 100.,
                "b" => 60.,
                _ => 10.,
            })
        };
        for a in &accounts {
            settings.allow_sharing(a);
        }
        assert!(
            settings
                .destination(&a, &accounts, &visited, true, quota)
                .is_none()
        );
        settings.terminal_auto_switch = true;
        settings.select(&b);
        assert!(settings.active(&b) && !settings.active(&a));
        assert_eq!(
            settings.destination(&a, &accounts, &visited, false, quota),
            Some(&c)
        );
        settings.set_custom(p, true, &accounts);
        assert_eq!(settings.terminal_rules.len(), 8);
        assert_eq!(settings.approved(p, &accounts), vec![&a, &b, &c]);
        assert_eq!(
            settings.destination(&a, &accounts, &visited, false, quota),
            Some(&b)
        );
        assert_eq!(
            settings.destination(
                &a,
                &accounts,
                &BTreeSet::from([b.key(platform)]),
                true,
                quota
            ),
            Some(&c)
        );
        settings.move_account(&c, -1, &accounts);
        assert_eq!(
            settings.destination(&a, &accounts, &visited, false, quota),
            Some(&c)
        );
        settings.forget(&c);
        assert!(!settings.switching(p).order.contains(&c.key(platform)));
        assert!(
            settings
                .destination(&a, &accounts, &visited, false, |_| Some(99.9))
                .is_none()
        );
        settings.select(&a);
        assert!(settings.active(&a));
        settings.forget(&a);
        assert!(
            settings
                .destination(&a, &accounts, &visited, true, quota)
                .is_none()
        );
    }
}

#[test]
fn terminal_eligibility_limits_sharing() {
    let glm = |id| account(Provider::GLM, id);
    let a = glm("key-a@api.z.ai");
    assert!(a.can_continue(&glm("key-b@api.z.ai")));
    assert!(!a.can_continue(&glm("key-b@open.bigmodel.cn")));
    assert!(!a.can_continue(&glm("key-b@other")));
    assert!(!a.can_continue(&glm("current@api.z.ai")));
    assert!(
        !Account {
            desktop: true,
            ..a.clone()
        }
        .is_terminal()
    );
    let settings = Settings::default();
    assert!(!settings.active(&a) && settings.monitors(&a));
    assert!(!account(Provider::Claude, "a").can_continue(&account(Provider::Claude, "b")));
}

#[test]
fn status_excludes_resets_and_keeps_four_bars_in_provider_order() {
    let mut s = scheduler().with_accounts(Provider::ALL[..6].iter().map(|&p| account(p, "1")));
    for (&p, used) in Provider::ALL.iter().zip([95., 94., 99., 80., 90., 99.]) {
        s.cache
            .insert(format!("{}:1", p.id(Platform::Mac)), reading(used, 0));
    }
    s.cache.get_mut("cursor:1").unwrap().windows[0].resets_at = Some(at(0));
    let rows = s.rows(at(0));
    let status = Status::new(&rows, at(0));
    assert_eq!(status.top, Some((Provider::Windsurf, 99)));
    assert_eq!(
        status.visible,
        [
            (Provider::Claude, 95),
            (Provider::Codex, 94),
            (Provider::Copilot, 90),
            (Provider::Windsurf, 99)
        ]
    );
    let summary = Summary::new(&rows, Platform::Mac, at(0));
    assert_eq!(summary.idle.len(), 1);
    assert_eq!(summary.problem, Some(Problem::Refresh));
}

#[test]
fn summary_preserves_native_identity_and_falls_back_to_unpinned_rows() {
    let mut s = scheduler().with_accounts([account(Provider::Codex, "1")]);
    let mut r = reading(90., 0);
    r.windows.push(r.windows[0].clone());
    s.cache.insert("codex:1".into(), r);
    s.settings.menu_bar.insert("codex:1".into(), false);
    let rows = s.rows(at(1500));
    assert!(!rows[0].stale);
    assert!(s.rows(at(1501))[0].stale);
    assert!(Status::new(&rows, at(1500)).top.is_none());
    let mac = Summary::new(&rows, Platform::Mac, at(1500));
    assert_eq!(mac.headline.unwrap().1, 90.);
    assert!(mac.high.is_empty());
    assert_eq!(
        Summary::new(&rows, Platform::Windows, at(1500)).high.len(),
        1
    );
}

#[test]
fn retry_after_blocks_manual_but_exponential_backoff_allows_it() {
    let a = account(Provider::Claude, "a");
    let mut s = scheduler();
    scan(&mut s, &a, Trigger::Timer, 0);
    let q = s.next_query().unwrap();
    assert!(s.next_query().is_none());
    s.finish(q, Err((Failure::Failed, Some(Span::seconds(70)))), at(0));
    scan(&mut s, &a, Trigger::Manual, 69);
    assert!(s.next_query().is_none());
    scan(&mut s, &a, Trigger::Manual, 70);
    let q = s.next_query().unwrap();
    s.finish(q, Err((Failure::Failed, None)), at(70));
    scan(&mut s, &a, Trigger::Timer, 309);
    assert!(s.next_query().is_none());
    scan(&mut s, &a, Trigger::Manual, 309);
    let q = s.next_query().unwrap();
    assert!(s.finish(q, Ok(reading(73., 309)), at(309)));
    assert_eq!(s.save_due(), Some(at(339)));
    assert_eq!(s.rows(at(309))[0].error, None);
}

#[test]
fn cancelled_and_replaced_accounts_cannot_publish_late_results() {
    let a = account(Provider::Codex, "a");
    let b = account(Provider::Codex, "b");
    let mut s = scheduler();
    s.request(a.provider, Trigger::Open, at(0), None);
    let stale = s.next_scan(at(0)).unwrap();
    s.cancel(a.provider);
    assert!(!s.merge(stale, vec![(a.clone(), None)], "default", at(1)));
    scan(&mut s, &a, Trigger::Timer, 2);
    let previous = s.next_query().unwrap();
    scan(&mut s, &b, Trigger::Timer, 3);
    assert_eq!(s.settings.seen["default"].since, at(3));
    let current = s.next_query().unwrap();
    assert!(!s.finish(previous, Ok(reading(99., 3)), at(4)));
    s.cancel(b.provider);
    assert!(!s.finish(current, Ok(reading(15., 3)), at(5)));
    assert!(s.cache.is_empty());
}

#[test]
fn watcher_bursts_overflow_and_self_writes() {
    let p = Provider::Antigravity;
    let a = account(p, "a");
    let mut s = scheduler();
    scan(&mut s, &a, Trigger::Timer, 0);
    let q = s.next_query().unwrap();
    s.request(p, Trigger::Event, at(0), Some("self".into()));
    s.finish(q, Ok(reading(80., 1)), at(1));
    s.flush(|_| Ok::<(), ()>(())).unwrap();
    s.request(p, Trigger::Event, at(3), Some("self".into()));
    assert!(s.next_deadline().is_none());
    for name in ["one", "one", "two"] {
        s.request(p, Trigger::Event, at(4), Some(name.into()));
    }
    let work = s.next_scan(at(4)).unwrap();
    assert_eq!(work.paths.as_ref().unwrap().len(), 2);
    assert!(s.merge(work, vec![(a.clone(), None)], "", at(4)));
    assert_eq!(s.next_deadline(), Some(at(121)));
    s.request(p, Trigger::Event, at(5), None);
    assert!(s.next_scan(at(5)).is_none());
    let work = s.next_scan(at(6)).unwrap();
    assert!(work.paths.is_none());
    s.merge(work, vec![(a, None)], "", at(6));
    let work = s.next_scan(at(121)).unwrap();
    assert_eq!(work.trigger, Trigger::Event);
}

#[test]
fn hidden_accounts_stay_out_of_queries_and_rows() {
    let mut s = scheduler();
    s.settings.hidden.insert("claude:a".into());
    scan(&mut s, &account(Provider::Claude, "a"), Trigger::Timer, 0);
    assert!(s.rows(at(0)).is_empty());
    assert!(s.next_query().is_none());
}

#[test]
fn periodic_refresh_wake_and_native_flush_deadlines() {
    for platform in [Platform::Mac, Platform::Windows] {
        let mut s = Scheduler::new(Settings::new(platform), Cache::new());
        s.start(at(0));
        for &p in Provider::ALL {
            let work = s.next_scan(at(0)).unwrap();
            assert_eq!(work.provider, p);
            let found = if p == Provider::Claude {
                vec![(account(p, "a"), Some(reading(90., 0)))]
            } else {
                vec![]
            };
            s.merge(work, found, "default", at(0));
        }
        let due = if platform == Platform::Mac { 30 } else { 300 };
        assert_eq!(s.next_deadline(), Some(at(due)));
        assert!(s.flush(|_| Err::<(), _>("busy")).is_err());
        assert_eq!(s.save_due(), Some(at(due)));
        s.flush(|cache| {
            assert_eq!(cache.len(), 1);
            Ok::<(), ()>(())
        })
        .unwrap();
        assert_eq!(s.next_deadline(), Some(at(300)));
        s.wake(at(60));
        assert_eq!(s.next_deadline(), Some(at(65)));
        s.tick(at(65));
        assert_eq!(s.next_scan(at(65)).unwrap().trigger, Trigger::Timer);
    }
}

#[test]
fn changed_login_cannot_inherit_old_log_entries() {
    let mut s = scheduler();
    let p = Provider::Codex;
    scan(&mut s, &account(p, "old"), Trigger::Timer, 0);
    for (second, record) in [(2, 1), (3, 2)] {
        s.request(p, Trigger::Timer, at(second), None);
        let work = s.next_scan(at(second)).unwrap();
        s.merge(
            work,
            vec![(account(p, "new"), Some(reading(45., record)))],
            "default",
            at(second),
        );
        assert_eq!(s.cache.contains_key("codex:new"), record == 2);
    }
}

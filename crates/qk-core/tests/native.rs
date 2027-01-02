//! Build the native drivers with python3 benches/run.py --smoke first.
use chrono::{Local, TimeDelta as Span};
use qk_core::model::{Account, Kind, Platform, Provider, Reading, Time, Window};
use qk_core::scheduler::Trigger;
use qk_core::store::Store;
mod common;
use common::{Fixtures, ID};
use qk_core::tokens::{LogRoots, Scanner, Stats, TokenEngine, TokenFeeds};
use serde::Deserialize;
use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;

#[derive(Deserialize)]
struct Report {
    choices: Vec<String>,
    keys: Vec<String>,
    delays: Vec<i64>,
    windows: Vec<[f64; 6]>,
}

#[derive(Deserialize)]
struct Sample {
    age: i64,
    reset: i64,
    used: Option<f64>,
    display: Option<f64>,
    handoff: Option<f64>,
}

fn rules(platform: Platform, now: Time) -> Report {
    let mut keys = vec![qk_core::settings::SavedKey::id(
        b"sample-identity",
        Some("api.z.ai"),
    )];
    let mut delays = vec![];
    let mut windows = vec![];
    for &provider in Provider::ALL {
        let account = Account {
            provider,
            id: "a:b".into(),
            label: String::new(),
            home: None,
            current: true,
            desktop: false,
        };
        keys.push(account.key(platform));
        for age in [
            0, 9, 10, 59, 60, 119, 120, 299, 300, 899, 900, 1799, 1800, 21599, 21600, 86400,
        ] {
            for monitored in [false, true] {
                for expired in [false, true] {
                    for trigger in [
                        Trigger::Event,
                        Trigger::Timer,
                        Trigger::Open,
                        Trigger::Manual,
                    ] {
                        delays.push(
                            provider
                                .delay(Span::seconds(age), expired, monitored, trigger)
                                .map_or(-1, |d| d.num_seconds()),
                        );
                    }
                }
            }
        }
    }
    let cases: Vec<Sample> =
        serde_json::from_str(include_str!("../../../benches/fixtures/windows.json")).unwrap();
    for kind in [
        Kind::FiveHour,
        Kind::Daily,
        Kind::Weekly,
        Kind::Monthly,
        Kind::Other,
    ] {
        for case in &cases {
            let w = Window::new(kind, case.used, Some(now + Span::seconds(case.reset)));
            let r = Reading::new(vec![w.clone()], now - Span::seconds(case.age));
            let usage = r.handoff_usage(now, Provider::Claude, None);
            assert_eq!(case.display, w.current(now));
            assert_eq!(case.handoff, usage);
            let flag = |x: bool| if x { 1.0 } else { 0.0 };
            windows.push([
                w.current(now).unwrap_or(-1.),
                usage.unwrap_or(-1.),
                flag(w.idle(now)),
                flag(w.level(now) != qk_core::model::Level::Normal),
                flag(w.ending(now)),
                flag(w.not_started(now)),
            ]);
        }
    }
    let accounts = ["a", "b", "c"].map(|id| Account {
        provider: Provider::Claude,
        id: id.into(),
        label: id.into(),
        home: Some(id.into()),
        current: id == "a",
        desktop: false,
    });
    let mut choices = vec![];
    for mask in 0..32 {
        let mut settings = qk_core::settings::Settings::new(platform);
        settings.terminal_auto_switch = true;
        for a in &accounts {
            if a.id != "a" || mask & 1 != 0 {
                settings.allow_sharing(a);
            }
        }
        settings.set_custom(Provider::Claude, mask & 2 != 0, &accounts);
        let mut visited = std::collections::BTreeSet::new();
        if mask & 4 != 0 {
            visited.insert(accounts[1].key(platform));
        }
        let target = settings.destination(&accounts[0], &accounts, &visited, mask & 8 != 0, |a| {
            Some(match a.id.as_str() {
                "a" if mask & 16 == 0 => 99.,
                "a" => 100.,
                "b" => 60.,
                _ => 10.,
            })
        });
        choices.push(target.map_or("-".to_owned(), |a| a.id.clone()));
    }
    Report {
        choices,
        keys,
        delays,
        windows,
    }
}

fn now() -> Time {
    Time::from_timestamp(1798200000, 0).unwrap()
}

#[test]
fn shared_fixtures() {
    let report = rules(Platform::NATIVE, now());
    assert_eq!(report.delays.len(), 3328);
    assert_eq!(report.windows.len(), 80);
}

fn native(platform: Platform, root: &Path, stage: &str) -> Vec<u8> {
    let mut driver = match platform {
        Platform::Mac => Command::new("target/p0/swift-replay"),
        Platform::Windows => {
            let mut cmd = Command::new("dotnet");
            cmd.arg("benches/dotnet/bin/Release/net10.0/Replay.dll");
            cmd
        }
    };
    let result = driver
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .arg(root)
        .args(["--compat", stage])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    result.stdout
}

fn append(root: &Path, n: i32) {
    // Repeat the last cumulative record across each process boundary.
    for seq in (n - 1).max(1)..=n {
        let timestamp = "2026-12-25T12:00:00.123Z";
        let a = json!({"type":"assistant","timestamp":timestamp,"message":{"id":format!("m{seq}"),
            "usage":{"input_tokens":10,"cache_read_input_tokens":2}}});
        let b = json!({"timestamp":timestamp,"payload":{"type":"token_count","info":{
            "last_token_usage":{"input_tokens":100,"cached_input_tokens":80,"output_tokens":7},
            "total_token_usage":{"total_tokens":seq*107}}}});
        for (dir, row) in [("claude", a), ("codex", b)] {
            fs::create_dir_all(root.join(dir)).unwrap();
            let mut f = OpenOptions::new()
                .create(true)
                .append(true)
                .open(root.join(dir).join("log.jsonl"))
                .unwrap();
            writeln!(f, "{row}").unwrap();
            f.set_modified(now().into()).unwrap();
        }
    }
}

fn preview(root: &Path, store: &Store) {
    let binary = if cfg!(windows) {
        "qk-windows.exe"
    } else {
        "qk-macos"
    };
    let files = || {
        let mut contents = std::collections::BTreeMap::new();
        for entry in fs::read_dir(&store.support).unwrap() {
            let path = entry.unwrap().path();
            contents.insert(path.clone(), fs::read(path).unwrap());
        }
        contents
    };
    let before = files();
    let mut child = Command::new(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/release")
            .join(binary),
    )
    .args(["--probe", "--data-root"])
    .arg(root)
    .stdin(std::process::Stdio::piped())
    .stdout(std::process::Stdio::piped())
    .spawn()
    .unwrap();
    if cfg!(target_os = "macos") {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"hold\nexit\n")
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    if cfg!(target_os = "macos") {
        assert!(output.stdout.starts_with(b"ready\n"));
        assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 2);
    }
    assert_eq!(before, files());
}

fn round_trip(platform: Platform) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let day = now().with_timezone(&Local).date_naive();
    append(root, 1);
    let actual: Report = serde_json::from_slice(&native(platform, root, "seed")).unwrap();
    let expected = rules(platform, now());
    assert_eq!(actual.keys, expected.keys);
    assert_eq!(actual.choices, expected.choices);
    assert_eq!(actual.windows, expected.windows);
    assert_eq!(actual.delays.len(), expected.delays.len());
    for (i, (a, b)) in actual.delays.iter().zip(&expected.delays).enumerate() {
        assert_eq!(a, b, "delay case {i}");
    }
    let store = Store::resolve(root, platform).unwrap();
    assert_eq!(store.support, root.join("QuotaBar"));
    if platform == Platform::NATIVE && cfg!(any(windows, target_os = "macos")) {
        preview(root, &store);
    }
    let key = format!("{}:work:1", Provider::Claude.id(platform));
    let cursor = format!("{}:saved", Provider::Cursor.id(platform));
    let mut scanner = Scanner::for_platform(day, platform);
    {
        let mut writer = store.writer().unwrap();
        assert_eq!(writer.settings.names[&key], "工作");
        assert_eq!(writer.cache[&cursor].windows.len(), 1);
        assert_eq!(writer.cache[&key].plan.as_deref(), Some("Pro"));
        assert_eq!(writer.history.file_count(), 2);
        scanner.scan(root, &mut writer.history).unwrap();
        assert_eq!(writer.history.total(day, 1, None).total(), 149);
        append(root, 2);
        scanner.scan(root, &mut writer.history).unwrap();
        assert_eq!(writer.history.file_count(), 2);
        assert_eq!(writer.history.total(day, 1, None).total(), 268);
        writer.settings.names.insert(key.clone(), "Edited".into());
        writer
            .settings
            .update_switching(Provider::Codex, |r| r.enabled = false);
        writer.cache.get_mut(&key).unwrap().plan = Some("Updated".into());
        writer.save_history().unwrap();
        writer.save_settings().unwrap();
        writer.save_cache().unwrap();
    }
    let mut restarted = store.history().unwrap();
    scanner.scan(root, &mut restarted).unwrap();
    assert_eq!(restarted.total(day, 1, None).total(), 268);
    append(root, 3);
    native(platform, root, "verify");
    let mut after = store.history().unwrap();
    scanner.scan(root, &mut after).unwrap();
    assert_eq!(after.file_count(), 2);
    assert_eq!(after.total(day, 1, None).total(), 387);
}

#[test]
#[ignore = "requires release reference drivers"]
fn dotnet_rollback() {
    round_trip(Platform::Windows);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires release reference drivers"]
fn swift_rollback() {
    round_trip(Platform::Mac);
}

fn append_mixed(root: &Path, n: i32) {
    append(root, n);
    for seq in (n - 1).max(1)..=n {
        // AddSeconds in .NET truncates the first extra millisecond to 9,999 ticks.
        let millis = now().timestamp_millis() + i64::from(seq - 1);
        let kimi = json!({"type":"usage.record","time":millis,"usage":{
            "inputOther":1200,"output":300,"inputCacheRead":8000,"inputCacheCreation":10}});
        let legacy = json!({"timestamp":1798200000.42+f64::from(seq),"message":{"type":"StatusUpdate",
            "payload":{"token_usage":{"input_other":5,"input_cache_creation":1,"output":2,"input_cache_read":7}}}});
        let mut buddy = json!({"type":"message","timestamp":millis,"providerData":{"messageId":"m","stepSeq":seq,
            "rawUsage":{"prompt_tokens":1200,"completion_tokens":34,"prompt_cache_hit_tokens":1000}}});
        let message = buddy.to_string();
        buddy["type"] = json!("function_call");
        let grok = format!(
            "2026-12-25T12:00:00.123Z DEBUG Setting token details inputTokens: {}, outputTokens: 7, cacheReadTokens: 80",
            100 + seq
        );
        for (dir, row) in [
            ("kimi", kimi.to_string()),
            ("kimi-legacy", legacy.to_string()),
            ("workbuddy", format!("{message}\n{buddy}")),
            ("grok", grok),
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
            let file = if dir == "grok" {
                "daemon.log"
            } else {
                "log.jsonl"
            };
            let mut f = OpenOptions::new()
                .create(true)
                .append(true)
                .open(root.join(dir).join(file))
                .unwrap();
            writeln!(f, "{row}").unwrap();
            f.set_modified(now().into()).unwrap();
        }
    }
}

fn check_mixed(stats: &Stats, platform: Platform, n: u64) {
    let day = now().with_timezone(&Local).date_naive();
    assert_eq!(stats.file_count(), 6);
    let total = |p| stats.total(day, 1, Some(p)).total();
    let kimi = n - u64::from(platform == Platform::Windows && n >= 2);
    assert_eq!(total(Provider::Claude), 12 * n);
    assert_eq!(total(Provider::Codex), 107 * n);
    assert_eq!(total(Provider::Kimi), 9510 * kimi + 15 * n);
    assert_eq!(total(Provider::WorkBuddy), 1234 * n);
    let local = (1..=n).map(|k| 107 + k).sum::<u64>();
    assert_eq!(stats.days[&day][&Provider::Cursor].total(), local);
    assert_eq!(stats.official[&day].total(), 112 * n.min(2));
    assert_eq!(total(Provider::Cursor), local.max(112 * n.min(2)));
    assert_eq!(total(Provider::Antigravity), 117 * n.min(2));
}

fn mixed_rollback(platform: Platform) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut feeds = Fixtures(root);
    fs::create_dir(root.join("QuotaKite")).unwrap();
    feeds.record(1);
    append_mixed(root, 1);
    native(platform, root, "tokens-seed");
    let store = Store::resolve(root, platform).unwrap();
    let roots = LogRoots::replay(root);
    {
        let mut writer = store.writer().unwrap();
        check_mixed(&writer.history, platform, 1);
        let index = feeds.summaries().unwrap().unwrap();
        assert!(
            !writer
                .history
                .update_gemini(
                    platform,
                    now(),
                    &index,
                    |_| panic!("revisited an unchanged conversation"),
                    || false
                )
                .unwrap()
        );
        append_mixed(root, 2);
        feeds.record(2);
        let mut engine = TokenEngine::new(platform, now());
        let result = writer
            .refresh_tokens(&mut engine, now(), &roots, &mut feeds, || false)
            .unwrap();
        assert_eq!(result.changed_files, 6);
        assert!(result.gemini_changed && result.official_changed);
        check_mixed(&writer.history, platform, 2);
    }
    let file = if platform == Platform::Mac {
        "tokens.tsv"
    } else {
        "tokens.json"
    };
    let persisted = fs::read_to_string(store.support.join(file)).unwrap();
    for field in [ID, "private-response", "private-title"] {
        assert!(!persisted.contains(field));
    }
    check_mixed(&store.history().unwrap(), platform, 2);
    append_mixed(root, 3);
    native(platform, root, "tokens-verify");
    let mut after = store.history().unwrap();
    check_mixed(&after, platform, 3);
    let mut scanner = Scanner::for_platform(now().with_timezone(&Local).date_naive(), platform);
    scanner.scan(root, &mut after).unwrap();
    check_mixed(&after, platform, 3);
}

#[test]
#[ignore = "requires release reference drivers"]
fn dotnet_mixed_rollback() {
    mixed_rollback(Platform::Windows);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires release reference drivers"]
fn swift_mixed_rollback() {
    mixed_rollback(Platform::Mac);
}

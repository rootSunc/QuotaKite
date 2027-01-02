mod common;
use chrono::{Local, NaiveDate, TimeDelta as Span};
use common::{Fixtures, ID, STAMP, event, reply, summary};
use qk_core::model::{Platform, Provider, Time};
use qk_core::store::Store;
use qk_core::tokens::{LogRoots, Scanner, Stats, TokenEngine, TokenFeeds, Tokens, UsageRequest};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::Command;

fn now() -> Time {
    STAMP.parse().unwrap()
}

fn today() -> NaiveDate {
    now().with_timezone(&Local).date_naive()
}

fn body(value: Value) -> Vec<u8> {
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn gemini_baselines_undated_replies_and_counts_only_new_ids_after_reordering() {
    for platform in [Platform::Mac, Platform::Windows] {
        let mut stats = Stats::default();
        let index = |n| {
            let mut item = summary(n);
            item["createdTime"] = json!(now() - Span::days(2));
            body(json!({"trajectorySummaries":{(ID): item}}))
        };
        let mut undated = reply(1);
        undated["chatModel"]["chatStartMetadata"] = Value::Null;
        let mut old = reply(2);
        old["chatModel"]["chatStartMetadata"]["createdAt"] = json!(now() - Span::days(1));
        let mut future = reply(3);
        future["chatModel"]["chatStartMetadata"]["createdAt"] = json!(now() + Span::days(2));
        let mut foreign = reply(4);
        foreign["chatModel"]["customMetadata"]["cascade_id"] = json!("not-the-owner");
        let mut wrong = reply(5);
        wrong["chatModel"]["modelDisplayName"] = json!("other");
        let first =
            body(json!({"generatorMetadata":[undated,old,old,foreign,wrong,future,{},null]}));
        assert!(
            stats
                .update_gemini(
                    platform,
                    now(),
                    &index(1),
                    |id| {
                        assert_eq!(id, ID);
                        Ok(first.clone())
                    },
                    || false
                )
                .unwrap()
        );
        assert_eq!(stats.total(today(), 1, None).total(), 0);
        assert_eq!(
            stats.total(today(), 2, None),
            Tokens {
                new: 17,
                cached: 100
            }
        );
        assert_eq!(stats.gemini.values().next().unwrap().replies.len(), 3);
        let mut fresh = undated.clone();
        fresh["chatModel"]["usage"] = json!({"messageId":"new-id","outputTokens":"9","inputTokens":-1,"cacheReadTokens":1_000_000_001,"cacheWriteTokens":true});
        let next = body(json!({"generatorMetadata":[fresh,old,undated,fresh]}));
        for failed in [Err(ErrorKind::TimedOut.into()), Ok(b"broken".to_vec())] {
            let mut result = Some(failed);
            assert!(
                !stats
                    .update_gemini(
                        platform,
                        now(),
                        &index(2),
                        |_| result.take().unwrap(),
                        || false
                    )
                    .unwrap()
            );
        }
        assert!(
            stats
                .update_gemini(platform, now(), &index(2), |_| Ok(next.clone()), || false)
                .unwrap()
        );
        assert_eq!(stats.total(today(), 1, None), Tokens { new: 9, cached: 0 });
        assert_eq!(stats.total(today(), 2, None).total(), 126);
        assert!(
            !stats
                .update_gemini(
                    platform,
                    now(),
                    &index(2),
                    |_| panic!("revisited"),
                    || false
                )
                .unwrap()
        );
    }
}

#[test]
fn gemini_limits_each_pass_and_ignores_invalid_old_and_future_conversations() {
    let mut stats = Stats::default();
    let mut items = json!({"../../other":summary(0)});
    for i in -1..=22 {
        let mut row = summary(1);
        row["lastModifiedTime"] = json!(now() - Span::days(if i == 22 { 31 } else { i }));
        items[format!("01234567-89ab-cdef-0123-{:012}", i + 1)] = row;
    }
    let index = body(json!({"trajectorySummaries":items}));
    let mut calls = Vec::new();
    for (stop, n) in [(true, 0), (false, 20), (false, 22)] {
        let changed = stats
            .update_gemini(
                Platform::NATIVE,
                now(),
                &index,
                |id| {
                    calls.push(id.to_owned());
                    Ok(body(json!({"generatorMetadata":[]})))
                },
                || stop,
            )
            .unwrap();
        assert_ne!(changed, stop);
        assert_eq!(calls.len(), n);
    }
    assert!(calls[0].ends_with("000001"));
    assert!(calls[21].ends_with("000022"));
    assert!(
        stats
            .update_gemini(
                Platform::NATIVE,
                now(),
                &vec![b' '; (8 << 20) + 1],
                |_| panic!(),
                || false
            )
            .is_err()
    );
}

#[test]
fn cursor_commits_pages_together_and_replaces_only_the_overlap() {
    let mut stats = Stats::default();
    let day = today();
    let token = Tokens { new: 1, cached: 9 };
    for age in [0, 1, 2, 30] {
        stats.official.insert(day - Span::days(age), token);
    }
    stats.official_at = Some(now());
    let saved = stats.official.clone();
    let page = || {
        body(
            json!({"totalUsageEventsCount":"2","usageEventsDisplay":[event(now().timestamp_millis())]}),
        )
    };
    for stop in [false, true] {
        let mut calls = 0;
        let error = stats
            .update_official(
                Platform::NATIVE,
                now() + Span::seconds(1),
                |req| {
                    if req.page == 1 {
                        Ok(page())
                    } else {
                        Ok(b"bad".to_vec())
                    }
                },
                || {
                    calls += 1;
                    stop && calls > 1
                },
            )
            .unwrap_err();
        assert_eq!(
            error.kind(),
            if stop {
                ErrorKind::Interrupted
            } else {
                ErrorKind::InvalidData
            }
        );
        assert_eq!(stats.official, saved);
        assert_eq!(stats.official_at, Some(now()));
    }
    let mut pages = vec![];
    stats
        .update_official(
            Platform::NATIVE,
            now(),
            |req| {
                pages.push(req.page);
                let start = Time::from_timestamp_millis(req.start_date.parse().unwrap()).unwrap();
                assert_eq!(
                    start.with_timezone(&Local).date_naive(),
                    day.pred_opt().unwrap()
                );
                assert_eq!(req.page_size, 1000);
                assert_eq!(req.end_date, now().timestamp_millis().to_string());
                assert_eq!(json!(req)["teamId"], 0);
                Ok(page())
            },
            || false,
        )
        .unwrap();
    assert_eq!(pages, [1, 2]);
    assert_eq!(stats.official.len(), 2);
    assert_eq!(stats.official[&(day - Span::days(2))], token);
    assert_eq!(
        stats.official[&day],
        Tokens {
            new: 24,
            cached: 200
        }
    );
    // Compare the entire day's total, never the two columns independently.
    for (local, selected) in [(223, 24), (224, 224), (225, 225)] {
        stats.days.entry(day).or_default().insert(
            Provider::Cursor,
            Tokens {
                new: local,
                cached: 0,
            },
        );
        assert_eq!(stats.daily(day)[&Provider::Cursor].new, selected);
    }
}

fn log(path: &Path, id: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let record = json!({"timestamp":STAMP,"type":"assistant","message":{"id":id,"usage":{"output_tokens":5}}});
    fs::write(path, format!("{record}\n")).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(now().into())
        .unwrap();
}

#[derive(Default)]
struct FailedFeeds {
    calls: usize,
}
impl TokenFeeds for FailedFeeds {
    fn summaries(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(Some(b"bad".to_vec()))
    }
    fn usage(&mut self, _: &UsageRequest) -> io::Result<Vec<u8>> {
        self.calls += 1;
        Err(ErrorKind::TimedOut.into())
    }
}

#[test]
fn changes_coalesce_saves_retry_and_reconciliation_recovers_missed_notifications() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = LogRoots::replay(tmp.path());
    let mut engine = TokenEngine::new(Platform::NATIVE, now());
    let mut stats = Stats::default();
    let mut feeds = FailedFeeds::default();
    let path = |id: &str| tmp.path().join(format!("claude/{id}.jsonl"));
    let at = |s| now() + Span::seconds(s);
    let mut saves = vec![];
    let save = |s: &Stats| {
        saves.push(s.file_count());
        Ok(())
    };
    log(&path("first"), "a");
    let report = engine
        .refresh(now(), &roots, &mut stats, &mut feeds, || false, save)
        .unwrap();
    assert_eq!(report.gemini_error, Some(ErrorKind::InvalidData));
    assert_eq!(report.official_error, Some(ErrorKind::TimedOut));
    assert_eq!(saves, [1]);
    assert_eq!(engine.deadline(now()), at(300));
    log(&path("missed"), "b");
    log(&path("changed"), "c");
    engine.changed(path("changed"));
    engine.changed(path("changed"));
    assert_eq!(engine.deadline(at(1)), at(1));
    let report = engine
        .refresh(
            at(1),
            &roots,
            &mut stats,
            &mut feeds,
            || false,
            |_| panic!("early save"),
        )
        .unwrap();
    assert_eq!(report.changed_files, 1);
    assert_eq!(stats.file_count(), 2);
    assert_eq!(engine.deadline(at(1)), at(16));
    let err = engine
        .refresh(
            at(16),
            &roots,
            &mut stats,
            &mut feeds,
            || false,
            |_| Err(ErrorKind::PermissionDenied.into()),
        )
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    assert_eq!(engine.deadline(at(16)), at(16));
    for t in [17, 300] {
        engine
            .refresh(
                at(t),
                &roots,
                &mut stats,
                &mut feeds,
                || false,
                |s| {
                    saves.push(s.file_count());
                    Ok(())
                },
            )
            .unwrap();
    }
    assert_eq!(saves, [1, 2, 3]);
    assert_eq!(feeds.calls, 1);
    log(&path("overflow"), "d");
    for i in 0..1025 {
        engine.changed(path(&i.to_string()));
    }
    engine
        .refresh(
            at(301),
            &roots,
            &mut stats,
            &mut feeds,
            || false,
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(stats.file_count(), 4);
    engine.reconcile();
    engine
        .refresh(
            at(3600),
            &roots,
            &mut stats,
            &mut feeds,
            || false,
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(feeds.calls, 2);
    assert_eq!(stats.total(today(), 1, None).new, 20);
}

#[test]
fn profile_roots_include_added_accounts_and_disabled_history_stays_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let store = Store::resolve(home, Platform::NATIVE).unwrap();
    log(&home.join(".claude/projects/a/log.jsonl"), "first");
    log(
        &store
            .accounts(Provider::Claude)
            .join("other/projects/b.jsonl"),
        "second",
    );
    log(&home.join(".claude/other.jsonl"), "outside");
    let roots = LogRoots::profile(home, &store).unwrap();
    let mut writer = store.writer().unwrap();
    let mut engine = TokenEngine::new(Platform::NATIVE, now());
    let mut feeds = FailedFeeds::default();
    writer
        .refresh_tokens(&mut engine, now(), &roots, &mut feeds, || false)
        .unwrap();
    assert_eq!(store.history().unwrap().total(today(), 1, None).new, 10);
    let replay = || {
        let output = Command::new(env!("CARGO_BIN_EXE_qk-replay"))
            .arg(home)
            .args(["--at", STAMP, "--data-root"])
            .arg(home)
            .output()
            .unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    log(&home.join(".claude/projects/a/new.jsonl"), "third");
    assert_eq!(replay()[today().to_string()]["claude"]["new"], 15);
    assert_eq!(store.history().unwrap().total(today(), 1, None).new, 10);
    writer.disable_and_clear().unwrap();
    assert_eq!(replay(), json!({}));
    engine.reconcile();
    writer
        .refresh_tokens(
            &mut engine,
            now() + Span::hours(2),
            &roots,
            &mut feeds,
            || false,
        )
        .unwrap();
    assert_eq!(feeds.calls, 1);
    assert_eq!(writer.history, Stats::default());
    assert_eq!(store.history().unwrap(), Stats::default());
}

#[cfg(unix)]
#[test]
fn notifications_cannot_escape_through_a_directory_link() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("claude")).unwrap();
    log(&root.join("outside/a.jsonl"), "outside");
    std::os::unix::fs::symlink(root.join("outside"), root.join("claude/link")).unwrap();
    let mut stats = Stats::default();
    let mut scanner = Scanner::new(today());
    scanner.scan(root, &mut stats).unwrap();
    for path in [
        "claude/link/a.jsonl",
        "claude/../outside/a.jsonl",
        "outside/a.jsonl",
    ] {
        assert!(
            !scanner
                .scan_changed(
                    &LogRoots::replay(root),
                    &root.join(path),
                    &mut stats,
                    &mut || false
                )
                .unwrap()
        );
    }
    assert_eq!(stats.file_count(), 0);
}

#[test]
fn grok_rotated_path_is_only_imported_once() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("grok");
    fs::create_dir(&dir).unwrap();
    let live = dir.join("daemon.log");
    let archive = dir.join("daemon.log.1");
    let write = |path: &Path, second, output| {
        let line = format!(
            "2026-12-25T12:00:{second:02}Z DEBUG Setting token details inputTokens: 0, inputTokens: 100, outputTokens: {output}, cacheReadTokens: 80\n"
        );
        fs::write(path, line).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(now().into())
            .unwrap();
    };
    write(&archive, 0, 9);
    write(&live, 1, 123);
    let mut all = vec![];
    for platform in [Platform::Windows, Platform::Mac] {
        if cfg!(not(unix)) && platform == Platform::Mac {
            continue;
        }
        let mut stats = Stats::default();
        let mut scanner = Scanner::for_platform(today(), platform);
        scanner.scan(root, &mut stats).unwrap();
        assert_eq!(stats.total(today(), 1, None).total(), 332);
        all.push((stats, scanner));
    }
    fs::remove_file(&archive).unwrap();
    fs::rename(&live, &archive).unwrap();
    write(&live, 2, 8);
    for (mut stats, mut scanner) in all {
        scanner.scan(root, &mut stats).unwrap();
        assert_eq!(stats.total(today(), 1, None).total(), 440);
    }
}

#[test]
fn replay_returns_only_counts_and_reads_recordings_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    Fixtures(root).record(2);
    log(&root.join("claude/log.jsonl"), "private-message");
    let output = Command::new(env!("CARGO_BIN_EXE_qk-replay"))
        .arg(root)
        .args(["--at", STAMP])
        .output()
        .unwrap();
    assert!(output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        result,
        json!({(today().to_string()):{
        "claude":{"new":5,"cached":0},"codex":{"new":0,"cached":0},
        "cursor":{"new":24,"cached":200},"antigravity":{"new":34,"cached":200}}})
    );
    assert!(!root.join("QuotaKite").exists());
}

#[test]
fn large_import_resumes_after_a_failed_checkpoint_without_partial_file_totals() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    // Cross the parallel scan threshold. Leave the final line unfinished.
    for i in 0..8 {
        let path = root.join(format!("claude/{i}.jsonl"));
        log(&path, &format!("m{i}"));
        let f = fs::File::options().write(true).open(path).unwrap();
        f.set_len((4 << 20) + 256).unwrap();
        f.set_modified(now().into()).unwrap();
    }
    let mut stats = Stats::default();
    let mut scanner = Scanner::new(today());
    let error = scanner
        .scan_roots(
            &LogRoots::replay(root),
            &mut stats,
            || false,
            |s| {
                if s.file_count() == 2 {
                    Err(ErrorKind::PermissionDenied.into())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert_eq!(stats.file_count(), 2);
    assert_eq!(stats.total(today(), 1, None).new, 10);
    scanner.scan(root, &mut stats).unwrap();
    assert_eq!(stats.file_count(), 8);
    assert_eq!(stats.total(today(), 1, None).new, 40);
}

#[cfg(unix)]
#[test]
fn duplicate_inode_in_one_batch_only_contributes_once() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("claude/original.jsonl");
    log(&p, "message");
    fs::hard_link(&p, p.with_file_name("copy.jsonl")).unwrap();
    let mut stats = Stats::default();
    Scanner::for_platform(today(), Platform::Mac)
        .scan(tmp.path(), &mut stats)
        .unwrap();
    assert_eq!(stats.file_count(), 1);
    assert_eq!(stats.total(today(), 1, None).new, 5);
}

#[test]
fn legacy_kimi_ignores_wrapped_subagent_copies_and_other_log_schemas() {
    use qk_core::tokens::{Source, parse};
    let usage = json!({"input_other":7,"input_cache_read":11,"inputOther":320,"inputCacheRead":200,"output":1});
    let status = json!({"type":"StatusUpdate","payload":{"message_id":"old","token_usage":usage}});
    let record = body(json!({"timestamp":1798200000.42,"message":status}));
    let wrapped = body(
        json!({"timestamp":1798200000.42,"message":{"type":"SubagentEvent","payload":status}}),
    );
    let recent = body(json!({"type":"usage.record","time":1798200000000_i64,"usage":usage}));
    assert_eq!(
        parse(Source::LegacyKimi, &record).unwrap().tokens,
        Tokens { new: 8, cached: 11 }
    );
    assert_eq!(
        parse(Source::Kimi, &recent).unwrap().tokens,
        Tokens {
            new: 321,
            cached: 200
        }
    );
    assert!(parse(Source::LegacyKimi, &wrapped).is_none());
    assert!(parse(Source::LegacyKimi, &recent).is_none());
    assert!(parse(Source::Kimi, &record).is_none());
}

#[test]
fn local_day_window_rolls_forward_and_prunes_only_stale_offsets() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = root.join("claude/old.jsonl");
    log(&p, "old");
    let mut stats = Stats::default();
    let scan = |age, stats: &mut Stats| {
        Scanner::new(today() + Span::days(age))
            .scan(root, stats)
            .unwrap();
    };
    scan(29, &mut stats);
    assert_eq!(stats.total(today(), 1, None).new, 5);
    let next = now() + Span::days(35);
    let path = root.join("claude/next.jsonl");
    let record = json!({"timestamp":next,"type":"assistant","message":{"id":"recent","usage":{"input_tokens":10}}});
    let older = json!({"timestamp":now(),"type":"assistant","message":{"id":"old-copy","usage":{"input_tokens":2000}}});
    fs::write(&path, format!("{older}\n{record}\n")).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(next.into())
        .unwrap();
    scan(35, &mut stats);
    assert_eq!(stats.file_count(), 1);
    assert_eq!(stats.total(today(), 1, None).new, 5);
    assert_eq!(stats.total(today() + Span::days(35), 30, None).new, 10);
}

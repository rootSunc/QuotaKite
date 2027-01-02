use Provider::*;
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine as _};
use chrono::{Local, TimeDelta as Span};
use qk_core::model::{Account, Failure, Platform, Provider, Time};
use qk_core::scheduler::Trigger;
use qk_core::settings::{Saved, SavedKey, Settings};
use qk_core::store::CredentialId;
use qk_core::tokens::Stats;
use qk_providers::engine::{Action, Engine};
use qk_providers::{
    Backend, Cli, Output, Paths, Request, Response, Sources, github_users, http_failure,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering::SeqCst},
};
use std::time::Duration;

fn now() -> Time {
    Time::from_timestamp(1798200000, 0).unwrap()
}
fn jwt(claims: Value) -> String {
    format!(
        "sample.{}.end",
        BASE64_URL_SAFE_NO_PAD.encode(claims.to_string())
    )
}
fn write(path: &Path, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(now().into())
        .unwrap();
}
fn save(path: impl AsRef<Path>, v: Value) {
    write(path.as_ref(), v.to_string())
}
fn db(path: impl AsRef<Path>) -> Connection {
    fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
    Connection::open(path).unwrap()
}
fn paths(tmp: &tempfile::TempDir, platform: Platform) -> Paths {
    let base = tmp.path();
    Paths::new(
        base.join("home"),
        base.join("local"),
        base.join("roaming"),
        platform,
    )
    .unwrap()
}
fn response(status: u16, data: Value) -> Response {
    Response {
        status,
        bytes: data.to_string().into_bytes(),
        retry_after: None,
    }
}
fn output(text: impl ToString) -> Output {
    Output {
        success: true,
        bytes: text.to_string().into_bytes(),
    }
}
fn claude_config(id: &str, age: i64) -> Value {
    json!({"oauthAccount":{"accountUuid":id,"organizationUuid":"org","organizationType":"claude_team"},
    "cachedUsageUtilization":{"fetchedAtMs":(now()-Span::seconds(age)).timestamp_millis(),"accountUuid":id,"utilization":{"five_hour":{"utilization":42}}}})
}
fn codex_login(user: &str) -> Value {
    let token = jwt(
        json!({"email":"sample@example.invalid","https://api.openai.com/auth":{"chatgpt_user_id":user}}),
    );
    json!({"tokens":{"account_id":"space","id_token":token}})
}
fn seed(p: &Paths) {
    let h = &p.home;
    save(h.join(".claude.json"), claude_config("user", 40));
    save(h.join(".codex/auth.json"), codex_login("u"));
    save(
        h.join(".cursor/cli-config.json"),
        json!({"authInfo":{"email":"sample@example.invalid"}}),
    );
    save(
        p.roaming.join("Cursor/auth.json"),
        json!({"accessToken":jwt(json!({"sub":"cli|1"}))}),
    );
    fs::create_dir_all(h.join(".gemini/antigravity-cli")).unwrap();
    let gh = if p.platform() == Platform::Mac {
        h.join(".config/gh/hosts.yml")
    } else {
        p.roaming.join("GitHub CLI/hosts.yml")
    };
    write(
        &gh,
        "github.com:\n    users:\n        amy:\n    user: amy\n",
    );
    let wind = p.roaming.join("Windsurf/User/globalStorage/state.vscdb");
    db(&wind).execute_batch(r#"CREATE TABLE ItemTable (key TEXT, value TEXT);
      INSERT INTO ItemTable VALUES ('windsurf.settings.cachedPlanInfo','{"quotaUsage":{"dailyRemainingPercent":30}}')"#).unwrap();
    fs::File::options()
        .write(true)
        .open(wind)
        .unwrap()
        .set_modified(now().into())
        .unwrap();
    db(p.local.join("kiro-cli/data.sqlite3")).execute_batch(r#"CREATE TABLE auth_kv (key TEXT,value TEXT);
        CREATE TABLE state (key TEXT,value TEXT);
        INSERT INTO auth_kv VALUES ('kirocli:social:token','{"access_token":"sample-kiro"}');
        INSERT INTO state VALUES ('api.codewhisperer.profile','{"arn":"arn:aws:codewhisperer:eu-central-1:123:profile/test"}')"#).unwrap();
    save(h.join(".local/share/amp/secrets.json"), json!({}));
    save(
        h.join(".grok/auth.json"),
        json!({"https://accounts.x.ai":{"key":"older"},"https://auth.x.ai::x":{"key":"current","user_id":"g"}}),
    );
    save(
        h.join(".kimi-code/credentials/kimi-code.json"),
        json!({"access_token":jwt(json!({"user_id":"k"}))}),
    );
    save(
        p.local
            .join("CodeBuddyExtension/Data/Public/auth/Tencent-Cloud.coding-copilot.info"),
        json!({"account":{"uid":"me"},"auth":{"accessToken":"sample-buddy","domain":"www.codebuddy.cn"}}),
    );
    save(
        h.join(".local/share/opencode/auth.json"),
        json!({"zai-coding-plan":{"type":"api","key":"sample-zai"},"opencode-go":{"type":"key","key":"sample-go"}}),
    );
}

#[derive(Default)]
struct Activity {
    active: AtomicUsize,
    peak: AtomicUsize,
    calls: AtomicUsize,
}
impl Activity {
    fn hit(&self) {
        let n = self.active.fetch_add(1, SeqCst) + 1;
        self.peak.fetch_max(n, SeqCst);
        self.calls.fetch_add(1, SeqCst);
        std::thread::sleep(Duration::from_millis(12));
        self.active.fetch_sub(1, SeqCst);
    }
}
#[derive(Default)]
struct State {
    http: Activity,
    cli: Activity,
    urls: Mutex<Vec<String>>,
    commands: Mutex<Vec<Cli>>,
    status: AtomicUsize,
    seconds: AtomicUsize,
    swap: AtomicUsize,
    saved_reads: AtomicUsize,
}
#[derive(Clone, Default)]
struct Fixture(Arc<State>);
impl Backend for Fixture {
    fn now(&self) -> Time {
        now() + Span::seconds(self.0.seconds.load(SeqCst) as i64)
    }
    fn installed(&self, _: &Paths, _: &str) -> bool {
        true
    }
    fn credential(&self, _: &Paths, id: CredentialId) -> Option<String> {
        if !matches!(&id, CredentialId::Keychain{service,..} if service == "cursor-access-token") {
            self.0.saved_reads.fetch_add(1, SeqCst);
        }
        match id {
            CredentialId::Keychain { service, .. } if service == "cursor-access-token" => {
                Some(jwt(json!({"sub":"cli|1"})))
            }
            CredentialId::Keychain { service, account } if service.ends_with("-cursor") => {
                Some(jwt(json!({"sub":account})))
            }
            CredentialId::Windows(id) if id.contains("/cursor/") => {
                Some(jwt(json!({"sub":id.split('/').next_back().unwrap()})))
            }
            _ => Some("sample-manual".into()),
        }
    }
    fn run(&self, p: &Paths, cmd: Cli) -> Option<Output> {
        self.0.cli.hit();
        let data = match cmd.name {
            "claude" => output("{}"),
            "codex" => {
                if self.0.swap.load(SeqCst) == 1 {
                    save(p.home.join(".codex/auth.json"), codex_login("new"))
                }
                if self.0.swap.load(SeqCst) == 2 {
                    return None;
                }
                output(
                    "noise\n{\"id\":1}\n{\"id\":2,\"result\":{\"rateLimits\":{\"primary\":{\"usedPercent\":65,\"windowDurationMins\":300}}}}\n",
                )
            }
            "gh" => output("sample-gh\n"),
            "amp" => output("Amp Free: 45% remaining"),
            "agy" => output(
                json!({"command":{"data":{"groups":[{"name":"Gemini","buckets":[{"window":"5h","remaining_fraction":0.4}]}]}}}),
            ),
            "grok" => output(json!({"status":"ok","usedPercent":81,"period":"monthly"})),
            _ => panic!("unexpected CLI"),
        };
        self.0.commands.lock().unwrap().push(cmd);
        Some(data)
    }
    fn send(&self, r: Request) -> io::Result<Response> {
        self.0.urls.lock().unwrap().push(r.url.clone());
        self.0.http.hit();
        let header = |name| r.headers.iter().find(|h| h.0 == name).map(|h| h.1.as_str());
        let status = self.0.status.load(SeqCst) as u16;
        if status > 0 {
            return Ok(response(status, json!({})));
        }
        let result = match r.url.as_str() {
            "https://cursor.com/api/dashboard/get-current-period-usage" => {
                assert!(
                    header("Cookie")
                        .unwrap()
                        .starts_with("WorkosCursorSessionToken=cli%7C1%3A%3A")
                );
                assert_eq!(r.body.as_deref(), Some(b"{}".as_slice()));
                json!({"billingCycleStart":"1797800000000","billingCycleEnd":"1798404800000","planUsage":{"totalPercentUsed":70}})
            }
            "https://cursor.com/api/usage-summary" => json!({"membershipType":"ultra"}),
            "https://cursor.com/api/dashboard/get-filtered-usage-events" => {
                let body: Value = serde_json::from_slice(&r.body.unwrap()).unwrap();
                assert_eq!(body["pageSize"], 1000);
                json!({"usageEventsDisplay":[{"timestamp":now().timestamp_millis(),"tokenUsage":{"inputTokens":5}}]})
            }
            "https://api.github.com/copilot_internal/user" => {
                assert_eq!(header("Authorization"), Some("Bearer sample-gh"));
                json!({"quota_snapshots":{"premium_interactions":{"unlimited":true,"credits_used":20}}})
            }
            "https://q.eu-central-1.amazonaws.com/" => {
                assert_eq!(
                    header("X-Amz-Target"),
                    Some("AmazonCodeWhispererService.GetUsageLimits")
                );
                json!({"usageBreakdownList":[{"resourceType":"CREDIT","currentUsage":10,"usageLimit":100}]})
            }
            "https://cli-chat-proxy.grok.com/v1/billing?format=credits" => {
                assert_eq!(header("Authorization"), Some("Bearer current"));
                json!({"config":{"creditUsagePercent":44}})
            }
            "https://api.kimi.com/coding/v1/usages" => {
                json!({"usages":{"limit_5h":{"used_ratio":0.25}}})
            }
            "https://www.codebuddy.cn/billing/meter/get-user-resource-summary" => {
                assert_eq!(header("X-User-Id"), Some("me"));
                json!({"code":0,"data":{"Packages":[{"CycleTotalCapacity":20,"CycleRemainCapacity":5}]}})
            }
            "https://api.z.ai/api/monitor/usage/quota/limit" => {
                assert_eq!(header("Authorization"), Some("Bearer sample-zai"));
                json!({"data":{"limits":[{"type":"TOKENS_LIMIT","unit":3,"number":5,"percentage":24}]}})
            }
            "https://opencode.ai/zen/go/v1/usage" => json!({"usage":{"weekly":{"percent":37}}}),
            _ => panic!("unexpected URL"),
        };
        Ok(response(200, result))
    }
}
fn one(s: &Sources<Fixture>, p: Provider) -> Account {
    s.scan(p, &Settings::new(s.paths.platform()), None)
        .remove(0)
        .0
}

#[test]
fn refreshes_every_provider_and_persists_only_quota_data() {
    for platform in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let p = paths(&tmp, platform);
        seed(&p);
        let fixture = Fixture::default();
        let s = Sources::new(p, fixture.clone());
        let store = &s.paths.store;
        let mut writer = store.writer().unwrap();
        let mut engine = Engine::new(writer.settings.clone(), writer.cache.clone());
        engine.once(&s, Trigger::Manual, Some(&mut writer)).unwrap();
        let rows = engine.scheduler.rows(now());
        assert_eq!(rows.len(), 13);
        for row in rows {
            assert!(
                row.reading.is_some(),
                "{:?} {:?}",
                row.account.provider,
                row.error
            );
            assert!(row.error.is_none());
        }
        let cache = store.cache().unwrap();
        assert_eq!(cache.len(), 13);
        assert_eq!(
            cache[&format!("{}:space_u", Codex.id(platform))].windows[0].used,
            Some(65.)
        );
        assert_eq!(
            cache[&format!("{}:cli|1", Cursor.id(platform))].windows[0].used,
            Some(70.)
        );
        assert_eq!(
            store.settings().unwrap().seen.values().next().unwrap().id,
            "space_u"
        );
        let text = serde_json::to_string(&cache).unwrap();
        assert!(
            !text.contains("sample-") && !text.contains("Bearer") && !text.contains("@example")
        );
        assert_eq!(fixture.0.cli.peak.load(SeqCst), 1);
        assert!(fixture.0.http.peak.load(SeqCst) <= 2);
        let before = fixture.0.urls.lock().unwrap().len();
        engine.once(&s, Trigger::Timer, None).unwrap();
        assert_eq!(fixture.0.urls.lock().unwrap().len(), before);
        let cmds = fixture.0.commands.lock().unwrap();
        let cmd = cmds.iter().find(|c| c.name == "codex").unwrap();
        assert_eq!(cmd.args, ["-s", "read-only", "-a", "never", "app-server"]);
        assert!(cmd.input.unwrap().contains("account/rateLimits/read"));
        assert_eq!(cmd.timeout, 15);
        let cmd = cmds.iter().find(|c| c.name == "claude").unwrap();
        assert_eq!(
            cmd.args,
            [
                "-p",
                "/usage",
                "--setting-sources",
                "",
                "--strict-mcp-config",
                "--no-session-persistence",
                "--output-format",
                "json"
            ]
        );
        assert_eq!(cmd.timeout, 30);
        drop(cmds);
        let mut stats = Stats::default();
        let mut feeds = s.token_feeds();
        use qk_core::tokens::TokenFeeds;
        stats
            .update_official(platform, now(), |page| feeds.usage(page), || false)
            .unwrap();
        assert_eq!(
            stats
                .total(now().with_timezone(&Local).date_naive(), 1, Some(Cursor))
                .new,
            5
        );
    }
}

#[test]
fn local_priority_duplicate_identity_and_changed_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let p = paths(&tmp, Platform::NATIVE);
    save(p.home.join(".claude.json"), claude_config("first", 10));
    save(
        p.store.accounts(Claude).join("other/.claude.json"),
        claude_config("first", 0),
    );
    let live = |id: &str| {
        save(
            p.store.claude_live.join(format!("{id}.json")),
            json!({"version":2,"desktop":{"email":"private@example.invalid"},"windows":[{"kind":"five_hour","percentUsed":77}]}),
        )
    };
    live("first_org");
    live("desktop");
    live("expired");
    fs::File::options()
        .write(true)
        .open(p.store.claude_live.join("expired.json"))
        .unwrap()
        .set_modified((now() - Span::days(7)).into())
        .unwrap();
    save(p.home.join(".codex/auth.json"), codex_login("first"));
    let folder = p
        .home
        .join(".codex/sessions")
        .join(now().with_timezone(&Local).format("%Y/%m/%d").to_string());
    let log = folder.join("a.jsonl");
    let data = json!({"timestamp":now()-Span::minutes(1),"payload":{"rate_limits":{"primary":{"used_percent":22,"window_minutes":300}}}});
    write(&log, format!("{data}\n{}", "x".repeat(90_000)));
    let s = Sources::new(p, Fixture::default());
    let mut settings = Settings::new(Platform::NATIVE);
    let rows = s.scan(Claude, &settings, None);
    assert_eq!(rows.len(), 2);
    assert!(!rows[0].0.desktop && rows[0].0.home.is_none());
    assert_eq!(rows[0].1.as_ref().unwrap().windows[0].used, Some(77.));
    assert_eq!(rows[0].1.as_ref().unwrap().plan.as_deref(), Some("Team"));
    assert!(rows[1].0.desktop && rows[1].1.as_ref().unwrap().plan.is_none());
    assert_eq!(s.remote(&rows[1].0), Err((Failure::Renew("Claude"), None)));
    assert_eq!(
        s.scan(Codex, &settings, None)[0]
            .1
            .as_ref()
            .unwrap()
            .windows[0]
            .used,
        Some(22.)
    );
    let empty = Default::default();
    assert!(s.scan(Codex, &settings, Some(&empty))[0].1.is_none());
    let path = if cfg!(windows) {
        log
    } else {
        log.canonicalize().unwrap()
    };
    let changes = [path.to_string_lossy().to_string()].into_iter().collect();
    assert!(s.scan(Codex, &settings, Some(&changes))[0].1.is_some());
    let mut engine = Engine::new(settings.clone(), Default::default());
    engine.local(&s);
    save(s.paths.home.join(".codex/auth.json"), codex_login("second"));
    engine.local(&s);
    settings = engine.scheduler.settings;
    assert!(s.scan(Codex, &settings, None)[0].1.is_none());
}

#[test]
fn failure_isolation_backoff_and_cli_account_swap() {
    let tmp = tempfile::tempdir().unwrap();
    let p = paths(&tmp, Platform::NATIVE);
    seed(&p);
    let f = Fixture::default();
    let s = Sources::new(p, f.clone());
    f.0.swap.store(1, SeqCst);
    assert_eq!(s.remote(&one(&s, Codex)), Err((Failure::SignedOut, None)));
    f.0.swap.store(2, SeqCst);
    f.0.status.store(429, SeqCst);
    let mut engine = Engine::new(Settings::default(), Default::default());
    engine.once(&s, Trigger::Manual, None).unwrap();
    let err = |p| {
        engine
            .scheduler
            .rows(now())
            .into_iter()
            .find(|r| r.account.provider == p)
            .unwrap()
            .error
    };
    assert_eq!(err(Codex), Some(Failure::Timeout));
    assert_eq!(err(Kimi), Some(Failure::TooFrequent));
    assert_eq!(err(Amp), None);
    assert_eq!(err(Antigravity), None);
    f.0.status.store(0, SeqCst);
    f.0.swap.store(0, SeqCst);
    f.0.seconds.store(899, SeqCst);
    engine.once(&s, Trigger::Manual, None).unwrap();
    assert!(
        engine
            .scheduler
            .rows(now())
            .iter()
            .any(|r| r.account.provider == Kimi && r.error == Some(Failure::TooFrequent))
    );
    assert!(
        engine
            .scheduler
            .rows(now())
            .iter()
            .any(|r| r.account.provider == Codex && r.reading.is_some())
    );
    f.0.seconds.store(900, SeqCst);

    engine.once(&s, Trigger::Manual, None).unwrap();
    // HTTP recovers after 15 minutes. A successful Claude CLI with an old
    // cache started its own one-hour retry window at the 899-second mark.
    for r in engine.scheduler.rows(now()) {
        assert_eq!(
            r.error,
            (r.account.provider == Claude).then_some(Failure::Limited),
            "{:?}",
            r.account.provider
        );
    }
    let checks = || {
        f.0.commands
            .lock()
            .unwrap()
            .iter()
            .filter(|cmd| cmd.name == "claude")
            .count()
    };
    let calls = checks();
    f.0.seconds.store(4498, SeqCst);
    engine.once(&s, Trigger::Manual, None).unwrap();
    assert_eq!(checks(), calls);
    f.0.seconds.store(4499, SeqCst);
    engine.once(&s, Trigger::Manual, None).unwrap();
    assert_eq!(checks(), calls + 1);
    f.0.status.store(401, SeqCst);
    assert_eq!(s.remote(&one(&s, Grok)).unwrap().windows[0].used, Some(81.));
    f.0.status.store(404, SeqCst);
    assert_eq!(
        s.remote(&one(&s, Copilot)),
        Err((Failure::NoCopilot, Some(Span::days(1))))
    );
}

#[test]
fn limits_and_credential_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    let p = paths(&tmp, Platform::NATIVE);
    seed(&p);
    let f = Fixture::default();
    let s = Sources::new(p, f.clone());
    save(
        s.paths.home.join(".kimi-code/credentials/kimi-code.json"),
        json!({"access_token":"sample-expired","expires_at":now().timestamp()}),
    );
    assert_eq!(
        s.remote(&one(&s, Kimi)),
        Err((Failure::Renew("Kimi Code"), None))
    );
    let buddy = s
        .paths
        .local
        .join("CodeBuddyExtension/Data/Public/auth/Tencent-Cloud.coding-copilot.info");
    save(
        &buddy,
        json!({"account":{"uid":"me"},"auth":{"accessToken":"sample-key","domain":"www.codebuddy.cn.invalid"}}),
    );
    assert_eq!(
        s.remote(&one(&s, WorkBuddy)),
        Err((Failure::TokensOnly, Some(Span::days(1))))
    );
    write(&buddy.with_extension("info.logged-out"), "");
    assert!(s.scan(WorkBuddy, &Settings::default(), None).is_empty());
    let dir = s.paths.home.join(".local/share/opencode");
    db(dir.join("opencode.db"))
        .execute_batch("CREATE TABLE credential(integration_id TEXT, active INTEGER, value TEXT)")
        .unwrap();
    save(
        s.paths.home.join(".claude/settings.json"),
        json!({"env":{"ANTHROPIC_AUTH_TOKEN":"fake-access","ANTHROPIC_BASE_URL":"https://api.z.ai.invalid/"}}),
    );
    assert!(s.scan(GLM, &Settings::default(), None).is_empty());
    assert!(s.scan(OpenCodeGo, &Settings::default(), None).is_empty());
    db(dir.join("opencode.db")).execute("INSERT INTO credential VALUES ('opencode',1,?1)",[json!({"type":"oauth","expires":now().timestamp_millis()+1,"access":"sample-oauth"}).to_string()]).unwrap();
    assert_eq!(s.scan(OpenCodeGo, &Settings::default(), None).len(), 1);
    f.0.seconds.store(1, SeqCst);
    assert!(s.scan(OpenCodeGo, &Settings::default(), None).is_empty());
    let mut settings = Settings::default();
    settings.keys.push(SavedKey {
        provider: GLM,
        login: Saved::new("key-xyz@untrusted.invalid".into(), "Example".into()),
    });
    assert_eq!(
        s.remote(&s.scan(GLM, &settings, None)[0].0),
        Err((Failure::SignedOut, None))
    );
    db(s.paths.local.join("kiro-cli/data.sqlite3"))
        .execute(
            "UPDATE state SET value=?1",
            [json!({"arn":"arn:aws:codewhisperer:other:123:profile/a"}).to_string()],
        )
        .unwrap();
    assert_eq!(s.remote(&one(&s, Kiro)), Err((Failure::BadFormat, None)));
    assert!(f.0.urls.lock().unwrap().is_empty());
}

#[test]
fn retry_header_and_github_identity() {
    let mut res = response(429, json!({}));
    res.retry_after = Some((now() + Span::seconds(70)).to_rfc2822());
    assert_eq!(
        http_failure(Platform::Windows, &res, now()).1,
        Some(Span::seconds(70))
    );
    assert_eq!(
        http_failure(Platform::Mac, &res, now()).1,
        Some(Span::minutes(15))
    );
    res.retry_after = Some("0".into());
    assert_eq!(
        http_failure(Platform::Windows, &res, now()).1,
        Some(Span::minutes(15))
    );
    assert_eq!(
        http_failure(Platform::Mac, &res, now()).1,
        Some(Span::zero())
    );
    let (users, active) = github_users(
        "enterprise:\n  user: nope\ngithub.com:\n  users:\n    a:\n      oauth_token: sample\n    b:\n  user: c\n",
    );
    assert_eq!(users, ["c", "a", "b"]);
    assert_eq!(active.as_deref(), Some("c"));
}

#[test]
fn watch_publishes_changes_and_flushes_on_quit() {
    let tmp = tempfile::tempdir().unwrap();
    let p = paths(&tmp, Platform::NATIVE);
    save(p.home.join(".claude.json"), claude_config("one", 0));
    let s = Sources::new(p, Fixture::default());
    let mut engine = Engine::new(Settings::default(), Default::default());
    let control = engine.control();
    control.send(Action::Wake);
    let mut writer = s.paths.store.writer().unwrap();
    let mut seen = false;
    engine
        .watch(&s, Some(&mut writer), |scheduler, at| {
            if !scheduler.rows(at).is_empty() {
                seen = true;
                control.send(Action::Quit);
            }
        })
        .unwrap();
    assert!(seen);
    assert_eq!(s.paths.store.cache().unwrap().len(), 1);
}

#[test]
fn isolated_offline_host_hides_accounts_and_never_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let p = paths(&tmp, Platform::NATIVE);
    save(p.home.join(".codex/auth.json"), codex_login("private-user"));
    let run = std::process::Command::new(env!("CARGO_BIN_EXE_qk-refresh"))
        .arg("--offline")
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(run.status.success());
    assert!(run.stderr.is_empty());
    let text = std::str::from_utf8(&run.stdout).unwrap();
    let data: Value = serde_json::from_str(text).unwrap();
    assert_eq!(data["rows"].as_array().unwrap().len(), 1);
    assert_eq!(data["rows"][0]["provider"], "codex");
    assert!(
        !text.contains("private-user")
            && !text.contains("example.invalid")
            && !text.contains("sample.")
    );
    assert!(!p.local.exists());
}

#[cfg(unix)]
#[test]
fn app_server_returns_on_matching_reply_and_stalled_process_times_out() {
    use qk_providers::System;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let p = paths(&tmp, Platform::Mac);
    save(p.home.join(".codex/auth.json"), codex_login("u"));
    let script = |name: &str, body: &str| {
        let path = p.home.join(".local/bin").join(name);
        write(&path, format!("#!/bin/sh\n{body}\nsleep 10\n"));
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    };
    script(
        "codex",
        r#"IFS= read -r line && IFS= read -r line && IFS= read -r line || exit 1
printf '%s\n' '{"id":1}' '{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":32,"windowDurationMins":300}}}}'"#,
    );
    script("amp", "");
    let sys = System::default();
    let started = Instant::now();
    assert!(
        sys.run(
            &p,
            Cli {
                name: "amp",
                args: vec![],
                timeout: 1,
                input: None,
                env: vec![]
            }
        )
        .is_none()
    );
    assert!((Duration::from_millis(900)..Duration::from_secs(5)).contains(&started.elapsed()));
    let s = Sources::new(p, sys);
    let account = s
        .scan(Codex, &Settings::new(Platform::Mac), None)
        .remove(0)
        .0;
    let started = Instant::now();
    let reading = s.remote(&account).unwrap();
    assert_eq!(reading.windows[0].used, Some(32.));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn saved_accounts_use_native_credential_policy_and_respect_hidden_rows() {
    for platform in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let p = paths(&tmp, platform);
        let f = Fixture::default();
        let s = Sources::new(p, f.clone());
        let mut settings = Settings::new(platform);
        settings
            .cursor
            .push(Saved::new("other".into(), "Example".into()));
        settings.keys.push(SavedKey {
            provider: Kimi,
            login: Saved::new(SavedKey::id(b"sample-manual", None), "Example".into()),
        });
        for _ in 0..2 {
            let cursors = s.scan(Cursor, &settings, None);
            let extra = cursors.iter().find(|(a, _)| a.id == "other").unwrap();
            assert!(!extra.0.current);
            settings.hidden.insert(extra.0.key(platform));
            let (a, _) = s.scan(Kimi, &settings, None).pop().unwrap();
            assert_eq!(s.remote(&a).unwrap().windows[0].used, Some(25.));
        }
        assert_eq!(
            f.0.saved_reads.load(SeqCst),
            if platform == Platform::Mac { 2 } else { 4 }
        );
        let mut engine = Engine::new(settings, Default::default());
        engine.once(&s, Trigger::Manual, None).unwrap();
        assert!(
            engine
                .scheduler
                .rows(now())
                .iter()
                .all(|r| r.account.id != "other")
        );
        assert!(
            !engine
                .scheduler
                .cache
                .contains_key(&format!("{}:other", Cursor.id(platform)))
        );
    }
}

#[test]
fn file_event_replaces_the_snapshot_without_an_extra_cli_call() {
    let tmp = tempfile::tempdir().unwrap();
    let p = paths(&tmp, Platform::NATIVE);
    save(p.home.join(".claude.json"), claude_config("test", 40));
    fs::create_dir_all(&p.store.claude_live).unwrap();
    let f = Fixture::default();
    let s = Sources::new(p, f.clone());
    let path = s
        .watched()
        .into_iter()
        .find(|(p, _)| *p == Claude)
        .unwrap()
        .1
        .join("test_org.json");
    let mut engine = Engine::new(Settings::default(), Default::default());
    let control = engine.control();
    let mut values = vec![];
    let (done, signal) = std::sync::mpsc::channel();
    let stop = control.clone();
    let timeout = std::thread::spawn(move || {
        if signal.recv_timeout(Duration::from_secs(8)).is_err() {
            stop.send(Action::Quit);
        }
    });
    engine
        .watch(&s, None, |scheduler, at| {
            let Some(row) = scheduler
                .rows(at)
                .into_iter()
                .find(|r| r.account.provider == Claude)
            else {
                return;
            };
            let used = row.reading.unwrap().windows[0].used.unwrap();
            if values.last() == Some(&used) {
                return;
            }
            values.push(used);
            if values.len() == 1 {
                f.0.seconds.store(4, SeqCst);
                save(
                    &path,
                    json!({"version":2,"windows":[{"kind":"five_hour","percentUsed":77}]}),
                );
                control.changed([path.clone(), path.clone()]);
            } else {
                control.send(Action::Quit);
            }
        })
        .unwrap();
    let _ = done.send(());
    timeout.join().unwrap();
    assert_eq!(values, [42., 77.]);
    assert_eq!(f.0.cli.calls.load(SeqCst), 0);
}

#[test]
fn desktop_preferences_preserve_cutoffs_and_clear_disabled_history_under_one_lock() {
    use qk_core::settings::{Language, Seen};
    use qk_core::tokens::Tokens;
    let tmp = tempfile::tempdir().unwrap();
    let paths = paths(&tmp, Platform::NATIVE);
    let src = Sources::new(paths, Fixture::default());
    let mut writer = src.paths.store.writer().unwrap();
    let today = now().with_timezone(&Local).date_naive();
    writer.history.days.entry(today).or_default().insert(
        Claude,
        Tokens {
            new: 120,
            cached: 5,
        },
    );
    writer.save_history().unwrap();
    let stale = writer.settings.clone();
    let mut original = stale.clone();
    original.seen.insert(
        "managed-home".into(),
        serde_json::from_value::<Seen>(json!({"id":"fixture","since":now()})).unwrap(),
    );
    let mut engine = Engine::new(original, Default::default());
    let control = engine.control();
    let mut updated = stale;
    updated.language = Language::Zh;
    updated.counts_tokens = false;
    control.apply(updated);
    control.send(Action::Quit);
    let lock = Mutex::new(&mut writer);
    engine.watch_desktop(&src, &lock, |_, _| {}).unwrap();
    assert!(src.paths.store.writer().is_err());
    let saved = src.paths.store.settings().unwrap();
    assert_eq!(saved.language, Language::Zh);
    assert!(!saved.counts_tokens);
    assert_eq!(saved.seen["managed-home"].id, "fixture");
    for name in ["tokens.json", "tokens.tsv"] {
        assert!(!src.paths.store.support.join(name).exists());
    }
    assert!(writer.write_history(&Stats::default()).is_err());
}

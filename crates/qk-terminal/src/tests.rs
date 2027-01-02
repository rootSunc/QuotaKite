use super::*;
use Provider::*;
use qk_core::model::{Kind, Window};
use qk_core::settings::SavedKey;
use qk_core::store::CredentialId;
use qk_providers::{Cli, Output, Paths, Request, Response};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use turn::Point;

struct Local {
    calls: Arc<AtomicUsize>,
}
impl Backend for Local {
    fn installed(&self, _: &Paths, name: &str) -> bool {
        name == "gh"
    }
    fn run(&self, _: &Paths, cmd: Cli) -> Option<Output> {
        assert_eq!(cmd.name, "gh");
        assert_eq!(
            cmd.args,
            ["auth", "token", "--hostname", "github.com", "--user", "a"]
        );
        Some(Output {
            success: true,
            bytes: b"example-gh\n".to_vec(),
        })
    }
    fn credential(&self, _: &Paths, id: CredentialId) -> Option<String> {
        let cursor = match id {
            CredentialId::Keychain { service, .. } => service.ends_with("-cursor"),
            CredentialId::Windows(s) => s.contains("/cursor/"),
        };
        Some(
            if cursor {
                "sample.eyJzdWIiOiJhIn0.end"
            } else {
                "example-key"
            }
            .into(),
        )
    }
    fn send(&self, r: Request) -> io::Result<Response> {
        assert_eq!(r.url, "https://api.github.com/copilot_internal/user");
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(Response {
            status: 200,
            retry_after: None,
            bytes: json!({"quota_snapshots":{"premium_interactions":{"percent_remaining":60}}})
                .to_string()
                .into_bytes(),
        })
    }
}
fn source(root: &Path, p: Platform) -> (Sources<Local>, Arc<AtomicUsize>) {
    let paths = Paths::new(
        root.join("home"),
        root.join("local"),
        root.join("roaming"),
        p,
    )
    .unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    (
        Sources::new(
            paths,
            Local {
                calls: calls.clone(),
            },
        ),
        calls,
    )
}
fn account(provider: Provider, id: &str) -> Account {
    Account {
        provider,
        id: id.into(),
        label: String::new(),
        current: false,
        home: None,
        desktop: false,
    }
}
fn env<'a>(cmd: &'a Command, key: &str) -> Option<&'a str> {
    cmd.get_envs().find(|(k, _)| *k == key)?.1?.to_str()
}
fn args(cmd: &Command) -> Vec<&str> {
    cmd.get_args().map(|s| s.to_str().unwrap()).collect()
}
#[test]
fn fresh_keys_are_bound_to_service_and_never_appear_in_arguments() {
    for p in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let (s, _) = source(tmp.path(), p);
        for (provider, service, host) in [
            (Kimi, "kimi-code-plan-cn", None),
            (Kimi, "kimi-for-coding", None),
            (OpenCodeGo, "opencode-go", None),
            (GLM, "zai-coding-plan", Some("api.z.ai")),
            (GLM, "zhipuai-coding-plan", Some("open.bigmodel.cn")),
        ] {
            let folder = tmp.path().join(format!("test {service}"));
            let mut cmd = Command::new("opencode");
            let id = SavedKey::id(b"example-key", host);
            let a = account(provider, &id);
            let model = ["-m".into(), format!("{service}/test")];
            launch::variables(&s, &mut cmd, &a, &model, Some(&folder)).unwrap();
            let pt = Point::new("ses_test1234", "");
            launch::configure(
                &mut cmd,
                provider,
                &folder,
                Some(&pt),
                &s.paths.home,
                Language::En,
                p,
            )
            .unwrap();
            assert_eq!(args(&cmd), ["--session", &pt.id]);
            assert_eq!(env(&cmd, "QUOTAKITE_OPEN_CODE_KEY"), Some("example-key"));
            assert_eq!(env(&cmd, "QUOTAKITE_SERVICE"), Some(service));
            assert_eq!(env(&cmd, "QUOTAKITE_RESUME"), Some(pt.id.as_str()));
            let config = env(&cmd, "OPENCODE_CONFIG_CONTENT").unwrap();
            assert!(!config.contains("example-key"));
            let v: Value = serde_json::from_str(config).unwrap();
            assert!(v["plugin"][0].as_str().unwrap().contains("test%20"));
            assert_eq!(
                v["provider"][service]["options"]["apiKey"],
                "{env:QUOTAKITE_OPEN_CODE_KEY}"
            );
            assert!(folder.join("opencode-switch.mjs").is_file());
            assert!(
                launch::variables(
                    &s,
                    &mut Command::new("opencode"),
                    &account(provider, "key-stale"),
                    &model,
                    None
                )
                .is_err()
            );
        }
    }
}

#[test]
fn cursor_subject_and_copilot_user_must_match() {
    for p in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let (s, _) = source(tmp.path(), p);
        let mut cmd = Command::new("agent");
        launch::variables(&s, &mut cmd, &account(Cursor, "a"), &[], None).unwrap();
        assert!(env(&cmd, "CURSOR_AUTH_TOKEN").is_some());
        assert!(s.terminal_token(&account(Cursor, "b")).is_none());
        let mut cmd = Command::new("copilot");
        launch::variables(&s, &mut cmd, &account(Copilot, "a"), &[], None).unwrap();
        assert_eq!(env(&cmd, "COPILOT_GITHUB_TOKEN"), Some("example-gh"));
        assert!(args(&cmd).is_empty());
    }
}

#[test]
fn plugin_and_resume_options_are_scoped_to_the_current_process() {
    for p in [Platform::Mac, Platform::Windows] {
        for provider in [Copilot, Cursor, Antigravity] {
            let tmp = tempfile::tempdir().unwrap();
            let folder = tmp.path();
            let mut cmd = Command::new("app");
            let mut pt = Point::new("example", "test file");
            pt.model = Some("gemini-3".into());
            launch::configure(
                &mut cmd,
                provider,
                folder,
                Some(&pt),
                folder,
                Language::Zh,
                p,
            )
            .unwrap();
            let args = args(&cmd);
            assert!(args.last().unwrap().contains("先核对"));
            if provider == Antigravity {
                assert_eq!(&args[2..5], ["--model", "gemini-3", "--prompt-interactive"]);
                assert_eq!(
                    read(&folder.join("settings.json")).unwrap()["statusLine"]["stack_with_default"],
                    true
                );
            } else {
                let hooks = read(&folder.join("hooks/hooks.json")).unwrap();
                assert_eq!(args[0], "--plugin-dir");
                if provider == Copilot {
                    assert_eq!(&args[2..4], ["--resume=example", "-i"]);
                    let hook = &hooks["hooks"]["agentStop"][0];
                    assert!(hook["bash"].is_string());
                    assert_eq!(hook["powershell"].is_string(), p == Platform::Windows);
                } else {
                    assert_eq!(&args[2..4], ["--resume", "example"]);
                    assert!(hooks["hooks"]["beforeSubmitPrompt"][0]["command"].is_string());
                    integration::set_cursor(
                        p,
                        &folder.join(".cursor/hooks.json"),
                        std::env::current_exe().unwrap().to_str().unwrap(),
                        true,
                    )
                    .unwrap();
                    let mut connected = Command::new("app");
                    launch::configure(
                        &mut connected,
                        Cursor,
                        folder,
                        None,
                        folder,
                        Language::Zh,
                        p,
                    )
                    .unwrap();
                    assert_eq!(connected.get_args().len(), 0);
                    assert_eq!(env(&connected, "QUOTAKITE_CURSOR_SESSION"), folder.to_str());
                }
            }
        }
    }
}

#[test]
fn generic_failure_needs_live_confirmation_despite_a_full_cached_window() {
    let tmp = tempfile::tempdir().unwrap();
    let (s, calls) = source(tmp.path(), Platform::NATIVE);
    let mut w = s.paths.store.writer().unwrap();
    let accounts = [account(Copilot, "a"), account(Copilot, "b")];
    w.settings.update_switching(Copilot, |r| r.enabled = true);
    let now = s.now();
    for (a, n) in accounts.iter().zip([100., 15.]) {
        w.settings.allow_sharing(a);
        w.cache.insert(
            a.key(Platform::NATIVE),
            Reading::new(vec![Window::new(Kind::Monthly, Some(n), None)], now),
        );
    }
    w.save_cache().unwrap();
    let mut point = Point::new("id", "");
    let choose = |point: &Point| {
        policy::destination(
            &s,
            &w.settings,
            &accounts[0],
            &accounts,
            point,
            &Default::default(),
        )
    };
    assert_eq!(choose(&point), None);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    point.explicit = true;
    assert_eq!(choose(&point).as_ref(), Some(&accounts[1]));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

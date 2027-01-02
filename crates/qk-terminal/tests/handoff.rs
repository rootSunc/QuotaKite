use Provider::*;
use qk_core::model::{Account, Platform, Provider};
use qk_core::settings::{Language, Settings};
use qk_terminal::{
    integration,
    live::{Directory, Session},
    policy::{self, Plan},
    turn::Point,
};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

fn account(provider: Provider, id: &str) -> Account {
    Account {
        provider,
        id: id.into(),
        label: String::new(),
        current: id == "a",
        home: None,
        desktop: false,
    }
}

#[test]
fn explicit_selection_and_manual_consent_are_independent() {
    for p in [Platform::Mac, Platform::Windows] {
        let mut settings = Settings::new(p);
        let a = account(Claude, "a");
        let b = Account {
            home: Some("/other".into()),
            ..account(Claude, "b")
        };
        let group = || vec![a.clone(), b.clone()];
        assert_eq!(
            policy::plan(Claude, &settings, || panic!("unnecessary scan")),
            Plan::Original
        );
        settings.select(&b);
        assert_eq!(
            policy::plan(Claude, &settings, group),
            Plan::Selected(b.clone())
        );
        assert_eq!(
            policy::plan(Claude, &settings, || vec![a.clone()]),
            Plan::Missing
        );
        settings.allow_sharing(&a);
        settings.allow_sharing(&b);
        assert_eq!(
            policy::plan(Claude, &settings, group),
            Plan::Managed(b.clone())
        );
        assert_eq!(policy::manual(&settings, &b, &group(), &a.key(p)), Some(&a));
        assert!(
            settings
                .destination(&b, &group(), &Default::default(), true, |_| Some(0.))
                .is_none()
        );
        let stale = Account {
            label: "changed".into(),
            ..b.clone()
        };
        assert!(policy::manual(&settings, &stale, &group(), &a.key(p)).is_none());
        settings.forget(&a);
        assert!(policy::manual(&settings, &b, &group(), &a.key(p)).is_none());
    }
}

#[test]
fn desktop_aliases_and_cross_service_destinations_are_excluded() {
    let mut s = Settings::default();
    let desktop = Account {
        desktop: true,
        ..account(Cursor, "a")
    };
    let other = account(Cursor, "b");
    s.allow_sharing(&desktop);
    s.allow_sharing(&other);
    assert_eq!(
        policy::plan(Cursor, &s, || vec![desktop, other]),
        Plan::Original
    );
    let a = account(GLM, "key-a@api.z.ai");
    let b = account(GLM, "key-b@open.bigmodel.cn");
    for account in [&a, &b] {
        s.allow_sharing(account)
    }
    s.select(&a);
    assert_eq!(
        policy::plan(GLM, &s, || vec![a.clone(), b.clone()]),
        Plan::Selected(a.clone())
    );
    assert!(!policy::matches(&a, "zhipuai-coding-plan"));
    assert!(policy::matches(&b, "zhipuai-coding-plan"));
    assert!(!policy::matches(&a, "kimi-for-coding"));
    assert!(policy::matches(
        &account(Kimi, "key-sample"),
        "kimi-for-coding"
    ));
    assert!(!account(Claude, "a").can_continue(&account(Claude, "b")));
}

#[test]
fn only_resume_transcripts_inside_the_selected_account() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let id = Uuid::new_v4().to_string();
    for (provider, file) in [
        (Claude, format!(".claude/projects/demo/{id}.jsonl")),
        (Codex, format!(".codex/sessions/log-{id}.jsonl")),
        (
            Antigravity,
            format!(
                ".gemini/antigravity-cli/brain/{id}/.system_generated/logs/transcript_full.jsonl"
            ),
        ),
    ] {
        let file = home.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "").unwrap();
        let a = account(provider, "a");
        let point = Point::new(&id, file.to_str().unwrap());
        for p in [Platform::Mac, Platform::Windows] {
            assert!(point.valid(&a, home, p), "{provider:?} {p:?}");
            assert!(!point.valid(&a, &home.join("other"), p));
            assert!(!Point::new(&Uuid::new_v4().to_string(), &point.path).valid(&a, home, p));
        }
        #[cfg(unix)]
        {
            let outside = home.join(file.file_name().unwrap());
            fs::rename(&file, &outside).unwrap();
            std::os::unix::fs::symlink(&outside, &file).unwrap();
            assert!(!point.valid(&a, home, Platform::Mac));
            assert!(!point.valid(&a, home, Platform::Windows));
        }
    }
    assert!(Point::new(&id, "").valid(&account(Cursor, "a"), home, Platform::Mac));
    assert!(!Point::new(&id, "log").valid(&account(Copilot, "a"), home, Platform::Mac));
    for name in [
        "ses_123",
        "ses_../../log",
        "ses_long_example",
        "ses_12345678\n",
    ] {
        assert!(!Point::new(name, "").valid(&account(Kimi, "a"), home, Platform::Mac));
    }
}

#[test]
fn session_options_are_bound_to_the_turn_and_only_one_target() {
    for platform in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = Directory {
            root: tmp.path().into(),
            platform,
        };
        let mut s = Settings::new(platform);
        let accounts = ["a", "b", "c"].map(|id| account(Copilot, id));
        for a in &accounts {
            s.allow_sharing(a)
        }
        let mut session = Session {
            token: Uuid::new_v4(),
            provider: Copilot,
            source: accounts[0].key(platform),
            project: "demo".into(),
            pid: std::process::id(),
            busy: true,
        };
        dir.publish(&session).unwrap();
        let options = dir.options(&s, &accounts);
        assert_eq!(options.len(), 2);
        assert!(options[0].label(Language::Zh).ends_with("本轮后接续"));
        assert!(dir.perform(&options[1]));
        assert!(!dir.perform(&options[0]));
        session.busy = false;
        dir.publish(&session).unwrap();
        let cancel = dir.options(&s, &accounts);
        assert_eq!(cancel.len(), 1);
        assert!(cancel[0].cancel);
        dir.cancel_involving(&options[1].destination);
        assert!(!dir.perform(&cancel[0]));
        dir.remove(session.token);
        session.token = Uuid::new_v4();
        dir.publish(&session).unwrap();
        assert!(!dir.perform(&options[1]));
        assert!(
            dir.options(&s, &accounts)[0]
                .label(Language::En)
                .ends_with("Continue")
        );
        dir.remove(session.token);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}

#[test]
fn profile_edit_is_reversible_and_refuses_ambiguous_markers() {
    for p in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("profile");
        let binary = "/app/it's here";
        let original = "# user\n";
        let block = integration::block(p, binary);
        let merged = format!("{original}{block}# after");
        assert_eq!(integration::installed(p, &merged), (true, false));
        assert_eq!(
            integration::installed(p, &merged.replace("# v2", "# v1")),
            (true, true)
        );
        assert_eq!(
            integration::edit(p, &merged, binary, false).unwrap(),
            "# user\n# after"
        );
        assert!(integration::edit(p, &(merged + &block), binary, false).is_err());
        let bytes = if p == Platform::Windows {
            "\u{feff}原始设置"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        } else {
            original.as_bytes().to_owned()
        };
        fs::write(&file, &bytes).unwrap();
        for install in [true, true, false] {
            integration::set_profile(p, &file, binary, install).unwrap()
        }
        assert_eq!(fs::read(file).unwrap(), bytes);
    }
}

#[test]
fn cursor_hook_edits_preserve_unrelated_commands() {
    for p in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("hooks.json");
        let binary = "/app/hook";
        let original = json!({"version":1,"hooks":{"stop":[{"command":"existing"}]},"other":true});
        fs::write(&file, original.to_string()).unwrap();
        for install in [true, true, false] {
            integration::set_cursor(p, &file, binary, install).unwrap();
            assert_eq!(integration::connected(p, &file, binary), install);
            let value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert_eq!(
                value["hooks"]["stop"].as_array().unwrap().len(),
                if install { 2 } else { 1 }
            );
            if !install {
                assert_eq!(value, original)
            }
        }
        for bad in [r#"{"version":2}"#, r#"{"hooks":{"stop":42}}"#, "invalid"] {
            fs::write(&file, bad).unwrap();
            assert!(integration::set_cursor(p, &file, binary, true).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), bad)
        }
    }
}

#[test]
fn foreground_hooks_serialize_concurrent_events_and_scope_cursor_callbacks() {
    use qk_terminal::turn::{Phase, Turn};
    use std::io::Write;
    use std::process::{Command, Stdio};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let id = Uuid::new_v4().to_string();
    let event = json!({"sessionId":id, "cwd":dir, "conversation_id":id});
    let hook = |name: &str, connected: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_qk-terminal"));
        cmd.args(["--quota-hook", name])
            .env("QUOTAKITE_SESSION", dir)
            .env("QUOTAKITE_CWD", dir)
            .env_remove("QUOTAKITE_CURSOR_SESSION");
        if connected {
            cmd.env("QUOTAKITE_CURSOR_SESSION", dir);
        }
        let mut child = cmd.stdin(Stdio::piped()).spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(event.to_string().as_bytes())
            .unwrap();
        child
    };
    let marker = || {
        let value = serde_json::from_slice(&fs::read(dir.join("turn")).unwrap()).unwrap();
        Turn::decode(Platform::NATIVE, &value).unwrap()
    };
    let mut prompt = hook("userPromptSubmitted", false);
    let mut start = hook("sessionStart", false);
    assert!(start.wait().unwrap().success() && prompt.wait().unwrap().success());
    let first = marker();
    assert_eq!(first.phase, Phase::Working);
    assert!(hook("agentStop", false).wait().unwrap().success());
    let ready = marker();
    assert_eq!(ready.phase, Phase::Ready);
    assert_eq!(ready.token, first.token);
    assert!(
        hook("cursor-beforeSubmitPrompt", false)
            .wait()
            .unwrap()
            .success()
    );
    assert_eq!(marker(), ready);
    assert!(
        hook("cursor-beforeSubmitPrompt", true)
            .wait()
            .unwrap()
            .success()
    );
    assert_ne!(marker().token, ready.token);
}

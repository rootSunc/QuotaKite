//! Build both reference drivers with benches/run.py --smoke before this suite.
use qk_core::model::{Account, Platform, Provider};
use qk_core::settings::Settings;
use qk_terminal::{
    integration,
    live::{Directory, Session},
    policy,
    turn::{Phase, Point, Turn},
};
use serde_json::{Value, json};
use std::process::Command;

fn replay(p: Platform, mut cmd: Command) {
    let temp = tempfile::tempdir().unwrap();
    let dir = Directory {
        root: temp.path().into(),
        platform: p,
    };
    let accounts = ["a", "b"].map(|id| Account {
        provider: Provider::Claude,
        id: id.into(),
        label: String::new(),
        current: id == "a",
        home: Some(id.into()),
        desktop: false,
    });
    let mut settings = Settings::new(p);
    for a in &accounts {
        settings.allow_sharing(a)
    }
    let mut marker = Turn::new(Point::new("example", "mock/log"), Phase::Retrying);
    marker.turn_id = Some("abc".into());
    marker.model_error_at = Some(123.25);
    marker.point.model = Some("gemini-3".into());
    let session = Session {
        token: marker.token,
        provider: Provider::Claude,
        source: accounts[0].key(p),
        project: "sample".into(),
        pid: std::process::id(),
        busy: true,
    };
    dir.publish(&session).unwrap();
    std::fs::write(dir.root.join("marker"), marker.encode(p).to_string()).unwrap();
    let output = cmd
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .arg(&dir.root)
        .args(["--compat", "terminal"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let native: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(native["wrapper"], integration::block(p, "/app/it's here"));
    assert_eq!(Turn::decode(p, &native["marker"]), Some(marker.clone()));
    assert_eq!(dir.requested(marker.token), Some(accounts[1].key(p)));
    let choices = dir.options(&settings, &accounts);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].session.project, "native");
    assert!(!choices[0].session.busy && choices[0].cancel && dir.perform(&choices[0]));
    assert_eq!(dir.requested(marker.token), None);
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../benches/fixtures/terminal.json")).unwrap();
    let commands = fixtures["commands"].as_array().unwrap();
    assert_eq!(commands.len(), native["commands"].as_array().unwrap().len());
    for (i, v) in commands.iter().enumerate() {
        let args: Vec<String> = serde_json::from_value(v["args"].clone()).unwrap();
        let resolved = policy::provider(v["name"].as_str().unwrap(), &args);
        let allowed = resolved.is_some_and(|provider| {
            policy::eligible(provider, &args, |key| {
                v["env"][key].as_str().map(|s| !s.is_empty())
            })
        });
        let id = resolved
            .map(|p| p.id(Platform::Mac).to_ascii_lowercase())
            .unwrap_or_default();
        assert_eq!(
            json!([id, allowed]),
            native["commands"][i],
            "command {i} {v}"
        );
    }
    let root = Point {
        explicit: true,
        ..Point::new("main", "log")
    };
    let mut turn: Option<Turn> = None;
    let steps = fixtures["steps"].as_array().unwrap();
    assert_eq!(steps.len(), native["steps"].as_array().unwrap().len());
    for (i, step) in steps.iter().enumerate() {
        let data = &step["data"];
        let last = turn.as_ref().map(|t| t.token);
        turn = match step["name"].as_str().unwrap() {
            "clear" => None,
            "codex" => Turn::codex(data, &root, turn),
            "tail" => Some(
                turn.unwrap()
                    .completion(p, data.as_str().unwrap().as_bytes()),
            ),
            name => Turn::hook(
                p,
                (name != "claude").then_some(name),
                data,
                "/project",
                turn,
            ),
        };
        let result = turn.as_ref().map_or(Value::Null, |t| {
            let mut value = t.encode(p);
            value[if p == Platform::Mac { "token" } else { "Token" }] =
                json!(last == Some(t.token));
            value
        });
        assert_eq!(result, native["steps"][i], "step {i} {step}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires Swift release driver"]
fn swift_terminal() {
    replay(Platform::Mac, Command::new("target/p0/swift-replay"))
}
#[test]
#[ignore = "requires .NET release driver"]
fn dotnet_terminal() {
    let mut cmd = Command::new("dotnet");
    cmd.arg("benches/dotnet/bin/Release/net10.0/Replay.dll");
    replay(Platform::Windows, cmd);
}

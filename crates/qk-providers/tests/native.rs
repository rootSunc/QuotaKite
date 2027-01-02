use qk_core::model::{Platform, Provider, Time};
use qk_providers::parse::Parser;
use serde_json::{Value, json};
use std::process::Command;

fn seconds(t: Time) -> f64 {
    t.timestamp_micros() as f64 / 1e6
}
fn parse(p: Parser, case: &Value) -> Value {
    let at = Time::from_timestamp(1798200000, 0).unwrap();
    let v = &case["value"];
    let result = match case["source"].as_str().unwrap() {
        "cache" => p.claude_cache(v, case["account"].as_str().unwrap()),
        "tail" => p.codex_tail(v.as_str().unwrap().as_bytes()),
        "command" => p.grok_command(v, at),
        name => p.parse(Provider::parse(Platform::Mac, name).unwrap(), v, at),
    };
    let Some(r) = result else { return Value::Null };
    let windows: Vec<_> = r
        .windows
        .iter()
        .map(|w| json!([w.kind, w.group, w.used, w.resets_at.map(seconds), w.credits]))
        .collect();
    json!([r.plan, seconds(r.at), windows])
}
fn cases() -> Vec<Value> {
    serde_json::from_str(include_str!("../../../benches/fixtures/providers.json")).unwrap()
}
#[test]
fn positive_and_negative_cases_for_every_provider() {
    let all = cases();
    for &provider in Provider::ALL {
        let cases: Vec<_> = all
            .iter()
            .filter(|v| v["source"] == provider.id(Platform::Mac))
            .map(|v| parse(Parser(Platform::NATIVE), v))
            .collect();
        assert!(
            cases.iter().any(Value::is_null) && cases.iter().any(Value::is_array),
            "{provider:?}"
        );
    }
}
fn equivalent(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| equivalent(x, y))
        }
        (Value::Number(a), Value::Number(b)) => {
            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-6
        }
        _ => a == b,
    }
}
fn compare(platform: Platform, mut cmd: Command) {
    let output = cmd
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(["benches/fixtures", "--compat", "providers"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let native: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    let cases = cases();
    assert_eq!(native.len(), cases.len());
    for (i, (case, reference)) in cases.iter().zip(native).enumerate() {
        let result = parse(Parser(platform), case);
        assert!(
            equivalent(&result, &reference),
            "fixture {i} {case}: {result} vs {reference}"
        );
    }
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires the Swift replay driver"]
fn swift_providers() {
    compare(Platform::Mac, Command::new("target/p0/swift-replay"))
}
#[test]
#[ignore = "requires the .NET replay driver"]
fn dotnet_providers() {
    let mut cmd = Command::new("dotnet");
    cmd.arg("benches/dotnet/bin/Release/net10.0/Replay.dll");
    compare(Platform::Windows, cmd);
}

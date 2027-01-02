//! Opt-in command-line host. Never print account identities or raw responses.
use chrono::{Local, Utc};
use qk_core::model::{Failure, Platform, Time};
use qk_core::scheduler::{Scheduler, Trigger};
use qk_core::settings::Language;
use qk_core::tokens::{LogRoots, Stats, TokenEngine};
use qk_providers::engine::{Action, Engine};
use qk_providers::{Backend, Cli, Output, Paths, Request, Response, Sources, System};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

struct LocalOnly;
impl Backend for LocalOnly {
    fn installed(&self, _: &Paths, _: &str) -> bool {
        false
    }
    fn credential(&self, _: &Paths, _: qk_core::store::CredentialId) -> Option<String> {
        None
    }
    fn run(&self, _: &Paths, _: Cli) -> Option<Output> {
        None
    }
    fn send(&self, _: Request) -> io::Result<Response> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
fn message(f: Failure, language: Language) -> String {
    use Failure::*;
    let zh = language == Language::Zh;
    let (en, cn) = match f {
        MissingTool(name) => {
            return if zh {
                format!("未找到 {name} 命令")
            } else {
                format!("{name} command not found")
            };
        }
        Renew(name) => {
            return if zh {
                format!("打开 {name} 后更新")
            } else {
                format!("Open {name} to update")
            };
        }
        Status(status) => {
            return if zh {
                format!("服务返回 {status}")
            } else {
                format!("Server returned {status}")
            };
        }
        SignedOut => ("Signed out, please sign in again", "登录已失效，请重新登录"),
        Failed | QueryFailed => (
            "Check failed, you may need to sign in again",
            "查询失败，可能需要重新登录",
        ),
        Timeout => ("Check timed out", "查询超时"),
        BadFormat => ("Unexpected response format", "返回格式有变化"),
        Offline => ("offline", "网络不可用"),
        Limited => ("Usage endpoint is rate limited", "额度接口限流中"),
        TooFrequent => ("Too many checks", "查询过于频繁"),
        NoCopilot => ("No Copilot on this account", "该账户没有 Copilot"),
        NoPlan => ("No quota plan on this account", "该账户没有额度套餐"),
        TokensOnly => (
            "Quota not available yet, token usage only",
            "暂不支持额度，只有 Token 用量",
        ),
    };
    (if zh { cn } else { en }).into()
}
fn snapshot(s: &Scheduler, at: Time) -> Value {
    let rows: Vec<_> = s
        .rows(at)
        .into_iter()
        .map(|r| {
            let reading = r.reading.map(|v| {
                let windows: Vec<_> = v
                    .windows
                    .iter()
                    .map(|w| {
                        json!({
                            "kind": w.kind, "group": w.group, "used": w.used,
                            "resetsAt": w.resets_at, "credits": w.credits
                        })
                    })
                    .collect();
                json!({"at": v.at, "plan": v.plan, "windows": windows})
            });
            json!({
                "provider": r.account.provider.id(Platform::Mac),
                "active": r.active,
                "stale": r.stale,
                "reading": reading,
                "error": r.error.map(|e| message(e, s.settings.language))
            })
        })
        .collect();
    json!({"rows":rows})
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let usage = "qk-refresh --live [--save] [--watch | --tokens] | --offline ROOT
Refresh live or read an offline profile. Only --save writes QuotaKite data.
实时刷新或离线读取指定目录。仅 --save 会写入 QuotaKite 数据。";
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        println!("{usage}");
        return Ok(());
    }
    if let [option, dir] = args.as_slice()
        && option == "--offline"
    {
        let root = PathBuf::from(dir);
        if !root.is_dir() {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        }
        let sources = Sources::new(
            Paths::new(
                root.join("home"),
                root.join("local"),
                root.join("roaming"),
                Platform::NATIVE,
            )?,
            LocalOnly,
        );
        let store = &sources.paths.store;
        let mut engine = Engine::new(store.settings()?, store.cache()?);
        engine.local(&sources);
        println!("{}", snapshot(&engine.scheduler, Utc::now()));
        return Ok(());
    }
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if !has("--live")
        || (has("--watch") && has("--tokens"))
        || args
            .iter()
            .any(|s| !matches!(s.as_str(), "--live" | "--tokens" | "--save" | "--watch"))
    {
        return Err(usage.into());
    }
    let sources = Sources::new(Paths::native()?, System::default());
    let store = &sources.paths.store;
    let mut writer = has("--save").then(|| store.writer()).transpose()?;
    let mut engine = Engine::new(store.settings()?, store.cache()?);
    if has("--watch") {
        let control = engine.control();
        let stop = control.clone();
        std::thread::spawn(move || {
            for line in io::stdin().lock().lines().map_while(Result::ok) {
                let action = match line.trim() {
                    "open" => Action::Open,
                    "refresh" => Action::Manual,
                    "wake" => Action::Wake,
                    "quit" => break,
                    _ => continue,
                };
                control.send(action);
            }
            control.send(Action::Quit);
        });
        let mut last = Value::Null;
        engine.watch(&sources, writer.as_mut(), |s, at| {
            let next = snapshot(s, at);
            if next != last {
                if writeln!(io::stdout(), "{next}").is_err() {
                    stop.send(Action::Quit)
                }
                last = next;
            }
        })?;
    } else {
        engine.once(&sources, Trigger::Manual, writer.as_mut())?;
        let mut result = snapshot(&engine.scheduler, Utc::now());
        if has("--tokens") && engine.scheduler.settings.counts_tokens {
            let now = Utc::now();
            let roots = LogRoots::profile(&sources.paths.home, store)?;
            let mut feeds = sources.token_feeds();
            let mut tokens = TokenEngine::new(Platform::NATIVE, now);
            let mut stats: Stats;
            let (report, history) = if let Some(w) = writer.as_mut() {
                (
                    w.refresh_tokens(&mut tokens, now, &roots, &mut feeds, || false)?,
                    &w.history,
                )
            } else {
                stats = store.history()?;
                (
                    tokens.refresh(now, &roots, &mut stats, &mut feeds, || false, |_| Ok(()))?,
                    &stats,
                )
            };
            result["tokens"] = json!({"today":history.total(now.with_timezone(&Local).date_naive(),1,None).total(),
                "geminiFailed":report.gemini_error.is_some(),"cursorFailed":report.official_error.is_some()});
        }
        println!("{result}");
    }
    Ok(())
}

use super::*;
use Provider::*;
use integration::{CURSOR_EVENTS, command, ps_quote, quote};
use std::process::Command;
use turn::Point;

pub(crate) fn prompt(l: Language) -> &'static str {
    text(
        l,
        "Check the current state and tool results first. Continue unfinished work on the current task. If complete, summarize and wait. Do not repeat completed actions. Ask if the outcome of an irreversible action is unclear.",
        "先核对当前状态和工具结果，继续当前任务中未完成的部分。若已完成，请总结并等待。不要重复已完成的操作。若无法确认不可逆操作的结果，请先询问。",
    )
}

fn file_uri(path: &Path) -> io::Result<String> {
    use std::fmt::Write;
    let path = path.to_str().ok_or_else(invalid)?.replace('\\', "/");
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    let mut uri = String::from(if path.starts_with("//") {
        "file:"
    } else if path.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            uri.push(b as char)
        } else {
            write!(uri, "%{b:02X}").unwrap()
        }
    }
    Ok(uri)
}

/// All injected credentials are process-local. The plugin and config contain
/// only the environment variable name, never the key itself.
pub(crate) fn variables<B: Backend>(
    sources: &Sources<B>,
    cmd: &mut Command,
    account: &Account,
    args: &[String],
    managed: Option<&Path>,
) -> io::Result<()> {
    if !account.is_terminal() {
        return Err(invalid());
    }
    let credential = || sources.terminal_token(account).ok_or_else(invalid);
    match account.provider {
        Claude | Codex => {
            if let Some(home) = &account.home {
                cmd.env(
                    if account.provider == Claude {
                        "CLAUDE_CONFIG_DIR"
                    } else {
                        "CODEX_HOME"
                    },
                    home,
                );
            }
        }
        Antigravity => {
            cmd.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
            if let Some(home) = &account.home {
                cmd.env("HOME", home)
                    .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "true");
                if sources.paths.platform() == Platform::Windows {
                    cmd.env("USERPROFILE", home);
                }
            }
        }
        Copilot => {
            cmd.env("COPILOT_GITHUB_TOKEN", credential()?);
        }
        Cursor => {
            cmd.env("CURSOR_AUTH_TOKEN", credential()?);
        }
        Kimi | GLM | OpenCodeGo => {
            let service = policy::service(args)
                .filter(|s| policy::matches(account, s))
                .ok_or_else(invalid)?;
            let mut opts = json!({"apiKey":"{env:QUOTAKITE_OPEN_CODE_KEY}"});
            let url = match service {
                "zai-coding-plan" => Some("https://api.z.ai/api/coding/paas/v4"),
                "zhipuai-coding-plan" => Some("https://open.bigmodel.cn/api/coding/paas/v4"),
                "kimi-code-plan-cn" | "kimi-for-coding" => Some("https://api.kimi.com/coding/v1"),
                _ => None,
            };
            if let Some(url) = url {
                opts["baseURL"] = json!(url)
            }
            let mut config = json!({"provider":{(service):{"options":opts}}});
            cmd.env("QUOTAKITE_OPEN_CODE_KEY", credential()?);
            if let Some(folder) = managed {
                let plugin = folder.join("opencode-switch.mjs");
                write(
                    &plugin,
                    include_bytes!("../../../shared/opencode-switch.mjs"),
                    false,
                )?;
                config["plugin"] = json!([file_uri(&plugin)?]);
                cmd.env("QUOTAKITE_HOOK", std::env::current_exe()?)
                    .env("QUOTAKITE_SERVICE", service);
            }
            cmd.env("OPENCODE_CONFIG_CONTENT", config.to_string());
        }
        _ => return Err(invalid()),
    }
    Ok(())
}
pub(crate) fn configure(
    cmd: &mut Command,
    p: Provider,
    folder: &Path,
    from: Option<&Point>,
    home: &Path,
    lang: Language,
    platform: Platform,
) -> io::Result<()> {
    let prompt = prompt(lang);
    if p.uses_open_code() {
        if let Some(pt) = from {
            cmd.env("QUOTAKITE_RESUME", &pt.id)
                .env("QUOTAKITE_PROMPT", prompt)
                .args(["--session", &pt.id]);
        }
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let binary = exe.to_str().ok_or_else(invalid)?;
    let shell = quote(&if platform == Platform::Mac {
        binary.to_owned()
    } else {
        binary.replace('\\', "/")
    });
    let save = |name: &str, v: Value| write(&folder.join(name), &serde_json::to_vec(&v)?, false);
    let mut hooks = json!({});
    if p == Claude {
        for event in [
            "SessionStart",
            "UserPromptSubmit",
            "Stop",
            "StopFailure",
            "Interrupt",
        ] {
            hooks[event] =
                json!([{"hooks":[{"type":"command","command":format!("{shell} --quota-hook")}]}]);
        }
        save("hooks.json", json!({"hooks":hooks}))?;
        cmd.arg("--settings").arg(folder.join("hooks.json"));
        if let Some(pt) = from {
            cmd.args(["--resume", &pt.path, "--fork-session", prompt]);
        }
        return Ok(());
    }
    let host = command(platform, binary);
    if p == Antigravity {
        save(
            "settings.json",
            json!({"statusLine":{"type":"command","command":format!("{host} --quota-hook agy"),"stack_with_default":true}}),
        )?;
        cmd.arg("--settings").arg(folder.join("settings.json"));
        if let Some(pt) = from {
            if let Some(model) = pt
                .model
                .as_ref()
                .filter(|s| Reading::model_group(s).is_some())
            {
                cmd.args(["--model", model]);
            }
            let path = &pt.path;
            let read = if lang == Language::Zh {
                format!("请先读取上一段对话记录 {path} 了解上下文。")
            } else {
                format!("Read the previous conversation transcript at {path} for context. ")
            };
            cmd.arg("--prompt-interactive").arg(read + prompt);
        }
        return Ok(());
    }
    let cursor = p == Cursor;
    if cursor && integration::connected(platform, &home.join(".cursor/hooks.json"), binary) {
        cmd.env("QUOTAKITE_CURSOR_SESSION", folder);
    } else {
        let events: &[&str] = if cursor {
            &CURSOR_EVENTS
        } else {
            &[
                "sessionStart",
                "userPromptSubmitted",
                "errorOccurred",
                "agentStop",
                "sessionEnd",
            ]
        };
        for event in events {
            let mut item = if cursor {
                json!({"command":format!("{host} --quota-hook {event}")})
            } else {
                json!({"type":"command","bash":format!("{shell} --quota-hook {event}")})
            };
            if !cursor && platform == Platform::Windows {
                item["powershell"] = json!(format!("& {} --quota-hook {event}", ps_quote(binary)))
            }
            hooks[*event] = json!([item]);
        }
        save(
            if cursor {
                ".cursor-plugin/plugin.json"
            } else {
                "plugin.json"
            },
            json!({"name":"quotakite-switch","version":"1.0.0","hooks":"./hooks/hooks.json"}),
        )?;
        save("hooks/hooks.json", json!({"version":1,"hooks":hooks}))?;
        cmd.arg("--plugin-dir").arg(folder);
    }
    if let Some(pt) = from {
        if cursor {
            cmd.args(["--resume", &pt.id, prompt]);
        } else {
            cmd.arg(format!("--resume={}", pt.id)).args(["-i", prompt]);
        }
    }
    Ok(())
}

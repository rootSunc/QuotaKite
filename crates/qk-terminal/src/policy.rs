use super::*;
use Provider::*;
use std::collections::BTreeSet;

pub const COMMANDS: [&str; 7] = [
    "claude",
    "codex",
    "agent",
    "cursor-agent",
    "copilot",
    "agy",
    "opencode",
];

pub fn service(args: &[String]) -> Option<&str> {
    let [flag, model] = args else { return None };
    let (id, model) = model.split_once('/')?;
    (matches!(flag.as_str(), "-m" | "--model")
        && !model.is_empty()
        && !model.contains('/')
        && model_provider(id).is_some())
    .then_some(id)
}
fn model_provider(id: &str) -> Option<Provider> {
    match id {
        "opencode-go" => Some(OpenCodeGo),
        "kimi-code-plan-cn" | "kimi-for-coding" => Some(Kimi),
        "zai-coding-plan" | "zhipuai-coding-plan" => Some(GLM),
        _ => None,
    }
}
pub fn matches(a: &Account, id: &str) -> bool {
    model_provider(id) == Some(a.provider)
        && (a.provider != GLM
            || matches!(
                (a.id.split_once('@').map(|x| x.1), id),
                (Some("api.z.ai"), "zai-coding-plan")
                    | (Some("open.bigmodel.cn"), "zhipuai-coding-plan")
            ))
}
pub fn provider(name: &str, args: &[String]) -> Option<Provider> {
    match name {
        "claude" => Some(Claude),
        "codex" => Some(Codex),
        "agent" | "cursor-agent" => Some(Cursor),
        "copilot" => Some(Copilot),
        "agy" => Some(Antigravity),
        "opencode" => model_provider(service(args)?),
        _ => None,
    }
}

/// A present session marker prevents recursion even when the value is empty.
pub fn eligible(p: Provider, args: &[String], variable: impl Fn(&str) -> Option<bool>) -> bool {
    if variable("QUOTAKITE_SESSION").is_some() {
        return false;
    }
    let overrides: &[&str] = match p {
        Claude => &[
            "CLAUDE_CONFIG_DIR",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CODE_USE_FOUNDRY",
        ],
        Codex => &[
            "CODEX_HOME",
            "CODEX_API_KEY",
            "OPENAI_API_KEY",
            "OPENAI_BASE_URL",
            "CODEX_ACCESS_TOKEN",
        ],
        Cursor => &[
            "CURSOR_API_KEY",
            "CURSOR_AUTH_TOKEN",
            "CURSOR_API_ENDPOINT",
            "CURSOR_API_URL",
            "CURSOR_CONFIG_DIR",
            "GROK_BUILD_AUTH_TOKEN",
            "GROK_BUILD_API_KEY",
            "GROK_BUILD_API_ENDPOINT",
        ],
        Copilot => &[
            "COPILOT_HOME",
            "COPILOT_GITHUB_TOKEN",
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_HOST",
            "GH_CONFIG_DIR",
            "COPILOT_PROVIDER_BASE_URL",
            "COPILOT_PROVIDERS_CONFIG",
            "COPILOT_PROVIDER_API_KEY",
            "COPILOT_API_URL",
            "COPILOT_PROVIDER_BEARER_TOKEN",
            "COPILOT_PROVIDER_API_KEY_COMMAND",
            "COPILOT_OFFLINE",
        ],
        Antigravity => &[
            "AGY_CLI_FORCE_FILE_TOKEN_STORAGE",
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_APPLICATION_CREDENTIALS",
        ],
        Kimi | GLM | OpenCodeGo => &[
            "OPENCODE_CONFIG_CONTENT",
            "OPENCODE_CONFIG",
            "OPENCODE_CONFIG_DIR",
            "OPENCODE_AUTH_CONTENT",
            "OPENCODE_API_KEY",
            "OPENCODE_GO_API_KEY",
            "KIMI_API_KEY",
            "ZHIPU_API_KEY",
            "ZAI_API_KEY",
        ],
        _ => return false,
    };
    if overrides.iter().any(|key| variable(key) == Some(true)) {
        return false;
    }
    if p.uses_open_code() {
        return provider("opencode", args) == Some(p);
    }
    args.is_empty()
        || matches!(p, Claude | Codex | Cursor)
            && matches!(args,[s] if s.contains(' ') && !s.starts_with('-'))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    Original,
    Selected(Account),
    Managed(Account),
    Missing,
}

pub fn plan(p: Provider, s: &Settings, discover: impl FnOnce() -> Vec<Account>) -> Plan {
    let id = p.id(s.platform());
    let manual = s.terminal_defaults.contains_key(id);
    let prefix = format!("{id}:");
    if !manual
        && s.terminal_accounts
            .iter()
            .filter(|k| k.starts_with(&prefix))
            .take(2)
            .count()
            < 2
    {
        return Plan::Original;
    }
    let group = discover();
    let Some(start) = group
        .iter()
        .find(|a| a.provider == p && a.is_terminal() && s.active(a))
    else {
        return if manual {
            Plan::Missing
        } else {
            Plan::Original
        };
    };
    let allowed = s.approved(p, &group);
    if allowed.contains(&start) && allowed.iter().any(|a| start.can_continue(a)) {
        Plan::Managed(start.clone())
    } else if manual || matches!(p, Claude | Codex) {
        Plan::Selected(start.clone())
    } else {
        Plan::Original
    }
}

pub fn manual<'a>(
    s: &Settings,
    current: &Account,
    accounts: &'a [Account],
    key: &str,
) -> Option<&'a Account> {
    let group = s.approved(current.provider, accounts);
    if !group.contains(&current) {
        return None;
    }
    group
        .into_iter()
        .find(|a| a.key(s.platform()) == key && current.can_continue(a))
}

pub(crate) fn destination<B: Backend>(
    sources: &Sources<B>,
    s: &Settings,
    current: &Account,
    group: &[Account],
    point: &turn::Point,
    visited: &BTreeSet<String>,
) -> Option<Account> {
    let cache = sources.paths.store.cache().unwrap_or_default();
    s.destination(current, group, visited, point.explicit, |a| {
        let quota =
            |r: &Reading| r.handoff_usage(sources.now(), a.provider, point.model.as_deref());
        // Generic failures need live confirmation, except a fresh full Claude or Codex window.
        if a != current || matches!(a.provider, Claude | Codex) {
            let local = sources.local(a, s, None);
            let latest = local
                .as_ref()
                .into_iter()
                .chain(cache.get(&a.key(s.platform())))
                .max_by_key(|r| r.at);
            if let Some(value) = latest.and_then(quota)
                && (a != current || value == 100.)
            {
                return Some(value);
            }
        }
        sources.remote(a).ok().as_ref().and_then(quota)
    })
    .cloned()
}

use super::*;
use Provider::*;
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use chrono::Local;
use parse::json;
use qk_core::settings::{Language, SavedKey};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path};
use std::time::Duration;

pub(super) fn read(path: impl AsRef<Path>) -> Value {
    fs::read(path).ok().map_or(Value::Null, |b| json(&b))
}
fn modified(path: &Path) -> Option<Time> {
    Some(fs::metadata(path).ok()?.modified().ok()?.into())
}

fn files(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
fn database(path: &Path) -> Option<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    db.busy_timeout(Duration::from_millis(250)).ok()?;
    Some(db)
}
fn first(path: &Path, sql: &str, key: &str) -> Option<String> {
    database(path)?
        .query_row(sql, [key], |r| {
            Ok(String::from_utf8_lossy(r.get_ref(0)?.as_bytes()?).into_owned())
        })
        .ok()
}
fn item(path: &Path, key: &str) -> Option<String> {
    first(path, "SELECT value FROM ItemTable WHERE key=?1", key)
}
pub(super) fn claims(token: &str) -> Value {
    let mut parts = token.split('.');
    if let (Some(_), Some(body), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
        && let Ok(b) = BASE64_URL_SAFE_NO_PAD.decode(body.trim_end_matches('='))
    {
        return json(&b);
    }
    Value::Null
}
fn account(p: Provider, id: &str, label: &str) -> Account {
    Account {
        provider: p,
        id: id.to_owned(),
        label: label.to_owned(),
        current: true,
        home: None,
        desktop: false,
    }
}

pub fn github_users(text: &str) -> (Vec<String>, Option<String>) {
    let mut users = vec![];
    let (mut host, mut list, mut level, mut active) = (false, None, None, None);
    for line in text.lines() {
        let body = line.trim_start_matches(' ');
        let indent = line.len() - body.len();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        if indent == 0 {
            host = body == "github.com:";
            list = None;
            continue;
        }
        if !host {
            continue;
        }
        if list.is_some_and(|start| indent > start) {
            if indent == *level.get_or_insert(indent)
                && let Some((name, _)) = body.split_once(':')
            {
                users.push(name.to_owned())
            }
            continue;
        }
        list = None;
        if body == "users:" {
            list = Some(indent);
            level = None
        } else if let Some(name) = body.strip_prefix("user: ") {
            active = Some(name.to_owned())
        }
    }
    if let Some(name) = &active
        && !users.contains(name)
    {
        users.insert(0, name.clone())
    }
    (users, active)
}

fn codex_login(root: &Path) -> Option<Account> {
    let auth = read(root.join("auth.json"));
    let tokens = &auth["tokens"];
    let mut id = tokens["account_id"].as_str()?.to_owned();
    let data = claims(tokens["id_token"].as_str().unwrap_or_default());
    if let Some(user) = data["https://api.openai.com/auth"]["chatgpt_user_id"].as_str() {
        id.push('_');
        id.push_str(user)
    }
    Some(account(
        Codex,
        &id,
        data["email"].as_str().unwrap_or_default(),
    ))
}
fn claude_login(config: &Value) -> Option<Account> {
    let login = &config["oauthAccount"];
    let id = format!(
        "{}_{}",
        login["accountUuid"].as_str()?,
        login["organizationUuid"].as_str().unwrap_or_default()
    );
    Some(account(
        Claude,
        &id,
        login["emailAddress"].as_str().unwrap_or_default(),
    ))
}

pub(super) struct Login {
    pub account: Account,
    pub token: String,
}
pub(super) struct GlmLogin {
    pub account: Account,
    pub token: String,
    pub host: &'static str,
}
pub(super) const GLM_HOSTS: [&str; 2] = ["api.z.ai", "open.bigmodel.cn"];

impl<B: Backend> Sources<B> {
    fn homes(&self, p: Provider) -> Vec<Option<PathBuf>> {
        let mut homes: Vec<_> = files(&self.paths.store.accounts(p))
            .filter(|path| {
                path.is_dir()
                    && (self.paths.platform() == Platform::Windows
                        || !path.file_name().unwrap().to_string_lossy().starts_with('.'))
            })
            .map(Some)
            .collect();
        homes.sort();
        homes.insert(0, None);
        homes
    }
    pub(super) fn root(&self, a: &Account) -> PathBuf {
        a.home.as_ref().map(PathBuf::from).unwrap_or_else(|| {
            if a.provider == Codex {
                self.paths.home.join(".codex")
            } else {
                self.paths.home.clone()
            }
        })
    }
    pub fn watched(&self) -> Vec<(Provider, PathBuf)> {
        let mut dirs = vec![
            (Claude, self.paths.store.claude_live.clone()),
            (Cursor, self.paths.home.join(".cursor")),
        ];
        for p in [Codex, Antigravity] {
            for home in self.homes(p) {
                let root = home.unwrap_or_else(|| {
                    if p == Codex {
                        self.paths.home.join(".codex")
                    } else {
                        self.paths.home.clone()
                    }
                });
                dirs.push((
                    p,
                    root.join(if p == Codex {
                        "sessions"
                    } else {
                        ".gemini/antigravity-cli/conversations"
                    }),
                ));
            }
        }
        if self.paths.platform() == Platform::Mac {
            for (_, dir) in &mut dirs {
                if let Ok(real) = dir.canonicalize() {
                    *dir = real
                }
            }
        }
        dirs
    }
    fn desktop(&self) -> Vec<Account> {
        let mut all: Vec<_> = files(&self.paths.store.claude_live)
            .filter_map(|path| {
                let id = path.file_stem()?.to_str()?;
                if id.starts_with('.') || path.extension()? != "json" {
                    return None;
                }
                let at = modified(&path)?;
                if self.backend.now() - at >= TimeDelta::days(7) {
                    return None;
                }
                let v = read(&path);
                if self.parser.num(&v["version"])? != 2. || !v["desktop"].is_object() {
                    return None;
                }
                let mut a = account(
                    Claude,
                    id,
                    v["desktop"]["email"].as_str().unwrap_or_default(),
                );
                a.desktop = true;
                Some((at, a))
            })
            .collect();
        all.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        all.into_iter()
            .enumerate()
            .map(|(i, (_, mut a))| {
                a.current = i == 0;
                a
            })
            .collect()
    }
    pub(super) fn same_login(&self, a: &Account) -> bool {
        let root = self.root(a);
        match a.provider {
            Claude if !a.desktop => {
                claude_login(&read(root.join(".claude.json"))).is_some_and(|login| login.id == a.id)
            }
            Codex => codex_login(&root).is_some_and(|login| login.id == a.id),
            _ => true,
        }
    }

    /// Refuse to replace an unrecognized CLI sign-in during account setup.
    pub fn has_cursor_sign_in(&self) -> bool {
        match self.paths.platform() {
            Platform::Mac => self
                .backend
                .credential(
                    &self.paths,
                    CredentialId::Keychain {
                        service: "cursor-access-token".into(),
                        account: String::new(),
                    },
                )
                .is_some_and(|s| !s.is_empty()),
            Platform::Windows => read(self.paths.roaming.join("Cursor/auth.json"))["accessToken"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
        }
    }

    pub(super) fn cursor_cli(&self) -> Option<Login> {
        let token = match self.paths.platform() {
            Platform::Mac => self.backend.credential(
                &self.paths,
                CredentialId::Keychain {
                    service: "cursor-access-token".into(),
                    account: String::new(),
                },
            )?,
            Platform::Windows => read(self.paths.roaming.join("Cursor/auth.json"))["accessToken"]
                .as_str()?
                .to_owned(),
        };
        let email = read(self.paths.home.join(".cursor/cli-config.json"));
        let a = account(
            Cursor,
            claims(&token)["sub"].as_str()?,
            email["authInfo"]["email"].as_str().unwrap_or_default(),
        );
        Some(Login { account: a, token })
    }
    fn cursor_app(&self) -> Option<Login> {
        if self.paths.platform() != Platform::Windows {
            return None;
        }
        let db = self
            .paths
            .roaming
            .join("Cursor/User/globalStorage/state.vscdb");
        let value = |key| item(&db, key).map(|v| v.trim_matches('"').to_owned());
        let token = value("cursorAuth/accessToken")?;
        let mut a = account(
            Cursor,
            claims(&token)["sub"].as_str()?,
            &value("cursorAuth/cachedEmail").unwrap_or_default(),
        );
        a.desktop = true;
        Some(Login { account: a, token })
    }
    pub(super) fn current_cursor(&self) -> Option<Login> {
        self.cursor_cli().or_else(|| self.cursor_app())
    }
    fn cursor_accounts(&self, s: &Settings) -> Vec<Account> {
        let mut found = vec![];
        let mut tokens = BTreeMap::new();
        for login in [self.cursor_cli(), self.cursor_app()].into_iter().flatten() {
            if tokens.contains_key(&login.account.id) {
                continue;
            }
            tokens.insert(login.account.id.clone(), login.token);
            found.push(login.account);
        }
        for saved in &s.cursor {
            if tokens.contains_key(&saved.id) {
                continue;
            }
            let mut a = account(Cursor, &saved.id, &saved.label);
            a.current = false;
            let cached = if self.paths.platform() == Platform::Mac {
                self.cursor.lock().unwrap().get(&saved.id).cloned()
            } else {
                None
            };
            if let Some(token) = cached.or_else(|| {
                self.backend
                    .credential(&self.paths, self.paths.store.credential(&a))
            }) && claims(&token)["sub"].as_str() == Some(&a.id)
            {
                tokens.insert(a.id.clone(), token);
            }
            found.push(a);
        }
        *self.cursor.lock().unwrap() = tokens;
        found
    }
    pub(super) fn windsurf(&self) -> Option<Reading> {
        ["Windsurf", "Devin"]
            .into_iter()
            .filter(|name| *name == "Windsurf" || self.paths.platform() == Platform::Windows)
            .filter_map(|name| {
                let db = self
                    .paths
                    .roaming
                    .join(name)
                    .join("User/globalStorage/state.vscdb");
                let at = modified(&db).max(modified(&db.with_extension("vscdb-wal")))?;
                let plan = item(&db, "windsurf.settings.cachedPlanInfo")?;
                self.parser.parse(Windsurf, &json(plan.as_bytes()), at)
            })
            .max_by_key(|r| r.at)
    }
    pub(super) fn kiro(&self) -> Option<(Value, Option<String>)> {
        let mut db = self.paths.local.join("kiro-cli/data.sqlite3");
        let legacy = self.paths.home.join(".local/share/kiro-cli/data.sqlite3");
        if self.paths.platform() == Platform::Windows && modified(&legacy) > modified(&db) {
            db = legacy
        }
        let login = ["kirocli:odic:token", "kirocli:social:token"]
            .into_iter()
            .find_map(|k| {
                let v = json(first(&db, "SELECT value FROM auth_kv WHERE key=?1", k)?.as_bytes());
                v["access_token"].is_string().then_some(v)
            })?;
        let arn = first(
            &db,
            "SELECT value FROM state WHERE key=?1",
            "api.codewhisperer.profile",
        )
        .and_then(|v| json(v.as_bytes())["arn"].as_str().map(str::to_owned));
        Some((login, arn))
    }
    pub(super) fn grok(&self) -> Option<(Account, Value)> {
        let v = read(self.paths.home.join(".grok/auth.json"));
        let (_, login) = v
            .as_object()?
            .iter()
            .filter(|(_, r)| r["key"].as_str().is_some_and(|s| !s.is_empty()))
            .min_by_key(|(k, _)| (!k.starts_with("https://auth.x.ai"), *k))?;
        let email = login["email"].as_str().unwrap_or_default();
        let id =
            login["user_id"]
                .as_str()
                .unwrap_or(if email.is_empty() { "default" } else { email });
        Some((account(Grok, id, email), login.clone()))
    }
    pub(super) fn opencode(&self, names: &[&str]) -> Option<String> {
        let folder = self.paths.home.join(".local/share/opencode");
        let key = |v: &Value| match v["type"].as_str()? {
            "api" | "key" => v["key"].as_str().map(str::to_owned),
            "oauth" if self.parser.epoch(&v["expires"], 1000.)? > self.backend.now() => {
                v["access"].as_str().map(str::to_owned)
            }
            _ => None,
        };
        if let Some(db) = database(&folder.join("opencode.db"))
            && let Ok(mut statement) = db.prepare(
                "SELECT value FROM credential WHERE active=1 AND integration_id=?1 LIMIT 1",
            )
        {
            // An empty active table supersedes legacy logins, including after logout.
            return names.iter().find_map(|name| {
                let raw: Vec<u8> = statement
                    .query_row([name], |row| Ok(row.get_ref(0)?.as_bytes()?.to_vec()))
                    .ok()?;
                key(&json(&raw))
            });
        }
        let legacy = read(folder.join("auth.json"));
        names
            .iter()
            .filter(|name| **name != "opencode")
            .find_map(|name| key(&legacy[*name]))
    }
    pub(super) fn glm(&self) -> Vec<GlmLogin> {
        let mut logins = vec![];
        let mut add = |token: String, host, label| {
            let id = SavedKey::id(token.as_bytes(), None);
            let mut a = account(GLM, &id[4..], label);
            a.current = logins.is_empty();
            logins.push(GlmLogin {
                account: a,
                token,
                host,
            });
        };
        for (name, host) in ["zai-coding-plan", "zhipuai-coding-plan"]
            .into_iter()
            .zip(GLM_HOSTS)
        {
            if let Some(token) = self.opencode(&[name]) {
                add(token, host, "OpenCode")
            }
        }
        let settings = read(self.paths.home.join(".claude/settings.json"));
        let env = &settings["env"];
        if let Some(url) = env["ANTHROPIC_BASE_URL"]
            .as_str()
            .and_then(|s| s.parse::<ureq::http::Uri>().ok())
            && url.scheme_str() == Some("https")
            && let Some(host) = GLM_HOSTS
                .into_iter()
                .find(|h| url.host().is_some_and(|s| s.eq_ignore_ascii_case(h)))
            && let Some(token) = env["ANTHROPIC_AUTH_TOKEN"]
                .as_str()
                .or_else(|| env["ANTHROPIC_API_KEY"].as_str())
                .filter(|s| !s.is_empty())
        {
            add(token.to_owned(), host, "Claude Code")
        }
        logins
    }
    pub(super) fn kimi(&self) -> Option<(String, Value)> {
        let login = read(
            self.paths
                .home
                .join(".kimi-code/credentials/kimi-code.json"),
        );
        let data = claims(login["access_token"].as_str()?);
        let id = data["user_id"]
            .as_str()
            .or_else(|| data["sub"].as_str())
            .unwrap_or("default");
        Some((id.into(), login))
    }
    pub(super) fn buddy(&self, kind: &str) -> Option<(String, Value)> {
        let shared = self.paths.local.join("CodeBuddyExtension/Data/Public/auth");
        let file = match kind {
            "workbuddy" => "workbuddy-desktop.info",
            "workbuddy-ai" => "workbuddy-desktop-ai.info",
            _ => "Tencent-Cloud.coding-copilot.info",
        };
        let mut locations = vec![];
        if kind != "codebuddy" {
            locations.push(self.paths.home.join(format!(".{kind}/auth/{file}")))
        }
        locations.push(shared.join(file));
        locations.into_iter().find_map(|path| {
            if path.with_extension("info.logged-out").exists() {
                return None;
            }
            let v = read(path);
            let id = v["account"]["uid"].as_str().filter(|s| !s.is_empty())?;
            Some((id.into(), v))
        })
    }

    pub fn discover(&self, p: Provider, s: &Settings) -> Vec<Account> {
        let zh = s.language == Language::Zh;
        let default = |id: &str| {
            account(
                p,
                id,
                if zh {
                    "默认账户"
                } else {
                    "Default account"
                },
            )
        };
        let home = &self.paths.home;
        let mut result = match p {
            Claude | Codex | Antigravity => {
                if p == Antigravity && !self.backend.installed(&self.paths, "agy") {
                    return vec![];
                }
                let mut accounts: Vec<_> = self
                    .homes(p)
                    .into_iter()
                    .filter_map(|folder| {
                        let root = folder.as_ref().unwrap_or(home);
                        let mut a = match p {
                            Claude => claude_login(&read(root.join(".claude.json")))?,
                            Codex => {
                                codex_login(&folder.clone().unwrap_or_else(|| home.join(".codex")))?
                            }
                            _ => {
                                if !root.join(".gemini/antigravity-cli").is_dir() {
                                    return None;
                                }
                                if folder.is_some() {
                                    let id = root.file_name()?.to_str()?;
                                    account(
                                        p,
                                        id,
                                        &format!("{} {id}", if zh { "账户" } else { "Account" }),
                                    )
                                } else {
                                    default("default")
                                }
                            }
                        };
                        a.current = folder.is_none();
                        a.home = folder.map(|f| f.to_string_lossy().into_owned());
                        Some(a)
                    })
                    .collect();
                if p == Claude {
                    accounts.extend(self.desktop())
                }
                accounts
            }
            Cursor => self.cursor_accounts(s),
            Copilot => {
                let path = if self.paths.platform() == Platform::Mac {
                    home.join(".config/gh/hosts.yml")
                } else {
                    self.paths.roaming.join("GitHub CLI/hosts.yml")
                };
                let (users, active) = github_users(&fs::read_to_string(path).unwrap_or_default());
                users
                    .into_iter()
                    .map(|id| {
                        let mut a = account(p, &id, &id);
                        a.current = active.as_ref() == Some(&id);
                        a
                    })
                    .collect()
            }
            Windsurf if self.windsurf().is_some() => vec![default("default")],
            Kiro if self.kiro().is_some() => vec![default("default")],
            Amp if self.backend.installed(&self.paths, "amp")
                && home.join(".local/share/amp/secrets.json").is_file() =>
            {
                vec![default("default")]
            }
            Grok => self.grok().map(|(a, _)| a).into_iter().collect(),
            Kimi => {
                if let Some((id, _)) = self.kimi() {
                    vec![default(&id)]
                } else if self.opencode(&["kimi-for-coding"]).is_some() {
                    vec![account(p, "opencode", "OpenCode")]
                } else {
                    vec![]
                }
            }
            WorkBuddy => [
                ("workbuddy", "WorkBuddy"),
                (
                    "workbuddy-ai",
                    if zh {
                        "WorkBuddy 国际版"
                    } else {
                        "WorkBuddy International"
                    },
                ),
                ("codebuddy", "CodeBuddy"),
            ]
            .into_iter()
            .filter_map(|(kind, label)| {
                Some(account(
                    p,
                    &format!("{kind}_{}", self.buddy(kind)?.0),
                    label,
                ))
            })
            .collect(),
            GLM => self.glm().into_iter().map(|login| login.account).collect(),
            OpenCodeGo if self.opencode(&["opencode-go", "opencode"]).is_some() => {
                vec![default("default")]
            }
            _ => vec![],
        };
        if p.uses_open_code() {
            result.extend(
                s.keys
                    .iter()
                    .filter(|k| k.provider == p)
                    .map(|k| account(p, &k.login.id, &k.login.label)),
            )
        }
        result
    }

    pub fn local(
        &self,
        a: &Account,
        s: &Settings,
        changed: Option<&BTreeSet<String>>,
    ) -> Option<Reading> {
        match a.provider {
            Claude => {
                let config = if a.desktop {
                    Value::Null
                } else {
                    read(self.root(a).join(".claude.json"))
                };
                let cached = self.parser.claude_cache(&config, &a.id);
                if a.id.contains(['/', '\\']) {
                    return cached;
                }
                let path = self.paths.store.claude_live.join(format!("{}.json", a.id));
                let live = modified(&path)
                    .and_then(|at| self.parser.parse(Claude, &read(path), at))
                    .map(|mut r| {
                        r.plan = self.parser.claude_plan(&config);
                        r
                    });
                [cached, live].into_iter().flatten().max_by_key(|r| r.at)
            }
            Codex => self.codex_local(a, s, changed),
            Windsurf => self.windsurf(),
            _ => None,
        }
    }

    fn codex_local(
        &self,
        a: &Account,
        s: &Settings,
        changed: Option<&BTreeSet<String>>,
    ) -> Option<Reading> {
        let root = self.root(a);
        let since = s
            .seen
            .get(root.to_str()?)
            .filter(|seen| seen.id == a.id)
            .map(|seen| seen.since);
        let mut folder = root.join("sessions");
        let mac = self.paths.platform() == Platform::Mac;
        if mac && let Ok(path) = folder.canonicalize() {
            folder = path
        }
        let candidate = |path: PathBuf| {
            let ext = path.extension()?.to_str()?;
            if !(ext == "jsonl" || !mac && ext.eq_ignore_ascii_case("jsonl"))
                || path.is_symlink()
                || !path.is_file()
            {
                return None;
            }
            Some((modified(&path)?, path))
        };
        let mut logs = vec![];
        if let Some(changes) = changed {
            for path in changes.iter().map(PathBuf::from) {
                if path.components().any(|c| matches!(c, Component::ParentDir)) {
                    continue;
                }
                if path.starts_with(&folder)
                    || !mac
                        && path.to_string_lossy().to_lowercase().starts_with(
                            &(folder.to_string_lossy().to_lowercase()
                                + std::path::MAIN_SEPARATOR_STR),
                        )
                {
                    logs.extend(candidate(path))
                }
            }
        } else {
            for n in 0..8 {
                let day = (self.backend.now() - TimeDelta::days(n)).with_timezone(&Local);
                let dir = folder.join(day.format("%Y/%m/%d").to_string());
                logs.extend(files(&dir).filter_map(candidate));
                if logs.len() >= 6 {
                    break;
                }
            }
        }
        logs.sort_unstable_by_key(|(t, _)| std::cmp::Reverse(*t));
        if changed.is_none() {
            logs.truncate(6)
        }
        let mut best: Option<Reading> = None;
        for (modified, path) in logs {
            if best.as_ref().is_some_and(|r| modified <= r.at) {
                break;
            }
            if let Some(r) = self.tail(&path)
                && since.is_none_or(|t| r.at >= t)
                && best.as_ref().is_none_or(|old| r.at > old.at)
            {
                best = Some(r)
            }
        }
        best
    }
    fn tail(&self, path: &Path) -> Option<Reading> {
        let mut f = fs::File::open(path).ok()?;
        let size = f.metadata().ok()?.len();
        for len in [65536, 524288] {
            f.seek(SeekFrom::Start(size.saturating_sub(len))).ok()?;
            let mut buffer = vec![];
            f.by_ref().take(len).read_to_end(&mut buffer).ok()?;
            if let Some(r) = self.parser.codex_tail(&buffer) {
                return Some(r);
            }
            if size <= len {
                break;
            }
        }
        None
    }
}

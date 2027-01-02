use super::*;
use Failure::*;
use Provider::*;
use local::GLM_HOSTS;
use parse::json;
use serde_json::{Value, json};

type Error = (Failure, Option<TimeDelta>);
fn failure(reason: Failure) -> Error {
    (reason, None)
}
fn retry(reason: Failure, seconds: i64) -> Error {
    (reason, Some(TimeDelta::seconds(seconds)))
}

pub fn http_failure(platform: Platform, response: &Response, now: Time) -> Error {
    match response.status {
        401 | 403 => failure(SignedOut),
        429 => {
            let value = response
                .retry_after
                .as_deref()
                .map(str::trim)
                .unwrap_or_default();
            let wait = match platform {
                Platform::Mac => value
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite() && n.abs() < 1e12)
                    .map(|s| TimeDelta::milliseconds((s * 1000.) as i64)),
                Platform::Windows => value
                    .parse::<i64>()
                    .ok()
                    .and_then(TimeDelta::try_seconds)
                    .or_else(|| {
                        chrono::DateTime::parse_from_rfc2822(value)
                            .ok()
                            .map(|t| t.to_utc() - now)
                    })
                    .filter(|t| *t > TimeDelta::zero()),
            };
            (TooFrequent, Some(wait.unwrap_or(TimeDelta::minutes(15))))
        }
        code => failure(Status(code)),
    }
}

impl Request {
    fn bearer(url: &str, key: &str) -> Self {
        Self {
            url: url.to_owned(),
            headers: vec![
                ("Authorization", format!("Bearer {key}")),
                ("Accept", "application/json".into()),
            ],
            body: None,
        }
    }
    pub(super) fn post(mut self, body: Value) -> Self {
        self.headers
            .push(("Content-Type", "application/json".into()));
        self.body = Some(body.to_string().into_bytes());
        self
    }
    pub(super) fn cursor(platform: Platform, id: &str, token: &str, path: &str) -> Self {
        let mut user = String::new();
        for b in id.bytes() {
            if b.is_ascii_alphanumeric() || platform == Platform::Windows && b"-_.~".contains(&b) {
                user.push(b as char)
            } else {
                use std::fmt::Write;
                write!(user, "%{b:02X}").unwrap()
            }
        }
        let mut headers = vec![
            (
                "Cookie",
                format!("WorkosCursorSessionToken={user}%3A%3A{token}"),
            ),
            ("Origin", "https://cursor.com".into()),
        ];
        if platform == Platform::Mac && path == "usage-summary" {
            headers.push(("Content-Type", "application/json".into()))
        }
        Self {
            url: format!("https://cursor.com/api/{path}"),
            headers,
            body: None,
        }
    }
}

impl Cli {
    fn new(name: &'static str, args: &[&str], timeout: u64) -> Self {
        Self {
            name,
            args: args.iter().map(|s| s.to_string()).collect(),
            env: vec![],
            timeout,
            input: None,
        }
    }
}

const CODEX_INPUT: &str = r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"quota-reader","version":"1"}}}
{"method":"initialized"}
{"id":2,"method":"account/rateLimits/read"}
"#;

pub(super) fn answer(bytes: &[u8]) -> Option<Value> {
    bytes
        .split_inclusive(|b| *b == b'\n')
        .filter(|line| line.ends_with(b"\n"))
        .map(json)
        .find(|row| row["id"] == 2 || row["id"] == "2")
}

impl<B: Backend> Sources<B> {
    fn command(&self, cmd: Cli) -> Result<Output, Error> {
        if !self.backend.installed(&self.paths, cmd.name) {
            return Err(failure(MissingTool(cmd.name)));
        }
        self.backend
            .run(&self.paths, cmd)
            .ok_or(failure(QueryFailed))
    }
    fn request(&self, req: Request) -> Result<Value, Error> {
        let r = self.backend.send(req).map_err(|_| failure(Offline))?;
        if r.status != 200 {
            return Err(http_failure(self.paths.platform(), &r, self.backend.now()));
        }
        Ok(json(&r.bytes))
    }
    fn saved(&self, a: &Account) -> Result<String, Error> {
        let cache = self.paths.platform() == Platform::Mac;
        let id = a.key(self.paths.platform());
        if cache && let Some(key) = self.keys.lock().unwrap().get(&id) {
            return Ok(key.clone());
        }
        let key = self
            .backend
            .credential(&self.paths, self.paths.store.credential(a))
            .filter(|s| !s.is_empty())
            .ok_or(failure(SignedOut))?;
        if cache {
            self.keys.lock().unwrap().insert(id, key.clone());
        }
        Ok(key)
    }
    fn github_token(&self, a: &Account) -> Result<String, Error> {
        let cmd = Cli::new(
            "gh",
            &["auth", "token", "--hostname", "github.com", "--user", &a.id],
            15,
        );
        let out = self.command(cmd).map_err(|e| {
            if e.0 == QueryFailed {
                failure(SignedOut)
            } else {
                e
            }
        })?;
        let key = std::str::from_utf8(&out.bytes).unwrap_or_default().trim();
        if !out.success || key.is_empty() {
            return Err(failure(SignedOut));
        }
        Ok(key.to_owned())
    }
    /// Read the selected sign-in again before launch. A saved quota or a
    /// desktop login cannot establish ownership of a terminal credential.
    pub fn terminal_token(&self, a: &Account) -> Option<String> {
        if !a.is_terminal() {
            return None;
        }
        match a.provider {
            Copilot => self.github_token(a).ok(),
            Cursor => {
                let key = if a.current {
                    self.cursor_cli()?.token
                } else {
                    self.backend
                        .credential(&self.paths, self.paths.store.credential(a))?
                };
                (local::claims(&key)["sub"].as_str() == Some(&a.id)).then_some(key)
            }
            p if p.uses_open_code() => {
                let key = self
                    .backend
                    .credential(&self.paths, self.paths.store.credential(a))?;
                let host = a.id.split_once('@').map(|(_, h)| h);
                (qk_core::settings::SavedKey::id(key.as_bytes(), host) == a.id).then_some(key)
            }
            _ => None,
        }
    }
    pub fn now(&self) -> Time {
        self.backend.now()
    }
    fn usage(&self, p: Provider, req: Request) -> Fetch {
        let data = self.request(req)?;
        self.parser
            .parse(p, &data, self.backend.now())
            .ok_or(failure(BadFormat))
    }

    /// The caller also checks the scheduler ticket when publishing this result.
    pub fn remote(&self, a: &Account) -> Fetch {
        if !self.same_login(a) {
            return Err(failure(SignedOut));
        }
        let result = self.fetch(a);
        // A CLI can refresh its sign-in or switch accounts while running.
        // HTTP queries already bind the request to the discovered login.
        if !self.same_login(a)
            || a.provider == Grok && self.grok().is_none_or(|(login, _)| login.id != a.id)
        {
            return Err(failure(SignedOut));
        }
        result
    }
    fn fetch(&self, a: &Account) -> Fetch {
        let start = self.backend.now();
        let saved = a.id.starts_with("key-");
        match a.provider {
            Claude => {
                if a.desktop {
                    return Err(failure(Renew("Claude")));
                }
                let mut cmd = Cli::new(
                    "claude",
                    &[
                        "-p",
                        "/usage",
                        "--setting-sources",
                        "",
                        "--strict-mcp-config",
                        "--no-session-persistence",
                        "--output-format",
                        "json",
                    ],
                    30,
                );
                if let Some(home) = &a.home {
                    cmd.env.push(("CLAUDE_CONFIG_DIR", home.clone()))
                }
                let out = self.command(cmd)?;
                if !out.success || self.parser.is_true(&json(&out.bytes)["is_error"]) {
                    return Err(failure(QueryFailed));
                }
                let config = local::read(self.root(a).join(".claude.json"));
                self.parser
                    .claude_cache(&config, &a.id)
                    .filter(|r| r.at > start - TimeDelta::minutes(1))
                    .ok_or(retry(Limited, 3600))
            }
            Codex => {
                let mut cmd = Cli::new(
                    "codex",
                    &["-s", "read-only", "-a", "never", "app-server"],
                    15,
                );
                if let Some(home) = &a.home {
                    cmd.env.push(("CODEX_HOME", home.clone()))
                }
                cmd.input = Some(CODEX_INPUT);
                let out = self.command(cmd).map_err(|e| {
                    if e.0 == QueryFailed {
                        failure(Timeout)
                    } else {
                        e
                    }
                })?;
                let row = answer(&out.bytes).ok_or(failure(Timeout))?;
                self.parser
                    .parse(Codex, &row["result"]["rateLimits"], self.backend.now())
                    .ok_or(failure(QueryFailed))
            }
            Cursor => {
                let token = self
                    .cursor
                    .lock()
                    .unwrap()
                    .get(&a.id)
                    .cloned()
                    .ok_or(failure(SignedOut))?;
                let req = |path| Request::cursor(self.paths.platform(), &a.id, &token, path);
                let period =
                    self.request(req("dashboard/get-current-period-usage").post(json!({})))?;
                let summary = self.request(req("usage-summary"))?;
                self.parser
                    .cursor(&period, &summary, self.backend.now())
                    .ok_or(failure(BadFormat))
            }
            Antigravity => {
                let mut cmd = Cli::new("agy", &["usage", "--output-format", "json"], 30);
                cmd.env.push(("AGY_CLI_DISABLE_AUTO_UPDATE", "true".into()));
                if let Some(home) = &a.home {
                    cmd.env.push(("HOME", home.clone()));
                    cmd.env
                        .push(("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "true".into()));
                    if self.paths.platform() == Platform::Windows {
                        cmd.env.push(("USERPROFILE", home.clone()))
                    }
                }
                let out = self.command(cmd)?;
                if !out.success {
                    return Err(failure(QueryFailed));
                }
                self.parser
                    .parse(Antigravity, &json(&out.bytes), self.backend.now())
                    .ok_or(failure(BadFormat))
            }
            Copilot => {
                let key = self.github_token(a)?;
                self.usage(
                    Copilot,
                    Request::bearer("https://api.github.com/copilot_internal/user", &key),
                )
                .map_err(|e| {
                    if e.0 == Status(404) {
                        retry(NoCopilot, 86400)
                    } else {
                        e
                    }
                })
            }
            Windsurf => self
                .windsurf()
                .filter(|r| start - r.at < Windsurf.max_age())
                .ok_or(failure(Renew("Windsurf"))),
            Kiro => {
                let (v, arn) = self.kiro().ok_or(failure(SignedOut))?;
                let token = v["access_token"].as_str().ok_or(failure(SignedOut))?;
                if self
                    .parser
                    .iso(&v["expires_at"])
                    .is_some_and(|t| t <= start)
                {
                    return Err(failure(Renew("kiro-cli")));
                }
                let region = match &arn {
                    None => "us-east-1",
                    Some(s) => s.split(':').nth(3).ok_or(failure(BadFormat))?,
                };
                let url = match region {
                    "us-east-1" => "https://codewhisperer.us-east-1.amazonaws.com/",
                    "eu-central-1" => "https://q.eu-central-1.amazonaws.com/",
                    _ => return Err(failure(BadFormat)),
                };
                let req = Request {
                    url: url.into(),
                    headers: vec![
                        ("Authorization", format!("Bearer {token}")),
                        (
                            "X-Amz-Target",
                            "AmazonCodeWhispererService.GetUsageLimits".into(),
                        ),
                        ("Content-Type", "application/x-amz-json-1.0".into()),
                    ],
                    body: Some(
                        arn.map_or_else(|| json!({}), |s| json!({"profileArn":s}))
                            .to_string()
                            .into_bytes(),
                    ),
                };
                self.usage(Kiro, req)
            }
            Amp => {
                let mut cmd = Cli::new("amp", &["usage"], 30);
                cmd.env.push(("NO_COLOR", "1".into()));
                let out = self.command(cmd)?;
                if !out.success {
                    return Err(failure(QueryFailed));
                }
                let text = String::from_utf8(out.bytes).map_err(|_| failure(QueryFailed))?;
                let err = if text.contains("Signed in") {
                    retry(NoPlan, 21600)
                } else {
                    failure(BadFormat)
                };
                self.parser
                    .parse(Amp, &Value::String(text), self.backend.now())
                    .ok_or(err)
            }
            Grok => {
                let (_, login) = self
                    .grok()
                    .filter(|(login, _)| login.id == a.id)
                    .ok_or(failure(SignedOut))?;
                if self
                    .parser
                    .iso(&login["expires_at"])
                    .is_none_or(|t| t > start)
                {
                    let mut req = Request::bearer(
                        "https://cli-chat-proxy.grok.com/v1/billing?format=credits",
                        login["key"].as_str().ok_or(failure(SignedOut))?,
                    );
                    req.headers
                        .push(("x-xai-token-auth", "xai-grok-cli".into()));
                    match self.usage(Grok, req) {
                        Err((SignedOut | BadFormat, _)) => {}
                        result => return result,
                    }
                }
                let out = self
                    .command(Cli::new("grok", &["usage", "--json"], 15))
                    .ok()
                    .filter(|o| o.success);
                out.and_then(|out| {
                    self.parser
                        .grok_command(&json(&out.bytes), self.backend.now())
                })
                .ok_or(failure(Renew("Grok")))
            }
            Kimi => {
                let key = if saved {
                    self.saved(a)?
                } else if a.id == "opencode" {
                    self.opencode(&["kimi-for-coding"])
                        .ok_or(failure(SignedOut))?
                } else {
                    let (_, login) = self
                        .kimi()
                        .filter(|(id, _)| id == &a.id)
                        .ok_or(failure(SignedOut))?;
                    if self
                        .parser
                        .epoch(&login["expires_at"], 1.)
                        .is_some_and(|t| t <= start)
                    {
                        return Err(failure(Renew("Kimi Code")));
                    }
                    login["access_token"]
                        .as_str()
                        .ok_or(failure(SignedOut))?
                        .to_owned()
                };
                self.usage(
                    Kimi,
                    Request::bearer("https://api.kimi.com/coding/v1/usages", &key),
                )
            }
            WorkBuddy => {
                let unavailable = retry(TokensOnly, 86400);
                let id = a.id.strip_prefix("codebuddy_").ok_or(unavailable)?;
                let (_, login) = self
                    .buddy("codebuddy")
                    .filter(|(uid, v)| uid == id && v["auth"].is_object())
                    .ok_or(failure(SignedOut))?;
                let auth = &login["auth"];
                if login["account"]["enterpriseId"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                {
                    return Err(unavailable);
                }
                let token = auth["accessToken"].as_str().ok_or(unavailable)?;
                let host = auth["domain"]
                    .as_str()
                    .filter(|h| matches!(*h, "www.codebuddy.cn" | "www.codebuddy.ai"))
                    .ok_or(unavailable)?;
                if self
                    .parser
                    .epoch(&auth["expiresAt"], 1000.)
                    .is_some_and(|t| t <= start)
                {
                    return Err(failure(Renew("CodeBuddy")));
                }
                let mut req = Request::bearer(
                    &format!("https://{host}/billing/meter/get-user-resource-summary"),
                    token,
                )
                .post(json!({}));
                req.headers.extend([
                    ("X-User-Id", id.into()),
                    ("X-Domain", host.into()),
                    ("X-Product", "SaaS".into()),
                ]);
                self.usage(WorkBuddy, req)
            }
            GLM => {
                let (host, key) = if saved {
                    let host =
                        a.id.split('@')
                            .nth(1)
                            .filter(|h| GLM_HOSTS.contains(h))
                            .ok_or(failure(SignedOut))?;
                    (host, self.saved(a)?)
                } else {
                    let l = self
                        .glm()
                        .into_iter()
                        .find(|l| l.account.id == a.id)
                        .ok_or(failure(SignedOut))?;
                    (l.host, l.token)
                };
                let v = self.request(Request::bearer(
                    &format!("https://{host}/api/monitor/usage/quota/limit"),
                    &key,
                ))?;
                let err = if matches!(
                    self.parser.num(&v["code"]),
                    Some(401. | 1000. | 1001. | 1002. | 1003.)
                ) {
                    SignedOut
                } else if self.parser.is_true(&v["success"]) {
                    NoPlan
                } else {
                    BadFormat
                };
                self.parser
                    .parse(GLM, &v, self.backend.now())
                    .ok_or(failure(err))
            }
            OpenCodeGo => {
                let key = if saved {
                    self.saved(a)?
                } else {
                    self.opencode(&["opencode-go", "opencode"])
                        .ok_or(failure(SignedOut))?
                };
                self.usage(
                    OpenCodeGo,
                    Request::bearer("https://opencode.ai/zen/go/v1/usage", &key),
                )
            }
        }
    }
}

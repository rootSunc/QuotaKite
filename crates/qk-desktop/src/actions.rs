use super::*;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Menu,
    Settings,
    Integrations,
    Quit,
    Refresh,
    Usage,
    Back,
    Expand(Provider),
    Close,
    Tab(Tab),
    Add,
    Setup(Provider),
    Key(Provider, Option<&'static str>),
    Account(Account),
    Rename(Account),
    Hide(Account),
    Bar(Account),
    Remove(Account),
    Switch(Account),
    Sessions(Vec<Choice>),
    Continue(Choice),
    Language,
    Locale(Language),
    Login,
    Tokens,
    Updates,
    Update,
    Reset(Provider),
    Auto(Provider),
    Order(Provider),
    Custom(Provider, bool),
    Share(Account),
    Move(Account, isize),
    Plugin,
    Shell(usize),
    CursorHooks,
}

pub struct Item {
    pub title: String,
    pub checked: bool,
    pub action: Option<Action>,
    pub children: Vec<Item>,
}
impl Item {
    pub fn new(title: impl Into<String>, a: Action) -> Self {
        Self {
            title: title.into(),
            checked: false,
            action: Some(a),
            children: vec![],
        }
    }
    pub fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }
    pub fn section(title: &str) -> Self {
        Self {
            title: title.into(),
            checked: false,
            action: None,
            children: vec![],
        }
    }
    pub fn separator() -> Self {
        Self::section("")
    }
}
pub enum Input {
    Confirm,
    Text(String),
    Secret,
}
pub struct Dialog {
    pub title: String,
    pub detail: String,
    pub accept: String,
    pub cancel: String,
    pub input: Input,
}
pub trait Native {
    fn menu(&self, items: &[Item]) -> Option<Action>;
    fn ask(&self, dialog: &Dialog) -> Option<String>;
    fn alert(&self, title: &str, detail: &str);
    fn login(&self, set: Option<bool>) -> Option<bool>;
}
pub enum Outcome {
    Render,
    Close,
    Quit,
}

pub(crate) fn key_name(d: &Desktop, p: Provider, host: Option<&str>) -> String {
    match (p, host) {
        (Provider::GLM, Some("api.z.ai")) => "GLM · Z.ai".into(),
        (Provider::GLM, _) => format!("GLM · {}", d.l("Zhipu", "智谱")),
        _ => p.name().to_owned(),
    }
}
impl Desktop {
    pub fn menu(&self) -> Vec<Item> {
        let mut v = vec![];
        if self.updating {
            v.push(Item::section(
                self.l("Updating QuotaKite…", "正在更新 QuotaKite…"),
            ));
            v.push(Item::separator())
        } else if let Some(r) = update::available(&self.settings) {
            let ver = r.tag.trim_start_matches('v');
            let name = match (r.digest.is_some(), self.zh()) {
                (true, true) => format!("更新到 QuotaKite {ver}…"),
                (true, false) => format!("Update to QuotaKite {ver}…"),
                (false, true) => format!("在 GitHub 上查看 QuotaKite {ver}…"),
                _ => format!("View QuotaKite {ver} on GitHub…"),
            };
            v.push(Item::new(name, Action::Update));
            v.push(Item::separator());
        }
        v.push(Item::new(
            self.l("Refresh Now", "立即刷新"),
            Action::Refresh,
        ));
        if self.settings.counts_tokens {
            v.push(Item::new(
                self.l("Token Usage", "Token 用量"),
                Action::Usage,
            ))
        }
        v.push(Item::separator());
        let mut add = Item::section(self.l("Add Tool or Account", "添加工具或账户"));
        add.children = self.tools(None);
        v.push(add);
        v.push(Item::separator());
        v.push(Item::new(self.l("Settings…", "设置…"), Action::Settings));
        v.push(Item::new(
            self.l("Quit QuotaKite", "退出 QuotaKite"),
            Action::Quit,
        ));
        v
    }
    pub fn tools(&self, only: Option<Provider>) -> Vec<Item> {
        let mut v = vec![];
        let known = |p| self.accounts.iter().any(|a| a.provider == p);
        for missing in [false, true] {
            let mut section = vec![];
            for &p in Provider::ALL {
                if only.is_some_and(|x| x != p)
                    || known(p) == missing
                    || (!missing && !p.terminal())
                {
                    continue;
                }
                if p.uses_open_code() {
                    let domains: &[Option<&'static str>] = if p == Provider::GLM {
                        &[Some("api.z.ai"), Some("open.bigmodel.cn")]
                    } else {
                        &[None]
                    };
                    for &host in domains {
                        section.push(Item::new(
                            format!("{}…", key_name(self, p, host)),
                            Action::Key(p, host),
                        ));
                    }
                } else {
                    section.push(Item::new(format!("{}…", p.name()), Action::Setup(p)))
                }
            }
            if only.is_none() && missing && !section.is_empty() {
                if !v.is_empty() {
                    v.push(Item::separator())
                }
                v.push(Item::section(self.l(
                    if self.win() {
                        "Not Detected on This PC"
                    } else {
                        "Not Detected on This Mac"
                    },
                    "本机未检测到",
                )));
            }
            v.extend(section);
        }
        v
    }
    pub fn account_menu(&self, a: &Account) -> Vec<Item> {
        let mut v = vec![];
        let key = self.key(a);
        if a.is_terminal() {
            v.push(
                Item::new(
                    self.l("Use for New Terminal Sessions", "用于新的终端会话"),
                    Action::Switch(a.clone()),
                )
                .checked(self.settings.active(a)),
            );
            v.push(Item::separator());
        }
        let title = if self.win() {
            self.l("Show in Tray", "参与托盘显示")
        } else {
            self.l("Show in Menu Bar", "参与菜单栏显示")
        };
        v.push(
            Item::new(title, Action::Bar(a.clone())).checked(
                self.settings
                    .menu_bar
                    .get(&key)
                    .copied()
                    .unwrap_or_else(|| self.settings.monitors(a)),
            ),
        );
        v.push(
            Item::new(
                self.l("Show in Panel", "在面板中显示"),
                Action::Hide(a.clone()),
            )
            .checked(!self.settings.hidden.contains(&key)),
        );
        v.push(Item::new(
            self.l("Rename…", "改名…"),
            Action::Rename(a.clone()),
        ));
        if a.home.is_some()
            || a.provider == Provider::Cursor && !a.current && !a.desktop
            || a.provider.uses_open_code() && a.id.starts_with("key-")
        {
            v.push(Item::separator());
            v.push(Item::new(
                self.l("Remove…", "移除…"),
                Action::Remove(a.clone()),
            ));
        }
        v
    }
    pub(crate) fn dialog(&self, title: &str, detail: &str, accept: &str, input: Input) -> Dialog {
        Dialog {
            title: title.into(),
            detail: detail.into(),
            accept: accept.into(),
            cancel: self.l("Cancel", "取消").into(),
            input,
        }
    }
    pub fn tab_key(&self, view: &View, step: isize) -> Option<Action> {
        if let Page::Settings(t) = view.page {
            Some(Action::Tab(
                Tab::ALL[(t as isize + step).rem_euclid(4) as usize],
            ))
        } else {
            None
        }
    }
}
impl App {
    pub fn act(&mut self, mut a: Action, host: &impl Native) -> Outcome {
        loop {
            let d = &mut self.desktop;
            let zh = d.zh();
            let l = |en: &'static str, cn: &'static str| if zh { cn } else { en };
            let confirm = |title: &str, detail: &str, accept: &str| {
                host.ask(&d.dialog(title, detail, accept, Input::Confirm))
                    .is_some()
            };
            let s = &d.settings;
            let mut next = vec![];
            let mut save = false;
            let mut job = None;
            match a {
                Action::Quit => return Outcome::Quit,
                Action::Close => return Outcome::Close,
                Action::Menu => next = d.menu(),
                Action::Settings => {
                    self.view = View {
                        page: Page::Settings(Tab::General),
                        ..View::default()
                    };
                    self.inspect(host);
                }
                Action::Integrations => {
                    a = Action::Tab(Tab::Integrations);
                    continue;
                }
                Action::Tab(t) => {
                    self.view = View {
                        page: Page::Settings(t),
                        ..View::default()
                    };
                    self.inspect(host);
                }
                Action::Refresh => self.refresh(true),
                Action::Usage if s.counts_tokens => {
                    self.view = View {
                        page: Page::Usage,
                        ..View::default()
                    };
                    self.recount();
                }
                Action::Usage | Action::Back => self.view = View::default(),
                Action::Expand(p) => {
                    if !self.view.expanded.remove(&p) {
                        self.view.expanded.insert(p);
                    }
                }
                Action::Language => {
                    for lang in [Language::En, Language::Zh] {
                        next.push(
                            Item::new(
                                if lang == Language::Zh {
                                    "简体中文"
                                } else {
                                    "English"
                                },
                                Action::Locale(lang),
                            )
                            .checked(lang == s.language),
                        )
                    }
                }
                Action::Locale(lang) => {
                    d.settings.language = lang;
                    save = true;
                }
                Action::Tokens => {
                    d.settings.counts_tokens = !s.counts_tokens;
                    if !d.settings.counts_tokens {
                        d.usage = Stats::default();
                        d.scanning = false;
                        if self.view.page == Page::Usage {
                            self.view = View::default()
                        }
                    }
                    save = true;
                }
                Action::Login => {
                    if let Some(enabled) = d.integrations.login {
                        if self.live() {
                            if host.login(Some(!enabled)) != Some(!enabled) {
                                host.alert(
                                    l("Couldn't Change Login Item", "无法更改登录项"),
                                    l("Check your system settings.", "请检查系统设置。"),
                                )
                            }
                            self.desktop.integrations.login = host.login(None);
                        } else {
                            self.desktop.integrations.login = Some(!enabled)
                        }
                    }
                }
                Action::Updates => {
                    d.settings.checks_for_updates = !s.checks_for_updates;
                    self.check();
                    save = true;
                }
                Action::Update => {
                    if let Some(r) = update::available(s)
                        && !d.updating
                    {
                        let install = r.digest.is_some();
                        let version = r.tag.trim_start_matches('v');
                        if !install
                            || confirm(
                                &if zh {
                                    format!("更新到 QuotaKite {version}？")
                                } else {
                                    format!("Update to QuotaKite {version}?")
                                },
                                l(
                                    "QuotaKite will download the update from GitHub and restart.",
                                    "QuotaKite 将从 GitHub 下载更新并重新启动。",
                                ),
                                l("Update and Restart", "更新并重启"),
                            )
                        {
                            job = Some(Job::Update(r.clone()));
                        }
                    }
                }
                Action::Add => next = d.tools(None),
                Action::Account(ref account) => next = d.account_menu(account),
                Action::Setup(p) if p.uses_open_code() => next = d.tools(Some(p)),
                Action::Setup(p) => {
                    let title = match (p.terminal(), zh) {
                        (true, true) => format!("添加 {} 账户", p.name()),
                        (true, false) => format!("Add {} Account", p.name()),
                        (_, true) => format!("没有检测到 {}", p.name()),
                        _ => format!("{} Wasn't Detected", p.name()),
                    };
                    let detail = match p {
                        Provider::Cursor => l(
                            "Save the current CLI sign-in in system credential storage before signing in to another account. The CLI will use the new account.",
                            "先把现有 CLI 登录保存到系统凭据库，再登录另一个账户。CLI 将使用新账户。",
                        ),
                        Provider::Copilot => l(
                            "Sign in with gh, then switch back to your current GitHub account.",
                            "用 gh 登录另一个 GitHub 账户，完成后切换回现在使用的账户。",
                        ),
                        _ if p.terminal() => l(
                            "Open the official sign-in in a separate account folder. Your current sign-in stays in place.",
                            "将在独立目录中打开官方登录，不影响当前登录。",
                        ),
                        _ => l(
                            "Install the official app or CLI and sign in. Refresh to detect it.",
                            "请安装官方应用或命令行工具并登录，然后点击刷新。",
                        ),
                    };
                    if confirm(
                        &title,
                        detail,
                        if p.terminal() {
                            l("Sign In in Terminal", "打开终端登录")
                        } else {
                            l("Open Website", "打开官网")
                        },
                    ) {
                        job = Some(Job::Setup(p))
                    }
                }
                Action::Key(p, domain) => {
                    let name = key_name(d, p, domain);
                    let dialog=d.dialog(&format!("{}{}",l("Add ","添加 "),name),l("Paste an API key from your plan. Only the official service receives it. QuotaKite uses your system credential store.","请粘贴套餐的 API 密钥。密钥只保存在系统凭据库中，只发送给官方服务。"),l("Add","添加"),Input::Secret);
                    if let Some(value) = host.ask(&dialog) {
                        let key = value.trim();
                        if !setup::valid(key) {
                            host.alert(
                                l("Invalid Key", "密钥无效"),
                                l(
                                    "Check that you copied the whole key.",
                                    "请检查是否复制完整。",
                                ),
                            )
                        } else {
                            job = Some(Job::Key(p, domain, name, key.into()))
                        }
                    }
                }
                Action::Reset(p) => {
                    let id = p.id(d.platform());
                    d.settings.terminal_defaults.remove(id);
                    save = true;
                }
                Action::Auto(p) => {
                    d.settings.update_switching(p, |r| r.enabled = !r.enabled);
                    save = true;
                }
                Action::Order(p) => {
                    for custom in [false, true] {
                        next.push(
                            Item::new(d.order_title(custom), Action::Custom(p, custom))
                                .checked(custom == s.switching(p).custom),
                        )
                    }
                }
                Action::Custom(p, c) => {
                    d.settings.set_custom(p, c, &d.accounts);
                    save = true;
                }
                Action::Move(ref account, step) => {
                    d.settings.move_account(account, step, &d.accounts);
                    self.view.focus = Some(Action::Share(account.clone()));
                    save = true;
                }
                Action::Sessions(ref options) => {
                    if let [o] = options.as_slice() {
                        a = Action::Continue(o.clone());
                        continue;
                    }
                    for o in options {
                        let source = d
                            .accounts
                            .iter()
                            .find(|x| d.key(x) == o.session.source)
                            .map_or("", |x| d.name(x));
                        next.push(Item::new(
                            format!("{} · {}", source, o.label(s.language)),
                            Action::Continue(o.clone()),
                        ))
                    }
                }
                Action::Continue(ref choice) => {
                    if !self.perform(choice) {
                        host.alert(
                            l("Session Unavailable", "会话不可用"),
                            l(
                                "The turn may have changed. Reopen the quota panel and try again.",
                                "当前轮次可能已改变，请重新打开额度面板再试。",
                            ),
                        )
                    }
                }
                Action::Switch(ref account)
                | Action::Share(ref account)
                | Action::Remove(ref account)
                | Action::Hide(ref account)
                | Action::Rename(ref account)
                | Action::Bar(ref account) => {
                    if !d.accounts.contains(account) {
                        break;
                    }
                    let key = d.key(account);
                    match &a {
                        Action::Switch(_) if account.is_terminal() && !s.active(account) => {
                            if (!account.provider.uses_home() || account.home.is_some())
                                && !d.integrations.shells.iter().any(|&(_, on, old)| {
                                    on && (!old
                                        || matches!(
                                            account.provider,
                                            Provider::Claude | Provider::Codex
                                        ))
                                })
                            {
                                if confirm(
                                    l("Set Up Terminal Switching", "设置终端账户切换"),
                                    l(
                                        "Install or update the integration for your shell and open a new terminal. Then choose the account again.",
                                        "请先为使用的 Shell 安装或更新集成，新开终端后再选择账户。",
                                    ),
                                    l("Open Integrations", "打开工具集成"),
                                ) {
                                    a = Action::Tab(Tab::Integrations);
                                    continue;
                                }
                            } else {
                                d.settings.select(account);
                                save = true
                            }
                        }
                        Action::Share(_) if account.is_terminal() => {
                            if s.terminal_accounts.contains(&key) {
                                d.settings.terminal_accounts.remove(&key);
                                self.cancel(&key);
                                save = true
                            } else if confirm(
                                &if zh {
                                    format!("允许与 {} 共享会话？", d.name(account))
                                } else {
                                    format!("Allow session sharing with {}?", d.name(account))
                                },
                                l(
                                    "Continuing restarts the tool and shares the conversation, code and tool output with the selected account. Unsaved input and running processes may be lost. Only allow accounts authorized for the same data.",
                                    "接续会话时，工具会重启并与所选账户共享对话、代码和工具输出。未发送的输入和运行中的进程可能丢失。请只选择获准访问相同数据的账户。",
                                ),
                                l("Allow", "允许"),
                            ) {
                                d.settings.allow_sharing(account);
                                save = true;
                            }
                        }
                        Action::Hide(_) => {
                            if !d.settings.hidden.remove(&key) {
                                d.settings.hidden.insert(key);
                            }
                            save = true;
                        }
                        Action::Bar(_) => {
                            let enabled = s
                                .menu_bar
                                .get(&key)
                                .copied()
                                .unwrap_or_else(|| s.monitors(account));
                            d.settings.menu_bar.insert(key, !enabled);
                            save = true;
                        }
                        Action::Rename(_) => {
                            let prompt = d.dialog(
                                l("Account Name", "账户名称"),
                                l(
                                    "Leave empty to restore the default name.",
                                    "留空则恢复默认名称。",
                                ),
                                l("OK", "好"),
                                Input::Text(d.name(account).into()),
                            );
                            if let Some(name) = host.ask(&prompt) {
                                if name.trim().is_empty() {
                                    d.settings.names.remove(&key);
                                } else {
                                    d.settings.names.insert(key, name.trim().to_owned());
                                }
                                save = true;
                            }
                        }
                        Action::Remove(_)
                            if confirm(
                                l("Remove This Account?", "移除这个账户？"),
                                l(
                                    "This only deletes the sign-in saved by QuotaKite. Sign-ins elsewhere aren't affected.",
                                    "只会删除 QuotaKite 保存的这份登录，不影响其他位置的登录。",
                                ),
                                l("Remove", "移除"),
                            ) =>
                        {
                            job = Some(Job::Remove(account.clone()))
                        }
                        _ => {}
                    }
                }
                Action::Plugin if !d.integrations.busy => {
                    let on = d.integrations.plugin;
                    if confirm(
                        "Claude Code",
                        if on {
                            l(
                                "Uninstall the QuotaKite plugin? Live quota updates will stop.",
                                "卸载 QuotaKite 插件并停止实时额度更新？",
                            )
                        } else {
                            l(
                                "Install the live quota plugin for new sessions. It stores usage percentages, reset times and desktop account email locally. It does not read conversations.",
                                "为新会话安装实时额度插件。仅在本机保存用量百分比、重置时间和桌面账户邮箱，不读取对话。",
                            )
                        },
                        if on {
                            l("Disconnect", "断开")
                        } else {
                            l("Connect", "连接")
                        },
                    ) {
                        job = Some(Job::Plugin(!on))
                    }
                }
                Action::Shell(i) => {
                    if let Some(&(name, on, old)) = d.integrations.shells.get(i) {
                        let remove = on && !old;
                        let detail = if remove {
                            l(
                                "Remove the QuotaKite block from your shell profile. Removing the last integration resets terminal account choices. Open a new terminal afterward.",
                                "移除 Shell 配置中的 QuotaKite 区块。移除最后一个集成会恢复终端默认账户。请新开终端。",
                            )
                        } else {
                            l(
                                "Add the QuotaKite terminal commands to your shell profile. Open a new terminal afterward. Automatic switching is optional.",
                                "在 Shell 配置中添加 QuotaKite 终端命令。完成后新开终端，无需开启自动切换。",
                            )
                        };
                        if confirm(
                            name,
                            detail,
                            if remove {
                                l("Remove", "移除")
                            } else if old {
                                l("Update", "更新")
                            } else {
                                l("Install", "安装")
                            },
                        ) {
                            job = Some(Job::Shell(i, !remove))
                        }
                    }
                }
                Action::CursorHooks => {
                    let connected = d.integrations.cursor;
                    if confirm(
                        "Cursor Agent",
                        if connected {
                            l(
                                "Remove QuotaKite commands from ~/.cursor/hooks.json.",
                                "从 ~/.cursor/hooks.json 移除 QuotaKite 命令。",
                            )
                        } else {
                            l(
                                "Add commands to ~/.cursor/hooks.json to track only sessions started through the shell integration.",
                                "在 ~/.cursor/hooks.json 添加命令，只跟踪通过终端集成启动的会话。",
                            )
                        },
                        if connected {
                            l("Disconnect", "断开")
                        } else {
                            l("Connect", "连接")
                        },
                    ) {
                        job = Some(Job::Cursor(!connected))
                    }
                }
                Action::Plugin => {}
            }
            if save {
                self.save()
            }
            if let Some(job) = job {
                self.run(job, host)
            }
            if next.is_empty() {
                break;
            }
            if let Some(action) = host.menu(&next) {
                a = action
            } else {
                break;
            }
        }
        Outcome::Render
    }
}

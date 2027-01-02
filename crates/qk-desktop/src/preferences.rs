use super::*;
use Color::*;
use Weight::*;

enum Control {
    Toggle(bool),
    Check(bool, Option<(usize, bool)>),
    Menu(String),
    Command(String),
    Busy,
}
use Control::*;
struct Setting {
    action: Action,
    title: String,
    detail: String,
    control: Control,
}
impl Setting {
    fn compact(&self) -> bool {
        matches!(
            self.action,
            Action::Share(_) | Action::Auto(_) | Action::Order(_)
        )
    }
    fn height(&self, win: bool) -> f64 {
        let h = if self.compact() {
            34.
        } else if self.detail.is_empty() {
            46.
        } else {
            54.
        };
        if win { h + 2. } else { h }
    }
}
impl Desktop {
    pub fn order_title(&self, custom: bool) -> &'static str {
        if custom {
            self.l("Custom order", "自定义顺序")
        } else {
            self.l("Most quota left", "剩余额度优先")
        }
    }
    fn preferences(&self, tab: Tab) -> Vec<Setting> {
        let mut rows = vec![];
        let mut add = |action, title: &str, detail: &str, control| {
            rows.push(Setting {
                action,
                title: title.to_owned(),
                detail: detail.to_owned(),
                control,
            })
        };
        let s = &self.settings;
        let i = &self.integrations;
        match tab {
            Tab::General => {
                add(
                    Action::Language,
                    self.l("Language", "语言"),
                    "",
                    Menu(self.l("English", "简体中文").into()),
                );
                if let Some(on) = i.login {
                    add(
                        Action::Login,
                        self.l("Launch at Login", "登录时启动"),
                        "",
                        Toggle(on),
                    )
                }
                add(
                    Action::Tokens,
                    self.l("Count Token Usage", "统计 Token 用量"),
                    self.l(
                        "Turning this off clears saved totals",
                        "关闭后会清除已保存的用量统计",
                    ),
                    Toggle(s.counts_tokens),
                );
                add(
                    Action::Updates,
                    self.l("Check for Updates Automatically", "自动检查更新"),
                    if self.win() {
                        self.l("Show new versions in the tray", "有新版本时在托盘提示")
                    } else {
                        self.l(
                            "Show new versions in the menu bar",
                            "有新版本时在菜单栏提示",
                        )
                    },
                    Toggle(s.checks_for_updates),
                );
            }
            Tab::Accounts => {
                let n = self.accounts.len();
                let summary = if n == 0 {
                    self.l("No accounts detected", "未检测到账户").into()
                } else if self.zh() {
                    format!("{n} 个账户")
                } else if n == 1 {
                    "1 account".into()
                } else {
                    format!("{n} accounts")
                };
                add(
                    Action::Add,
                    self.l("Add Tool or Account", "添加工具或账户"),
                    "",
                    Menu(summary),
                );
                for p in TERMINAL
                    .into_iter()
                    .filter(|p| s.terminal_defaults.contains_key(p.id(self.platform())))
                {
                    let detail = self
                        .accounts
                        .iter()
                        .find(|a| a.provider == p && a.is_terminal() && s.active(a))
                        .map_or(
                            self.l("Selected account unavailable", "所选账户不可用"),
                            |a| self.name(a),
                        );
                    add(
                        Action::Reset(p),
                        &format!("{} · {}", p.name(), self.l("New sessions", "新终端会话")),
                        detail,
                        Command(self.l("Use CLI Default", "恢复默认账户").into()),
                    );
                }
                for a in &self.accounts {
                    let key = self.key(a);
                    let status = if s.hidden.contains(&key) {
                        self.l("Hidden", "已隐藏")
                    } else if !s
                        .menu_bar
                        .get(&key)
                        .copied()
                        .unwrap_or_else(|| s.monitors(a))
                    {
                        self.l("Panel only", "仅面板")
                    } else if self.win() {
                        self.l("Tray", "托盘")
                    } else {
                        self.l("Menu bar", "菜单栏")
                    };
                    add(
                        Action::Account(a.clone()),
                        a.provider.name(),
                        self.name(a),
                        Menu(status.into()),
                    );
                }
            }
            Tab::Terminal => {
                let installed = i
                    .shells
                    .iter()
                    .filter(|(_, on, _)| *on)
                    .map(|a| a.0)
                    .collect::<Vec<_>>()
                    .join(" · ");
                add(
                    Action::Integrations,
                    self.l("Shell Integration", "终端集成"),
                    self.l(
                        "Select accounts below, then start a session",
                        "勾选下方账户后启动终端会话",
                    ),
                    Menu(if installed.is_empty() {
                        self.l("Set up", "去安装").into()
                    } else {
                        installed
                    }),
                );
                for p in TERMINAL {
                    let mut seen = BTreeSet::new();
                    let group: Vec<_> = self
                        .accounts
                        .iter()
                        .filter(|a| a.provider == p && a.is_terminal() && seen.insert(&a.id))
                        .collect();
                    let chosen = s.approved(p, &self.accounts);
                    let rule = s.switching(p);
                    let count = chosen.len();
                    let hint = if !group.iter().any(|a| s.active(a)) {
                        if p.uses_open_code() {
                            if group.is_empty() {
                                self.l("Add API keys for OpenCode", "为 OpenCode 添加 API 密钥")
                            } else {
                                self.l(
                                    "Click Switch in the quota panel",
                                    "请在额度面板点“切换”选择密钥",
                                )
                            }
                        } else {
                            self.l("Sign in to the default account", "请先登录默认账户")
                        }
                    } else if group.len() < 2 {
                        self.l("Add another account", "请再添加一个账户")
                    } else if count == 0 {
                        self.l(
                            "Select the default and one more",
                            "请选择默认账户和至少一个其他账户",
                        )
                    } else if !chosen.iter().any(|a| s.active(a)) {
                        self.l("Select the default account", "请选择默认账户")
                    } else if chosen
                        .iter()
                        .find(|a| s.active(a))
                        .is_some_and(|a| !chosen.iter().any(|b| a.can_continue(b)))
                    {
                        self.l("Select another account", "请再选择一个账户")
                    } else if p.uses_open_code() {
                        self.l(
                            "Use opencode -m provider/model",
                            "运行 opencode -m 服务/模型",
                        )
                    } else if p == Provider::Cursor && !i.cursor {
                        self.l(
                            "Connect Cursor Agent in Integrations",
                            "请在工具集成中连接 Cursor Agent",
                        )
                    } else {
                        ""
                    };
                    let summary = if !hint.is_empty() {
                        hint.to_owned()
                    } else if self.zh() {
                        format!("已选 {count} 个账户")
                    } else {
                        format!("{count} accounts selected")
                    };
                    let title = if p.uses_open_code() && p != Provider::OpenCodeGo {
                        format!("OpenCode · {}", p.name())
                    } else {
                        p.name().to_owned()
                    };
                    add(
                        Action::Setup(p),
                        &title,
                        &summary,
                        Command(self.l("Add", "添加").into()),
                    );
                    add(
                        Action::Auto(p),
                        self.l("Auto-switch at quota limit", "额度用尽时自动切换"),
                        "",
                        Toggle(rule.enabled),
                    );
                    if count >= 2 {
                        add(
                            Action::Order(p),
                            self.l("Switch order", "切换顺序"),
                            "",
                            Menu(self.order_title(rule.custom).into()),
                        )
                    }
                    let ranked = count >= 2 && rule.custom;
                    let group = if ranked {
                        chosen
                            .into_iter()
                            .chain(
                                group
                                    .into_iter()
                                    .filter(|a| !s.terminal_accounts.contains(&self.key(a))),
                            )
                            .collect()
                    } else {
                        group
                    };
                    for (n, a) in group.into_iter().enumerate() {
                        add(
                            Action::Share(a.clone()),
                            self.name(a),
                            if s.active(a) {
                                self.l("Default", "默认")
                            } else {
                                ""
                            },
                            Check(
                                s.terminal_accounts.contains(&self.key(a)),
                                (ranked && n < count).then_some((n + 1, n + 1 < count)),
                            ),
                        );
                    }
                }
            }
            Tab::Integrations => {
                let command = |on| {
                    Command(
                        if on {
                            self.l("Disconnect", "断开")
                        } else {
                            self.l("Connect", "连接")
                        }
                        .to_owned(),
                    )
                };
                add(
                    Action::Plugin,
                    self.l("Claude Code Live Data", "Claude Code 实时数据"),
                    self.l(
                        "Update quotas after each message",
                        "每条消息后更新 Claude 额度",
                    ),
                    if i.busy { Busy } else { command(i.plugin) },
                );
                for (n, &(name, installed, old)) in i.shells.iter().enumerate() {
                    let label = if old {
                        self.l("Update", "更新")
                    } else if installed {
                        self.l("Remove", "移除")
                    } else {
                        self.l("Install", "安装")
                    };
                    add(
                        Action::Shell(n),
                        name,
                        self.l("Switch accounts in the terminal", "在终端中切换账户"),
                        Command(label.to_owned()),
                    )
                }
                add(
                    Action::CursorHooks,
                    "Cursor Agent",
                    self.l(
                        "Detect prompts and quota failures",
                        "识别会话和额度耗尽事件",
                    ),
                    command(i.cursor),
                )
            }
        }
        rows
    }
}
impl Painter<'_> {
    pub fn preferences(&mut self, tab: Tab, max: f64) {
        let d = self.d;
        let close = rect(
            self.right - self.scalar(24., 26.),
            10.,
            self.scalar(26., 28.),
            self.scalar(26., 28.),
        );
        self.icon(rect(14., self.scalar(12., 13.), 22., 22.), None);
        self.text(
            d.l("QuotaKite Settings", "QuotaKite 设置"),
            40.,
            14.,
            14.,
            Semibold,
            Primary,
            250.,
        );
        self.symbol("xmark.circle.fill", close, 16., Secondary);
        self.button(close, d.l("Close", "关闭"), Action::Close);
        let width = (self.right - 16.) / 4.;
        let symbols = [
            "slider.horizontal.3",
            "person.2",
            "arrow.triangle.2.circlepath",
            "puzzlepiece.extension",
        ];
        for (i, t) in Tab::ALL.into_iter().enumerate() {
            let r = rect(16. + width * i as f64, self.scalar(46., 48.), width, 50.);
            let c = if t == tab { Accent } else { Secondary };
            if t == tab {
                self.fill(r, 9., Accent, 0.12)
            }
            self.symbol(symbols[i], rect(r.x, r.y - 9., r.w, r.h), 15., c);
            self.center(
                t.title(d),
                r,
                r.y + self.scalar(29., 28.),
                11.,
                if self.win { Semibold } else { Medium },
                c,
            );
            if t == tab {
                self.readable()
            }
            self.button(r, t.title(d), Action::Tab(t));
        }
        let rows = d.preferences(tab);
        let top = self.scalar(106., 108.);
        let total = top + 8. + rows.iter().map(|r| r.height(self.win)).sum::<f64>();
        let offset = self.viewport(top, total, max);
        let mut y = top - offset;
        for row in rows {
            let h = row.height(self.win);
            let area = rect(16., y, self.right - 16., h);
            let value = match &row.control {
                Toggle(on) | Check(on, _) => {
                    if *on {
                        d.l("On", "开")
                    } else {
                        d.l("Off", "关")
                    }
                }
                Menu(t) | Command(t) => t,
                Busy => d.l("Working…", "处理中…"),
            };
            let label = [row.title.as_str(), &row.detail, value]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            self.button(area, label.clone(), row.action.clone());
            if y + h > top && y < self.f.height {
                self.f
                    .tips
                    .push((rect(area.x, y.max(top), area.w, y + h - y.max(top)), label));
                if self.v.hover.as_ref() == Some(&row.action) {
                    self.fill(area.inset(-6., 2.), 7., Accent, 0.07)
                }
                if !row.compact() {
                    self.fill(rect(16., y, area.w, 0.5), 0., Separator, 1.)
                }
                self.setting(&row, area);
            }
            y += h;
        }
        self.end(offset);
    }
    fn setting(&mut self, row: &Setting, area: Rect) {
        let y = area.y + area.h / 2.;
        let right = self.right;
        let tile = rect(16., y - 12., 24., 24.);
        let symbol = match &row.action {
            Action::Language => Some(("globe", Blue)),
            Action::Login => Some(("power", Green)),
            Action::Tokens => Some(("chart.bar.fill", Purple)),
            Action::Updates => Some(("arrow.down.circle", Orange)),
            Action::Add => Some(("plus", Accent)),
            Action::Shell(_) | Action::Integrations => Some(("terminal", Secondary)),
            _ => None,
        };
        if let Some((name, c)) = symbol {
            self.fill(tile, 6., c, 0.14);
            self.symbol(name, tile, 13., c)
        } else {
            let provider = match &row.action {
                Action::Account(a) => Some(a.provider),
                Action::Setup(p) | Action::Reset(p) => Some(*p),
                Action::Plugin => Some(Provider::Claude),
                Action::CursorHooks => Some(Provider::Cursor),
                _ => None,
            };
            if let Some(p) = provider {
                self.icon(tile, Some(p))
            }
        }
        let mut edge = right;
        match &row.control {
            Toggle(on) => {
                self.fill(
                    rect(right - 32., y - 10., 32., 20.),
                    10.,
                    if *on { Accent } else { Primary },
                    if *on { 1. } else { self.scalar(0.24, 0.26) },
                );
                self.fill(
                    rect(right - if *on { 18. } else { 30. }, y - 8., 16., 16.),
                    8.,
                    White,
                    1.,
                );
                edge -= 32.;
            }
            Menu(t) => {
                self.symbol(
                    "chevron.right",
                    rect(right - 10., y - 8., 10., 16.),
                    10.,
                    Secondary,
                );
                edge -= 16.
                    + self.text(
                        t,
                        right - 16.,
                        y - self.scalar(7., 8.),
                        11.5,
                        Regular,
                        Secondary,
                        -150.,
                    );
            }
            Command(t) => {
                let weight = if self.win { Semibold } else { Medium };
                let w = (self.width(t, 12., weight) + 18.).max(54.);
                let area = rect(right - w, y - 12., w, 24.);
                self.fill(area, 7., Accent, 0.12);
                self.center(t, area, y - self.scalar(7.5, 8.), 12., weight, Accent);
                self.readable();
                edge -= w;
            }
            Busy => {
                edge -= self.text(
                    self.d.l("Working…", "处理中…"),
                    right,
                    y - 7.,
                    11.,
                    Regular,
                    Secondary,
                    -105.,
                );
            }
            Check(on, rank) => {
                let side = self.scalar(17., 18.);
                let check = rect(right - side, y - side / 2., side, side);
                self.fill(
                    check,
                    5.,
                    if *on { Accent } else { Primary },
                    if *on { 1. } else { 0.28 },
                );
                if *on {
                    self.symbol("checkmark", check, 10., White)
                } else {
                    self.fill(check.inset(1.5, 1.5), 3.5, Background, 1.)
                }
                if let Some((n, down)) = rank
                    && let Action::Share(a) = &row.action
                {
                    self.text(n.to_string(), 36., y - 7., 11., Semibold, Secondary, -20.);
                    for (step, active, symbol) in
                        [(-1, *n > 1, "chevron.up"), (1, *down, "chevron.down")]
                    {
                        let frame = rect(
                            right - if step < 0 { 84. } else { 56. },
                            area.y,
                            28.,
                            area.h,
                        );
                        self.symbol(symbol, frame, 11., if active { Accent } else { Disabled });
                        let label = if step < 0 {
                            self.d.l("Move up", "上移")
                        } else {
                            self.d.l("Move down", "下移")
                        };
                        self.button(
                            frame,
                            format!("{label} · {}", row.title),
                            Action::Move(a.clone(), step),
                        );
                    }
                }
                let space = if rank.is_some() { 56. } else { 0. };
                let w = self.text(
                    &row.title,
                    50.,
                    y - 8.,
                    12.5,
                    Regular,
                    Primary,
                    area.w - if row.detail.is_empty() { 65. } else { 118. } - space,
                );
                self.text(&row.detail, 58. + w, y - 7., 11., Medium, Secondary, 65.);
                return;
            }
        }
        let limit = (edge - 58.).max(0.);
        if row.compact() {
            self.text(&row.title, 50., y - 8., 12.5, Regular, Primary, limit);
            return;
        }
        self.text(
            &row.title,
            50.,
            y - if row.detail.is_empty() { 8. } else { 17. },
            13.,
            Semibold,
            Primary,
            limit,
        );
        if !row.detail.is_empty() {
            self.text(&row.detail, 50., y + 2., 11.5, Regular, Secondary, limit);
        }
    }
}

use super::*;
use Color::*;
use Weight::*;

impl Desktop {
    fn tags(&self, s: &Summary<'_>, now: Time) -> Vec<(String, Color)> {
        let mut tags = vec![];
        let zh = self.zh();
        if let Some(w) = s.high.first() {
            let n = s.high.len();
            tags.push((
                if n == 1 {
                    format!(
                        "{} {}%",
                        self.label(w, false),
                        w.used.unwrap_or_default().round()
                    )
                } else if zh {
                    format!("{n} 项快用完")
                } else {
                    format!("{n} low")
                },
                Orange,
            ));
        }
        if let Some(w) = s.ending.first() {
            let n = s.ending.len();
            let name = self.label(w, false);
            let time = countdown(w.resets_at.unwrap(), now, zh, false);
            tags.push((
                match (n, zh) {
                    (1, true) => format!("{name} 剩 {time}"),
                    (1, false) => format!("{name}: {time} left"),
                    (_, true) => format!("{n} 项快重置，最早 {time}"),
                    _ => format!("{n} reset soon, first {time}"),
                },
                Purple,
            ))
        }
        if let Some(w) = s.idle.first() {
            let n = s.idle.len();
            tags.push((
                if n == 1 {
                    format!("{} 0%", self.label(w, false))
                } else if zh {
                    format!("{n} 项 0%")
                } else {
                    format!("{n} at 0%")
                },
                Green,
            ));
        }
        if let Some(problem) = s.problem {
            tags.push((
                match problem {
                    Problem::Refresh => self.l("Needs refresh", "待刷新"),
                    Problem::Failed => self.l("Check failed", "查询失败"),
                }
                .into(),
                Gray,
            ))
        }
        tags
    }
}
impl Painter<'_> {
    pub fn quota(&mut self, limit: f64) {
        let d = self.d;
        let rows = d.rows(self.now);
        let menu = self.menu();
        let refresh = rect(menu.x - self.scalar(28., 30.), 11., menu.w, menu.h);
        let usage = rect(refresh.x - self.scalar(26., 30.), 11., menu.w, menu.h);
        let header = self.scalar(46., 48.);
        self.icon(rect(14., self.scalar(13., 14.), 20., 20.), None);
        let x =
            36. + self.text(
                "QuotaKite",
                36.,
                self.scalar(15., 14.),
                13.,
                Semibold,
                Primary,
                130.,
            ) + 6.;
        if d.settings.counts_tokens {
            self.fill(usage.inset(2., 1.), 6., Accent, 0.12);
            self.symbol("chart.bar.fill", usage, 12., Accent);
            let label = d.l("View token usage", "查看 Token 用量");
            self.f.tips.push((usage, label.into()));
            self.button(usage, label, Action::Usage);
        }
        self.symbol(
            "arrow.clockwise",
            refresh,
            12.,
            if d.refreshing { Disabled } else { Secondary },
        );
        self.button(refresh, d.l("Refresh", "刷新"), Action::Refresh);
        let edge = if d.settings.counts_tokens {
            usage.x
        } else {
            refresh.x
        };
        self.overview(&rows, x, edge - self.scalar(4., 6.));
        if rows.is_empty() {
            self.f.height = header
                + if d.loaded {
                    self.scalar(66., 76.)
                } else {
                    self.scalar(44., 48.)
                };
            let t = if d.loaded {
                d.l(
                    if self.win {
                        "No signed-in AI tools were detected on this PC."
                    } else {
                        "No signed-in AI tools found on this Mac"
                    },
                    "没有在本机检测到已登录的 AI 工具",
                )
            } else {
                d.l("Loading…", "正在读取…")
            };
            self.text(
                t,
                16.,
                header + self.scalar(8., 10.),
                12.,
                Regular,
                Secondary,
                self.right - 16.,
            );
            if d.loaded {
                let r = rect(
                    16.,
                    header + self.scalar(28., 34.),
                    self.scalar(160., 116.),
                    self.scalar(24., 26.),
                );
                let t = d.l(
                    if self.win {
                        "Add Manually…"
                    } else {
                        "Add a tool…"
                    },
                    "手动添加…",
                );
                if self.win {
                    self.fill(r, 6., Track, 1.);
                    self.center(t, r, r.y + 5., 12., Regular, Primary)
                } else {
                    self.text(t, r.x, r.y + 4., 12., Medium, Accent, r.w);
                }
                self.button(r, t, Action::Add)
            }
            return;
        }
        let product = self.scalar(52., 54.);
        let line = self.scalar(20., 21.);
        let account = line - 1.;
        let mut total = header + 4.;
        let groups = rows.chunk_by(|a, b| a.account.provider == b.account.provider);
        for g in groups.clone() {
            total += product;
            if self.v.expanded.contains(&g[0].account.provider) {
                total += g
                    .iter()
                    .map(|r| account + r.windows().len().max(1) as f64 * line + 8.)
                    .sum::<f64>()
                    + 2.;
            }
        }
        let offset = self.viewport(header, total, limit);
        let mut y = header - offset;
        let today = d.usage.daily(self.now.with_timezone(&Local).date_naive());
        for g in groups {
            let p = g[0].account.provider;
            let open = self.v.expanded.contains(&p);
            let summary = Summary::new(g, d.platform(), self.now);
            let action = Action::Expand(p);
            let mut description = p.name().to_owned();
            description.push_str(if open {
                d.l(", expanded", "，已展开")
            } else {
                d.l(", collapsed", "，已折叠")
            });
            for row in g {
                description += &format!(" · {}", row.name);
                for w in row.windows() {
                    description += &format!(
                        " {} {}",
                        d.label(w, false),
                        w.current(self.now).map_or_else(
                            || d.l("Unlimited", "不限量").to_owned(),
                            |v| format!("{}%", v.round())
                        )
                    );
                    if let Some(t) = d.clock(w, self.now, true) {
                        description += &format!(" {t}")
                    }
                }
                if row.windows().is_empty() {
                    description += &format!(" {}", d.failure(row.error))
                }
            }
            self.button(rect(0., y, self.f.width, product), description, action);
            self.fill(rect(16., y, self.right - 16., 0.5), 0., Separator, 1.);
            self.product(g, &summary, y, open, today.get(&p).map(|t| t.total()));
            y += product;
            if open {
                for (i, r) in g.iter().enumerate() {
                    if i > 0 {
                        y += 8.
                    }
                    self.account(r, y);
                    y += account;
                    if r.windows().is_empty() {
                        self.text(
                            d.failure(r.error),
                            self.scalar(50., 52.),
                            y + 2.,
                            11.,
                            Regular,
                            Detail,
                            self.right - 52.,
                        );
                        y += line;
                    }
                    for w in r.windows() {
                        self.window(w, r, y);
                        y += line;
                    }
                }
                y += 10.;
            }
        }
        self.end(offset);
    }
    fn overview(&mut self, rows: &[Row<'_>], left: f64, mut edge: f64) {
        let d = self.d;
        if d.refreshing {
            self.text(
                d.l("Refreshing…", "刷新中…"),
                edge,
                16.,
                11.,
                Regular,
                Secondary,
                -125.,
            );
            return;
        }
        let mut count = [0; 3];
        for w in rows.iter().flat_map(Row::windows) {
            count[0] += usize::from(w.idle(self.now));
            count[1] += usize::from(w.ending(self.now));
            count[2] += usize::from(w.level(self.now) != Level::Normal);
        }
        let largest = if count.contains(&0) {
            0
        } else {
            *count.iter().max().unwrap()
        };
        let (size, inset, gap) = if largest == 0 {
            (11., 9., 10.)
        } else if largest >= 10 {
            (9.5, 8., 4.)
        } else if d.zh() {
            (10.5, 8., 8.)
        } else {
            (10., 8., 4.)
        };
        let ending = d.l(
            if largest >= 10 { "Soon" } else { "Resets soon" },
            if largest >= 100 {
                "重置"
            } else {
                "快重置"
            },
        );
        let low = d.l(
            "Low",
            if largest >= 100 {
                "将尽"
            } else {
                "快用完"
            },
        );
        for ((t, c), n) in [("0%", Green), (ending, Purple), (low, Orange)]
            .into_iter()
            .zip(count)
        {
            if n == 0 || edge - inset <= left {
                continue;
            }
            edge -= self.text(
                format!("{t} {n}"),
                edge,
                16.,
                size,
                Medium,
                Secondary,
                -(edge - left - inset),
            ) + inset;
            self.fill(rect(edge, self.scalar(20., 21.), 6., 6.), 3., c, 1.);
            edge -= gap;
        }
    }
    fn product(&mut self, g: &[Row<'_>], s: &Summary<'_>, y: f64, open: bool, tokens: Option<u64>) {
        let d = self.d;
        let p = g[0].account.provider;
        let x = self.scalar(50., 52.);
        let edge = self.right - self.scalar(16., 17.);
        self.icon(rect(16., y + self.scalar(14., 15.), 24., 24.), Some(p));
        let width = self.text(
            p.name(),
            x,
            y + self.scalar(9., 8.),
            13.,
            Semibold,
            Primary,
            155.,
        );
        if g.len() > 1 {
            let t = if d.zh() {
                format!("{} 个账户", g.len())
            } else {
                format!("{} accounts", g.len())
            };
            self.text(
                t,
                x + width + 6.,
                y + self.scalar(11., 10.5),
                10.5,
                Regular,
                Detail,
                (edge - x - width - 56.).max(0.),
            );
        }
        self.symbol(
            if open {
                "chevron.down"
            } else {
                "chevron.right"
            },
            rect(self.right - 9., y + self.scalar(20., 21.), 10., 12.),
            9.,
            Secondary,
        );
        let y2 = y + self.scalar(28., 29.);
        let y1 = y + self.scalar(7., 6.);
        let mut detail = 0.;
        let has = g.iter().any(|r| r.reading.is_some());
        if let Some((w, n)) = s.headline {
            let c = if n >= 80. {
                tint(n)
            } else if w.idle(self.now) {
                Green
            } else {
                Primary
            };
            self.text(
                format!("{}%", n.round() as i32),
                edge,
                y1,
                15.,
                Semibold,
                c,
                -90.,
            );
            if self.win && c != Primary {
                self.readable()
            }
            let limit = self.scalar(160., 165.);
            detail = self.text(
                format!("{} · {}", d.label(w, false), d.reset(w, self.now)),
                edge,
                y2,
                10.5,
                Regular,
                Detail,
                -limit,
            );
            if let Some(t) = d.clock(w, self.now, true) {
                self.f
                    .tips
                    .push((rect(edge - limit, y, limit, self.scalar(52., 54.)), t))
            }
        } else if let Some(n) = tokens.filter(|_| !has && d.settings.counts_tokens) {
            self.text(short(n), edge, y1, 15., Semibold, Primary, -100.);
            detail = self.text(
                d.l("tokens today", "今天的 Token"),
                edge,
                y2,
                10.5,
                Regular,
                Detail,
                -150.,
            );
        } else {
            let text = if has {
                d.l("Unlimited", "不限量")
            } else if g.iter().any(|r| r.error.is_some()) {
                d.l("No data", "无数据")
            } else {
                d.l("Loading…", "正在读取…")
            };
            self.text(text, edge, y + 10., 12., Regular, Secondary, -118.);
        }
        let tags = d.tags(s, self.now);
        if tags.is_empty() {
            self.text(
                if g.len() == 1 {
                    g[0].name
                } else {
                    d.l("All good", "状态正常")
                },
                x,
                y2,
                10.5,
                Regular,
                Detail,
                (edge - detail - 8. - x).max(0.),
            );
        }
        let mut xx = x;
        for (t, c) in tags {
            let width = self.width(&t, 10., Medium) + self.scalar(10., 11.);
            if xx + width > edge - detail - 6. {
                break;
            }
            self.fill(
                rect(xx, y2 - 1., width, self.scalar(16., 17.)),
                4.5,
                c,
                self.scalar(0.16, 0.18),
            );
            self.text(
                t,
                xx + self.scalar(5., 5.5),
                y2 + 0.5,
                10.,
                Medium,
                c,
                width,
            );
            self.readable();
            xx += width + 5.;
        }
    }
    fn account(&mut self, row: &Row<'_>, y: f64) {
        let d = self.d;
        let a = row.account;
        let key = d.key(a);
        let mut x = self.scalar(50., 52.);
        let mut edge = self.right;
        if row.active {
            self.fill(rect(x, y + self.scalar(5.5, 6.5), 5., 5.), 2.5, Green, 1.);
            x += self.scalar(9., 10.)
        }
        if a.is_terminal() {
            let opts: Vec<_> = d
                .sessions
                .iter()
                .filter(|o| o.destination == key)
                .cloned()
                .collect();
            for switch in [true, false] {
                if (switch && row.active) || (!switch && opts.is_empty()) {
                    continue;
                }
                let name = row.name;
                let (t, desc, action) = if switch {
                    let p = if self.win {
                        a.provider.name()
                    } else {
                        a.provider.id(d.platform())
                    };
                    (
                        d.l("Switch", "切换"),
                        if d.zh() {
                            format!("新启动的 {p} 会话使用 {name}")
                        } else {
                            format!("Use {name} for new {p} sessions")
                        },
                        Action::Switch(a.clone()),
                    )
                } else if opts.len() == 1 {
                    let o = &opts[0];
                    let title = if o.cancel {
                        d.l("Cancel", "取消接续")
                    } else if o.session.busy {
                        d.l("After turn", "本轮后接续")
                    } else {
                        d.l("Continue", "接续")
                    };
                    (
                        title,
                        format!("{} · {name}", o.label(d.settings.language)),
                        Action::Sessions(opts.clone()),
                    )
                } else {
                    (
                        d.l("Sessions…", "选择会话…"),
                        if d.zh() {
                            format!("选择要用 {name} 接续的会话")
                        } else {
                            format!("Choose a session to continue as {name}")
                        },
                        Action::Sessions(opts.clone()),
                    )
                };
                let w = if switch {
                    self.scalar(50., 52.)
                } else {
                    self.scalar(72., 74.)
                };
                let r = rect(edge - w, y - 2., w, self.scalar(21., 22.));
                let c = if !switch && opts.len() == 1 && opts[0].cancel {
                    Orange
                } else {
                    Accent
                };
                self.fill(r.inset(1., 1.5), 5., c, 0.13);
                self.center(t, r, y + 1.5, 10.5, Semibold, c);
                self.readable();
                self.f.tips.push((r, desc.clone()));
                self.button(r, desc, action);
                edge = r.x - 4.;
            }
        }
        let compact = edge - x < 190.;
        let mut used = 0.;
        if let Some(r) = row.reading
            && !compact
        {
            let mut note = d.ago(r.at, self.now);
            if row.stale {
                note += d.l(", ", "，");
                note += &row.error.map_or_else(
                    || d.l("may be outdated", "可能已变").to_owned(),
                    |e| d.failure(Some(e)),
                );
            }
            used = self.text(
                note,
                edge,
                y + 1.,
                10.5,
                Regular,
                if row.stale { Orange } else { Detail },
                -self
                    .scalar(170., 175.)
                    .min(edge - x - self.scalar(124., 128.)),
            );
            if row.stale && self.win {
                self.readable()
            }
        }
        let prefix = if d.sessions.iter().any(|o| o.session.source == key) {
            Some(d.l("In session", "会话中"))
        } else {
            row.reading.and_then(|r| r.plan.as_deref())
        };
        let name = prefix
            .filter(|s| !s.is_empty())
            .map_or_else(|| row.name.to_owned(), |s| format!("{s} · {}", row.name));
        self.text(
            name,
            x,
            y + 1.,
            11.,
            Regular,
            if compact && row.stale {
                Orange
            } else {
                Secondary
            },
            (edge - x - used - 8.).max(0.),
        );
    }
    fn window(&mut self, w: &Window, row: &Row<'_>, y: f64) {
        let d = self.d;
        let x = self.scalar(50., 52.);
        let grouped = row.windows().iter().any(|w| w.group.is_some());
        let bar = x + if grouped {
            self.scalar(90., 92.)
        } else {
            self.scalar(52., 56.)
        };
        let percent = self.right - self.scalar(132., 136.);
        self.text(
            d.label(w, true),
            x,
            y + 2.,
            if grouped { 10.5 } else { 11. },
            Regular,
            Secondary,
            bar - x - 4.,
        );
        let Some(n) = w.current(self.now) else {
            let mut t = d.l("Unlimited", "不限量").to_owned();
            if let Some(c) = w.credits {
                let c = c as i64;
                t += &if d.zh() {
                    format!(" · 已用 {c} credits")
                } else {
                    format!(" · {c} credits used")
                }
            }
            self.text(t, bar, y + 2., 11., Regular, Secondary, self.right - bar);
            return;
        };
        let n = n.clamp(0., 100.);
        let mut track = rect(bar, y + self.scalar(6.5, 7.5), percent - 40. - bar, 5.);
        self.fill(track, 2.5, Track, 1.);
        if n > 0. {
            track.w = (track.w * n / 100.).max(5.);
            let alpha = if row.active && !row.stale { 1. } else { 0.6 };
            self.f.items.push(Draw::Gradient(track, tint(n), alpha));
        }
        let c = if w.idle(self.now) {
            Green
        } else if row.stale {
            Detail
        } else if n >= 80. {
            tint(n)
        } else {
            Primary
        };
        self.text(
            format!("{}%", n.round() as i32),
            percent,
            y + 1.5,
            11.5,
            Semibold,
            c,
            -40.,
        );
        if c == Green || self.win && matches!(c, Orange | Red) {
            self.readable()
        }
        if let Some(time) = d.clock(w, self.now, false) {
            self.text(
                time,
                self.right - self.scalar(62., 64.),
                y + 2.,
                10.,
                Regular,
                Secondary,
                -76.,
            );
            self.f.tips.push((
                rect(x, y, self.right - x, self.scalar(20., 21.)),
                d.clock(w, self.now, true).unwrap(),
            ));
        }
        let ending = w.ending(self.now);
        self.text(
            d.reset(w, self.now),
            self.right,
            y + 2.,
            10.5,
            if ending { Semibold } else { Regular },
            if ending { Purple } else { Secondary },
            -70.,
        );
        if ending {
            self.readable()
        }
    }
}

use super::*;
use Color::*;
use Weight::*;

fn name(p: Provider) -> &'static str {
    match p {
        Provider::Claude => "Claude Code",
        Provider::Antigravity => "Gemini",
        _ => p.name(),
    }
}
fn digits(n: u64) -> String {
    let t = n.to_string();
    let mut result = String::new();
    for (i, c) in t.chars().enumerate() {
        if i > 0 && (t.len() - i).is_multiple_of(3) {
            result.push(',')
        }
        result.push(c)
    }
    result
}
impl Painter<'_> {
    pub fn usage(&mut self) {
        let d = self.d;
        let menu = self.menu();
        let back = rect(10., 11., 20., 24.);
        self.symbol("chevron.left", back, 12., Secondary);
        self.button(
            if self.win {
                rect(6., 8., 150., 32.)
            } else {
                back
            },
            d.l("Back", "返回"),
            Action::Back,
        );
        self.text(
            d.l("Token Usage", "Token 用量"),
            self.scalar(34., 32.),
            self.scalar(14., 13.),
            14.,
            Semibold,
            Primary,
            180.,
        );
        let today = self.now.with_timezone(&Local).date_naive();
        let days: Vec<_> = (0..30)
            .map(|i| d.usage.daily(today - Days::new(i)))
            .collect();
        let providers: Vec<_> = Provider::ALL
            .iter()
            .copied()
            .filter(|p| days.iter().any(|a| a.contains_key(p)))
            .collect();
        if providers.is_empty() {
            self.f.height = self.scalar(90., 92.);
            self.text(
                if d.scanning {
                    d.l("Counting…", "正在统计…")
                } else {
                    d.l(
                        "No token records found in the last 30 days",
                        "近 30 天没有找到 Token 记录",
                    )
                },
                16.,
                self.scalar(54., 56.),
                12.,
                Regular,
                Secondary,
                self.right - 16.,
            );
            return;
        }
        if d.scanning {
            self.text(
                d.l("Updating…", "统计中…"),
                menu.x - 4.,
                16.,
                11.,
                Regular,
                Secondary,
                -125.,
            );
        }
        let values: Vec<_> = days
            .iter()
            .take(14)
            .rev()
            .map(|a| {
                a.values()
                    .fold(0u64, |sum, t| sum.saturating_add(t.total()))
            })
            .collect();
        let hover = self.v.day.filter(|&i| i < 14);
        let index = hover.unwrap_or(13);
        let amounts = &days[13 - index];
        let cached = amounts
            .values()
            .fold(0u64, |sum, t| sum.saturating_add(t.cached));
        let missing = hover.is_some() && amounts.is_empty();
        let n = values[index];
        let total = if missing {
            "—".to_owned()
        } else if hover.is_none() || n >= 10_000_000_000 {
            short(n)
        } else {
            digits(n)
        };
        let size = if hover.is_none() {
            26.
        } else if total.len() > 11 {
            16.
        } else {
            20.
        };
        let w = self.text(
            total,
            16.,
            72. - size,
            size,
            Semibold,
            Primary,
            self.scalar(143., 150.),
        );
        let date = hover.map_or_else(
            || d.l("today", "今天").to_owned(),
            |i| (today - Days::new((13 - i) as u64)).to_string(),
        );
        self.text(
            date,
            23. + w,
            self.scalar(59., 60.),
            12.,
            Medium,
            if hover.is_some() { Accent } else { Secondary },
            125.,
        );
        if self.win && hover.is_some() {
            self.readable()
        }
        let note = if missing {
            d.l("No records", "暂无记录").to_owned()
        } else if d.zh() {
            format!("其中缓存 {}", short(cached))
        } else {
            format!("{} from cache", short(cached))
        };
        self.text(
            note,
            self.right,
            self.scalar(60., 61.),
            11.,
            Regular,
            Secondary,
            -self.scalar(100., 103.),
        );
        let top = *values.iter().max().unwrap();
        let step = (self.right - 11.) / 14.;
        for (i, &n) in values.iter().enumerate() {
            let h = (64. * n as f64 / top.max(1) as f64).max(2.);
            let x = 16. + i as f64 * step;
            if hover == Some(i) {
                self.fill(rect(x, 104., step - 5., 64.), 3., Accent, 0.13)
            }
            self.fill(
                rect(x, 168. - h, step - 5., h),
                2.5f64.min(h / 2.),
                if n == 0 { Primary } else { Accent },
                if n == 0 {
                    0.12
                } else if i == index {
                    1.
                } else {
                    0.5
                },
            );
            if hover.is_none() && n == top && n > 0 && i < 13 && !values[..i].contains(&n) {
                let t = short(n);
                let width = (self.measure)(&t, 10., Regular);
                self.text(
                    t,
                    (x + (step - 5. - width) / 2.).clamp(16., self.right - width),
                    154. - h,
                    10.,
                    Regular,
                    Secondary,
                    90.,
                );
            }
        }
        self.text(
            (today - Days::new(13)).format("%-m/%-d").to_string(),
            16.,
            172.,
            10.,
            Regular,
            Detail,
            90.,
        );
        self.text(
            d.l("Today", "今天"),
            self.right,
            172.,
            10.,
            Regular,
            Detail,
            -90.,
        );
        let columns = [self.right - 128., self.right - 62., self.right];
        let titles = if hover.is_some() {
            [
                d.l("Total", "合计"),
                d.l("New", "新增"),
                d.l("Cached", "缓存"),
            ]
        } else {
            [
                d.l("Today", "今天"),
                d.l("7 days", "7 天"),
                d.l("30 days", "30 天"),
            ]
        };
        for (x, t) in columns.into_iter().zip(titles) {
            self.text(t, x, 200., 10.5, Regular, Secondary, -60.);
        }
        let mut y = 222.;
        let mut partial = vec![];
        for p in providers {
            self.fill(rect(16., y - 2., self.right - 16., 0.5), 0., Separator, 1.);
            let side = self.scalar(20., 22.);
            self.icon(rect(16., y + self.scalar(5., 4.), side, side), Some(p));
            let ty = y + self.scalar(7., 6.);
            self.text(name(p), 24. + side, ty, 12.5, Medium, Primary, 120.);
            let counts = if hover.is_some() {
                amounts.get(&p).map_or([None; 3], |t| {
                    [Some(t.total()), Some(t.new), Some(t.cached)]
                })
            } else {
                [1, 7, 30].map(|n| {
                    Some(
                        days[..n]
                            .iter()
                            .filter_map(|a| a.get(&p))
                            .fold(0u64, |s, t| s.saturating_add(t.total())),
                    )
                })
            };
            for (i, n) in counts.into_iter().enumerate() {
                self.text(
                    n.map_or("—".into(), short),
                    columns[i],
                    ty,
                    12.5,
                    if i == 0 { Semibold } else { Regular },
                    if n.unwrap_or(0) == 0 { Detail } else { Primary },
                    -61.,
                );
            }
            if let Some(first) = days
                .iter()
                .rposition(|a| a.contains_key(&p))
                .filter(|&i| i < 29)
            {
                partial.push(format!(
                    "{} {}",
                    name(p),
                    (today - Days::new(first as u64)).format("%-m/%-d")
                ));
            }
            self.f.tips.push((
                rect(16., y, self.right - 16., 32.),
                format!(
                    "{} · {}",
                    name(p),
                    titles
                        .iter()
                        .zip(counts)
                        .map(|(t, n)| format!("{t} {}", n.map_or("—".into(), digits)))
                        .collect::<Vec<_>>()
                        .join(" · ")
                ),
            ));
            y += 32.;
        }
        y += 8.;
        let mut notes = vec![
            d.l(
                "Approximate. Includes context re-read from the cache.",
                "大致数字，包含从缓存重读的上下文。",
            )
            .to_owned(),
        ];
        for (i, pair) in partial.chunks(2).enumerate() {
            let prefix = if i == 0 {
                d.l("Records start: ", "最早记录：")
            } else {
                ""
            };
            notes.push(format!("{prefix}{}", pair.join(d.l(", ", "，"))));
        }
        for note in notes {
            self.text(note, 16., y, 10.5, Regular, Detail, self.right - 16.);
            y += 15.;
        }
        self.f.height = y + 14.;
    }
}

impl Painter<'_> {
    /// Keep Back and Menu fixed when the provider table exceeds the work area.
    pub(super) fn scroll_usage(&mut self, limit: f64) {
        let top = self.scalar(46., 48.);
        let total = self.f.height;
        let items = std::mem::take(&mut self.f.items);
        let mut content = Vec::new();
        for item in items {
            let fixed = match &item {
                Draw::Fill(r, ..)
                | Draw::Text(r, ..)
                | Draw::Image(r, ..)
                | Draw::Gradient(r, ..)
                | Draw::Symbol(r, ..) => r.y < top,
                _ => false,
            };
            if fixed {
                self.f.items.push(item)
            } else {
                content.push(item)
            }
        }
        let offset = self.viewport(top, total, limit);
        for mut item in content {
            match &mut item {
                Draw::Fill(r, ..)
                | Draw::Text(r, ..)
                | Draw::Image(r, ..)
                | Draw::Gradient(r, ..)
                | Draw::Symbol(r, ..)
                | Draw::Clip(r) => r.y -= offset,
                Draw::EndClip => {}
            }
            self.f.items.push(item)
        }
        self.f.tips.retain_mut(|(r, _)| {
            let bottom = (r.y + r.h - offset).min(limit);
            r.y = (r.y - offset).max(top);
            r.h = bottom - r.y;
            r.h > 0.
        });
        self.end(offset);
    }
}

use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Accounts,
    Terminal,
    Integrations,
}
impl Tab {
    pub const ALL: [Self; 4] = [
        Self::General,
        Self::Accounts,
        Self::Terminal,
        Self::Integrations,
    ];
    pub fn title(self, d: &Desktop) -> &'static str {
        match self {
            Self::General => d.l("General", "通用"),
            Self::Accounts => d.l("Accounts", "账户"),
            Self::Terminal => d.l("Switching", "账户切换"),
            Self::Integrations => d.l("Integrations", "工具集成"),
        }
    }
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    #[default]
    Quotas,
    Usage,
    Settings(Tab),
}
#[derive(Default, Clone)]
pub struct View {
    pub page: Page,
    pub expanded: BTreeSet<Provider>,
    pub day: Option<usize>,
    pub offset: f64,
    pub focus: Option<Action>,
    pub hover: Option<Action>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn inset(self, x: f64, y: f64) -> Self {
        rect(self.x + x, self.y + y, self.w - 2. * x, self.h - 2. * y)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Primary,
    Secondary,
    Detail,
    Separator,
    Track,
    Background,
    Accent,
    Blue,
    Orange,
    Purple,
    Red,
    Green,
    Gray,
    White,
    Disabled,
    Black,
}
use Color::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
}
#[derive(Debug)]
pub enum Draw {
    Fill(Rect, f64, Color, f64),
    Gradient(Rect, Color, f64),
    Text(Rect, String, f64, Weight, Color, bool),
    Image(Rect, Option<Provider>),
    Symbol(Rect, &'static str, f64, Color),
    Clip(Rect),
    EndClip,
}
#[derive(Clone, Debug)]
pub struct Hit {
    pub area: Rect,
    pub label: String,
    pub action: Action,
}
pub type Measure<'a> = dyn Fn(&str, f64, Weight) -> f64 + 'a;

#[derive(Default)]
pub struct Frame {
    pub width: f64,
    pub height: f64,
    pub top: f64,
    pub total: f64,
    pub items: Vec<Draw>,
    pub hits: Vec<Hit>,
    pub tips: Vec<(Rect, String)>,
}
impl Frame {
    pub fn hit(&self, x: f64, y: f64) -> Option<&Hit> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.area.contains(x, y) && self.visible(h, y))
    }
    pub fn visible(&self, h: &Hit, y: f64) -> bool {
        self.top == 0.
            || y >= self.top
            || matches!(
                h.action,
                Action::Close
                    | Action::Tab(_)
                    | Action::Menu
                    | Action::Refresh
                    | Action::Usage
                    | Action::Back
            )
    }
    pub fn limit(&self) -> f64 {
        (self.total - self.height).max(0.)
    }
    pub fn tooltip(&self, x: f64, y: f64) -> Option<&str> {
        self.tips
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, s)| s.as_str())
    }
}
pub(crate) struct Painter<'a> {
    pub d: &'a Desktop,
    pub v: &'a View,
    pub now: Time,
    pub f: Frame,
    pub measure: &'a Measure<'a>,
    pub win: bool,
    pub right: f64,
}
impl Desktop {
    pub fn frame(&self, v: &View, now: Time, max_height: f64, measure: &Measure<'_>) -> Frame {
        let width = if self.win() { 372. } else { 360. };
        let mut b = Painter {
            d: self,
            v,
            now,
            f: Frame {
                width,
                ..Default::default()
            },
            measure,
            win: self.win(),
            right: width - 16.,
        };
        match v.page {
            Page::Quotas => b.quota(max_height),
            Page::Usage => {
                b.usage();
                if b.f.height > max_height {
                    b.scroll_usage(max_height);
                }
            }
            Page::Settings(tab) => b.preferences(tab, max_height),
        }
        if b.f.total == 0. {
            b.f.total = b.f.height
        }
        if let Some(action) = &v.focus
            && let Some(h) = b.f.hits.iter().find(|h| &h.action == action)
            && !matches!(action, Action::Tab(_))
            && h.area.y >= b.f.top
        {
            b.f.items
                .push(Draw::Fill(h.area.inset(1., 1.), 6., Accent, 0.12));
        }
        b.f
    }
    pub fn exports(&self) -> Vec<(String, View)> {
        let mut views = vec![
            ("panel".into(), View::default()),
            (
                "panel-expanded".into(),
                View {
                    expanded: Provider::ALL.iter().copied().collect(),
                    ..View::default()
                },
            ),
            (
                "tokens".into(),
                View {
                    page: Page::Usage,
                    ..View::default()
                },
            ),
            (
                "tokens-hover".into(),
                View {
                    page: Page::Usage,
                    day: Some(12),
                    ..View::default()
                },
            ),
        ];
        for tab in Tab::ALL {
            views.push((
                format!("settings-{tab:?}").to_lowercase(),
                View {
                    page: Page::Settings(tab),
                    ..View::default()
                },
            ))
        }
        views
    }
    pub fn status(&self, now: Time, update: bool, measure: &Measure<'_>) -> (Frame, String) {
        let rows = self.rows(now);
        let s = Status::new(&rows, now);
        let slots = s.visible.len() as f64;
        let mut f = Frame {
            height: 18.,
            width: 18.,
            ..Default::default()
        };
        if slots == 0. {
            f.items.push(Draw::Image(rect(0., 0., 18., 18.), None))
        } else {
            for (i, &(p, n)) in s.visible.iter().enumerate() {
                let c = if s.top == Some((p, n)) && n >= 80 {
                    tint(n as f64)
                } else {
                    Primary
                };
                let x = i as f64 * 5.;
                f.items.push(Draw::Fill(rect(x, 2., 3., 14.), 1.5, c, 0.25));
                if n > 0 {
                    let h = (n.min(100) as f64 * 0.14).max(3.);
                    f.items
                        .push(Draw::Fill(rect(x, 16. - h, 3., h), 1.5, c, 1.));
                }
            }
            let t = s.top.map_or("—".into(), |(_, n)| format!("{n}%"));
            let x = slots * 5. + 3.;
            let w = measure(&t, 12., Weight::Medium).ceil();
            f.width = x + w;
            f.items.push(Draw::Text(
                rect(x, 1., w, 16.),
                t,
                12.,
                Weight::Medium,
                Primary,
                false,
            ));
        }
        if update {
            f.width += 7.;
            f.items
                .push(Draw::Fill(rect(f.width - 5., 2., 5., 5.), 2.5, Blue, 1.));
        }
        let mut lines = vec![];
        if let Some((p, n)) = s.top {
            lines.push(format!(
                "{}{} {n}%",
                self.l("Closest to its limit: ", "最紧张："),
                p.name()
            ))
        }
        let parts: Vec<_> = Provider::ALL
            .iter()
            .filter_map(|&p| {
                let u = rows
                    .iter()
                    .filter(|r| r.included && r.account.provider == p)
                    .flat_map(Row::windows)
                    .filter_map(|w| w.current(now))
                    .reduce(f64::max)?;
                Some(format!("{} {}%", p.name(), u.round() as i32))
            })
            .collect();
        lines.push(if parts.is_empty() {
            self.l("QuotaKite: no data yet", "QuotaKite：暂无数据")
                .into()
        } else {
            format!(
                "{}{}",
                self.l("Used: ", "已用额度："),
                parts.join(self.l(", ", "，"))
            )
        });
        if update && let Some(r) = &self.settings.latest_release {
            lines.push(format!(
                "QuotaKite {} {}",
                r.tag.trim_start_matches('v'),
                self.l("is available", "可以更新")
            ));
        }
        (f, lines.join("\n"))
    }
}
pub(crate) fn tint(n: f64) -> Color {
    if n >= 95. {
        Red
    } else if n >= 80. {
        Orange
    } else {
        Accent
    }
}
impl Painter<'_> {
    pub fn scalar(&self, mac: f64, win: f64) -> f64 {
        if self.win { win } else { mac }
    }
    pub fn fill(&mut self, area: Rect, radius: f64, color: Color, alpha: f64) {
        self.f.items.push(Draw::Fill(area, radius, color, alpha))
    }
    pub fn icon(&mut self, area: Rect, p: Option<Provider>) {
        self.f.items.push(Draw::Image(area, p))
    }
    pub fn symbol(&mut self, name: &'static str, area: Rect, size: f64, color: Color) {
        self.f.items.push(Draw::Symbol(area, name, size, color))
    }
    pub fn button(&mut self, area: Rect, label: impl Into<String>, action: Action) {
        self.f.hits.push(Hit {
            area,
            label: label.into(),
            action,
        });
    }
    pub fn menu(&mut self) -> Rect {
        let r = rect(
            self.right - self.scalar(22., 24.),
            11.,
            self.scalar(26., 28.),
            self.scalar(24., 26.),
        );
        if self.win {
            for i in 0..3 {
                self.fill(
                    rect(r.x + 7. + i as f64 * 5.5, 22.5, 3., 3.),
                    1.5,
                    Secondary,
                    1.,
                )
            }
        } else {
            self.text("•••", r.x + 22., 15., 11., Weight::Bold, Secondary, -30.);
        }
        self.button(r, self.d.l("Menu", "菜单"), Action::Menu);
        r
    }
    pub fn width(&self, t: &str, size: f64, weight: Weight) -> f64 {
        let w = (self.measure)(t, size, weight);
        if self.win { w } else { w.ceil() }
    }
    /// A negative limit anchors the text to its right edge.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        t: impl Into<String>,
        x: f64,
        y: f64,
        size: f64,
        weight: Weight,
        color: Color,
        limit: f64,
    ) -> f64 {
        let t = t.into();
        let width = self.width(&t, size, weight).min(limit.abs());
        if width > 0. {
            let area = rect(
                if limit < 0. { x - width } else { x },
                y,
                width,
                (size * 1.5).ceil(),
            );
            self.f
                .items
                .push(Draw::Text(area, t, size, weight, color, false))
        }
        width
    }
    pub fn readable(&mut self) {
        if let Some(Draw::Text(_, _, _, _, _, readable)) = self.f.items.last_mut() {
            *readable = true
        }
    }
    pub fn center(&mut self, t: &str, r: Rect, y: f64, size: f64, weight: Weight, c: Color) {
        let w = (self.measure)(t, size, weight);
        let x = r.x + (r.w - w) / 2.;
        self.text(t, self.scalar(x.round(), x), y, size, weight, c, r.w);
    }
    pub fn viewport(&mut self, top: f64, total: f64, height: f64) -> f64 {
        self.f.top = top;
        self.f.total = total;
        self.f.height = height.min(total);
        let offset = self.v.offset.clamp(0., self.f.limit());
        self.f
            .items
            .push(Draw::Clip(rect(0., top, self.f.width, self.f.height - top)));
        offset
    }
    pub fn end(&mut self, offset: f64) {
        self.f.items.push(Draw::EndClip);
        let limit = self.f.limit();
        if limit > 0. {
            let track = self.f.height - self.f.top - 12.;
            let h = (track * track / (track + limit)).max(24.);
            self.fill(
                rect(
                    self.f.width - 6.,
                    self.f.top + 4. + offset / limit * (track - h),
                    3.,
                    h,
                ),
                1.5,
                Primary,
                0.25,
            )
        }
    }
}
impl View {
    pub fn scroll(&mut self, f: &Frame, delta: f64) -> bool {
        let offset = (self.offset.min(f.limit()) + delta).clamp(0., f.limit());
        let changed = offset != self.offset;
        self.offset = offset;
        self.hover = None;
        changed
    }
    pub fn point(&mut self, f: &Frame, x: f64, y: f64) -> bool {
        let chart_y = y + self.offset;
        let day = if y >= f.top
            && self.page == Page::Usage
            && f.total > 100.
            && rect(16., 104., f.width - 32., 64.).contains(x, chart_y)
        {
            Some(((x - 16. + 2.5) * 14. / (f.width - 27.)) as usize)
        } else {
            None
        };
        let hover = if matches!(self.page, Page::Settings(_)) {
            f.hit(x, y).map(|h| h.action.clone())
        } else {
            None
        };
        let changed = day != self.day || hover != self.hover;
        self.day = day;
        self.hover = hover;
        changed
    }
    pub fn navigate(&mut self, f: &Frame, delta: isize) {
        let list: Vec<_> = f
            .hits
            .iter()
            .filter(|h| match self.page {
                Page::Quotas => matches!(h.action, Action::Expand(_) | Action::Add),
                Page::Settings(_) => {
                    !matches!(h.action, Action::Close | Action::Tab(_) | Action::Move(..))
                }
                Page::Usage => true,
            })
            .collect();
        if list.is_empty() {
            return;
        }
        let old = list
            .iter()
            .position(|h| self.focus.as_ref() == Some(&h.action));
        let index = (old.map_or(if delta > 0 { -1 } else { 0 }, |i| i as isize) + delta)
            .rem_euclid(list.len() as isize) as usize;
        let hit = &list[index];
        self.focus = Some(hit.action.clone());
        let r = hit.area;
        if !matches!(
            hit.action,
            Action::Tab(_) | Action::Close | Action::Menu | Action::Refresh | Action::Usage
        ) {
            self.scroll(f, (r.y - f.top).min(0.) + (r.y + r.h - f.height).max(0.));
        }
    }
}
impl Frame {
    pub fn visible_area(&self, h: &Hit) -> Option<Rect> {
        let r = h.area;
        let top = if self.visible(h, 0.) { 0. } else { self.top };
        let y = r.y.max(top);
        let bottom = (r.y + r.h).min(self.height);
        (bottom > y).then(|| rect(r.x, y, r.w, bottom - y))
    }
}

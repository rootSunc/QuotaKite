use super::*;
pub fn short(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["", "K", "M", "B"] {
        if v < 999.5 || unit == "B" {
            return if unit.is_empty() || v >= 9.95 {
                format!("{v:.0}{unit}")
            } else {
                format!("{v:.1}{unit}")
            };
        }
        v /= 1000.;
    }
    unreachable!()
}
pub fn countdown(end: Time, now: Time, zh: bool, full: bool) -> String {
    let dt = end - now;
    if dt <= TimeDelta::zero() {
        return if zh { "已重置" } else { "Reset" }.into();
    }
    if dt < TimeDelta::minutes(1) {
        return if zh { "<1 分" } else { "<1m" }.into();
    }
    let minutes = (dt.as_seconds_f64() / 60.).ceil() as i64;
    let (d, h, m) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let mut t = String::new();
    if d > 0 {
        t += &if zh {
            format!("{d} 天 ")
        } else {
            format!("{d}d ")
        };
    }
    if minutes >= 60 {
        t += &if zh {
            format!("{h} 时")
        } else {
            format!("{h}h")
        };
    }
    if d == 0 || full {
        if !t.is_empty() {
            t.push(' ')
        }
        t += &if zh {
            format!("{m} 分")
        } else {
            format!("{m}m")
        };
    }
    t
}
impl Desktop {
    pub fn label(&self, w: &Window, compact: bool) -> String {
        let abbr = compact && w.group.is_some();
        let name = match w.kind {
            Kind::FiveHour if abbr => self.l("5h", "5时"),
            Kind::Weekly if abbr => self.l("7d", "每周"),
            Kind::FiveHour => self.l("5-hour", "5 小时"),
            Kind::Weekly => self.l("Weekly", "每周"),
            Kind::Daily => self.l("Daily", "每天"),
            Kind::Monthly => self.l("Monthly", "每月"),
            Kind::Other => self.l("Quota", "额度"),
        };
        w.group
            .as_ref()
            .map_or_else(|| name.into(), |g| format!("{g} {name}"))
    }
    pub fn reset(&self, w: &Window, now: Time) -> String {
        if w.expired(now) {
            self.l("Refresh due", "待刷新").into()
        } else if w.not_started(now) {
            self.l("Not started", "未开始").into()
        } else {
            w.resets_at
                .map_or_else(|| "—".into(), |end| countdown(end, now, self.zh(), false))
        }
    }
    pub fn clock(&self, w: &Window, now: Time, detail: bool) -> Option<String> {
        w.used?;
        let end = w.resets_at.filter(|&e| e > now && !w.not_started(now))?;
        let local = end.with_timezone(&Local);
        if !detail {
            return Some(local.format("%-m/%-d %H:%M").to_string());
        }
        let label = self.label(w, false);
        let date = local.format("%Y-%m-%d %H:%M:%S");
        let time = countdown(end, now, self.zh(), true);
        Some(if self.zh() {
            format!("{label} · {date} 重置（剩余 {time}）")
        } else {
            format!("{label} · Resets at {date} ({time} left)")
        })
    }
    pub fn ago(&self, at: Time, now: Time) -> String {
        let n = (now - at).num_minutes();
        let zh = self.zh();
        if n < 1 {
            self.l("just now", "刚刚").into()
        } else if n < 60 {
            if zh {
                format!("{n} 分钟前")
            } else {
                format!("{n}m ago")
            }
        } else if n < 1440 {
            if zh {
                format!("{} 小时前", n / 60)
            } else {
                format!("{}h ago", n / 60)
            }
        } else if zh {
            format!("{} 天前", n / 1440)
        } else {
            format!("{}d ago", n / 1440)
        }
    }
    pub fn failure(&self, f: Option<Failure>) -> String {
        use Failure::*;
        match f {
            None => self.l("Loading…", "正在读取…"),
            Some(MissingTool(n)) => {
                return if self.zh() {
                    format!("未找到 {n} 命令")
                } else {
                    format!("{n} command not found")
                };
            }
            Some(SignedOut) => self.l("Signed out, please sign in again", "登录已失效，请重新登录"),
            Some(QueryFailed) => self.l(
                "Check failed, you may need to sign in again",
                "查询失败，可能需要重新登录",
            ),
            Some(Timeout) => self.l("Check timed out", "查询超时"),
            Some(BadFormat) => self.l("Unexpected response format", "返回格式有变化"),
            Some(Offline) => self.l("offline", "网络不可用"),
            Some(Limited) => self.l("Usage endpoint is rate limited", "额度接口限流中"),
            Some(TooFrequent) => self.l("Too many checks", "查询过于频繁"),
            Some(NoCopilot) => self.l("No Copilot on this account", "该账户没有 Copilot"),
            Some(NoPlan) => self.l("No quota plan on this account", "该账户没有额度套餐"),
            Some(TokensOnly) => self.l(
                "Quota not available yet, token usage only",
                "暂不支持额度，只有 Token 用量",
            ),
            Some(Renew(n)) => {
                return if self.zh() {
                    format!("打开 {n} 后更新")
                } else {
                    format!("Open {n} to update")
                };
            }
            Some(Status(n)) => {
                return if self.zh() {
                    format!("服务返回 {n}")
                } else {
                    format!("Server returned {n}")
                };
            }
            Some(Failed) => self.l("Check failed", "查询失败"),
        }
        .into()
    }
}

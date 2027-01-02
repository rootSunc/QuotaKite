//! Responses are untrusted. Keep unknown fields out of both the model and the cache.
use Kind::*;
use qk_core::model::{Kind, Platform, Provider, Reading, Time, Window};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub struct Parser(pub Platform);

pub(crate) fn json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).unwrap_or_default()
}

fn label(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn window(kind: Kind, used: f64, reset: Option<Time>) -> Window {
    Window::new(kind, Some(used), reset)
}
fn named(mut w: Window, name: &str) -> Window {
    w.group = Some(name.into());
    w
}

fn reading(windows: Vec<Window>, at: Time, plan: Option<String>) -> Option<Reading> {
    if windows.is_empty()
        || windows
            .iter()
            .any(|w| w.used.is_some_and(|v| !v.is_finite()))
    {
        return None;
    }
    let mut r = Reading::new(windows, at);
    r.plan = plan;
    Some(r)
}

impl Parser {
    // Foundation can bridge a JSON number equal to 1 to Bool.
    pub(crate) fn is_true(self, v: &Value) -> bool {
        v == true || self.0 == Platform::Mac && v.as_f64() == Some(1.)
    }

    pub(crate) fn num(self, v: &Value) -> Option<f64> {
        v.as_f64()
            .or_else(|| {
                if self.0 == Platform::Mac {
                    if let Some(b) = v.as_bool() {
                        return Some(u8::from(b) as f64);
                    }
                    v.as_str()?.parse().ok()
                } else {
                    v.as_str()?.trim().parse().ok()
                }
            })
            .filter(|n| n.is_finite())
    }
    fn items(self, v: &Value) -> impl Iterator<Item = &Value> {
        let list = v.as_array().map(Vec::as_slice).unwrap_or_default();
        let list = if self.0 == Platform::Mac && !list.iter().all(Value::is_object) {
            &[][..]
        } else {
            list
        };
        list.iter().filter(|v| v.is_object())
    }
    pub(crate) fn iso(self, v: &Value) -> Option<Time> {
        let s = v.as_str()?;
        // Both applications discard fractions, including nanosecond timestamps.
        let mut stamp = s.to_owned();
        if let Some(dot) = s.find('.')
            && let Some(n) = s[dot..].find(['Z', '+', '-'])
        {
            stamp.replace_range(dot..dot + n, "");
        }
        if self.0 == Platform::Windows && stamp.len() == 19 {
            stamp.push('Z')
        }
        stamp.parse().ok()
    }
    pub(crate) fn epoch(self, v: &Value, divisor: f64) -> Option<Time> {
        let seconds = self.num(v)? / divisor;
        if !(-62135596800.0..253402300800.0).contains(&seconds) {
            return None;
        }
        let whole = seconds.floor();
        let nanos = if self.0 == Platform::Mac {
            ((seconds - whole) * 1e9).round() as u32
        } else {
            ((seconds - whole) * 1e7) as u32 * 100
        };
        Time::from_timestamp(whole as i64, nanos)
    }
    fn title(self, text: &str) -> String {
        let mut start = true;
        text.chars()
            .map(|ch| {
                let upper = start;
                start = !ch.is_alphabetic() && (self.0 == Platform::Mac || !ch.is_numeric());
                if upper {
                    ch.to_ascii_uppercase()
                } else {
                    ch.to_ascii_lowercase()
                }
            })
            .collect()
    }
    pub(crate) fn claude_plan(self, config: &Value) -> Option<String> {
        Some(
            self.title(
                &config["oauthAccount"]["organizationType"]
                    .as_str()?
                    .replace("claude_", ""),
            ),
        )
    }
    pub fn claude_cache(self, v: &Value, id: &str) -> Option<Reading> {
        let c = &v["cachedUsageUtilization"];
        if !id.starts_with(c["accountUuid"].as_str()?) {
            return None;
        }
        let at = self.epoch(&c["fetchedAtMs"], 1000.)?;
        let windows = [("five_hour", FiveHour), ("seven_day", Weekly)]
            .into_iter()
            .filter_map(|(name, kind)| {
                let w = &c["utilization"][name];
                Some(window(
                    kind,
                    self.num(&w["utilization"])?,
                    self.iso(&w["resets_at"]),
                ))
            })
            .collect();
        reading(windows, at, self.claude_plan(v))
    }
    pub fn codex_tail(self, bytes: &[u8]) -> Option<Reading> {
        for line in bytes.rsplit(|c| *c == b'\n') {
            if memchr::memmem::find(line, br#""rate_limits":{"#).is_none() {
                continue;
            }
            let row = json(line);
            let section = &row["payload"]["rate_limits"];
            if matches!(section["limit_id"].as_str(), None | Some("codex"))
                && let Some(at) = self.iso(&row["timestamp"])
                && let Some(r) = self.parse(Provider::Codex, section, at)
            {
                return Some(r);
            }
        }
        None
    }
    pub fn cursor(self, p: &Value, summary: &Value, at: Time) -> Option<Reading> {
        let plan = summary["membershipType"].as_str();
        let monthly = self.num(&summary["individualUsage"]["plan"]["totalPercentUsed"]);
        let w = if let (Some(start), Some(end)) = (
            self.num(&p["billingCycleStart"]),
            self.num(&p["billingCycleEnd"]),
        ) && end > start
        {
            let kind = Kind::from_seconds((end - start) / 1000.);
            let used = self
                .num(&p["planUsage"]["totalPercentUsed"])
                .or_else(|| if kind == Monthly { monthly } else { None })?;
            window(kind, used, self.epoch(&p["billingCycleEnd"], 1000.))
        } else {
            if !matches!(
                plan?.to_ascii_lowercase().as_str(),
                "hobby" | "start" | "pro" | "pro+" | "pro_plus"
            ) {
                return None;
            }
            window(Monthly, monthly?, self.iso(&summary["billingCycleEnd"]))
        };
        reading(vec![w], at, plan.map(|s| self.title(s)))
    }
    pub fn grok_command(self, v: &Value, at: Time) -> Option<Reading> {
        if v["status"] != "ok" || !v["partialFailure"].is_null() {
            return None;
        }
        let kind = match v["period"].as_str() {
            Some("weekly") => Weekly,
            Some("monthly") => Monthly,
            _ => Other,
        };
        reading(
            vec![window(
                kind,
                self.num(&v["usedPercent"])?,
                self.iso(&v["resetsAt"]),
            )],
            at,
            label(&v["plan"]),
        )
    }

    /// The main response for each source. Cursor needs both period and summary.
    pub fn parse(self, provider: Provider, v: &Value, at: Time) -> Option<Reading> {
        let n = |v: &Value| self.num(v);
        let mut plan = None;
        let mut windows = vec![];
        match provider {
            Provider::Claude => {
                if n(&v["version"])? != 2. {
                    return None;
                }
                for item in self.items(&v["windows"]) {
                    let kind = match item["kind"].as_str() {
                        Some("five_hour") => FiveHour,
                        Some("seven_day") => Weekly,
                        _ => continue,
                    };
                    if let Some(used) = n(&item["percentUsed"]) {
                        windows.push(window(kind, used, self.iso(&item["resetsAt"])))
                    }
                }
            }
            Provider::Codex => {
                let field = |item: &Value, a: &str, b: &str| {
                    item.get(a)
                        .filter(|v| self.0 == Platform::Mac || !v.is_null())
                        .unwrap_or(&item[b])
                        .clone()
                };
                for name in ["primary", "secondary"] {
                    let item = &v[name];
                    let Some(used) = n(&field(item, "used_percent", "usedPercent")) else {
                        continue;
                    };
                    let seconds = n(&field(item, "window_minutes", "windowDurationMins"))
                        .unwrap_or_default()
                        * 60.;
                    windows.push(window(
                        Kind::from_seconds(seconds),
                        used,
                        self.epoch(&field(item, "resets_at", "resetsAt"), 1.),
                    ))
                }
                plan = field(v, "plan_type", "planType")
                    .as_str()
                    .map(|s| self.title(s))
            }
            Provider::Cursor => return self.cursor(&v["period"], &v["summary"], at),
            Provider::Antigravity => {
                for g in self.items(&v["command"]["data"]["groups"]) {
                    let name = if g["name"].as_str().is_some_and(|s| s.starts_with("Gemini")) {
                        "Gemini"
                    } else {
                        "Claude/GPT"
                    };
                    for item in self.items(&g["buckets"]) {
                        let Some(left) = n(&item["remaining_fraction"]) else {
                            continue;
                        };
                        let kind = if item["window"] == "5h" {
                            FiveHour
                        } else {
                            Weekly
                        };
                        windows.push(named(
                            window(kind, (1. - left) * 100., self.iso(&item["reset_time"])),
                            name,
                        ))
                    }
                }
            }
            Provider::Copilot => {
                let premium = &v["quota_snapshots"]["premium_interactions"];
                let mut w = Window::new(Monthly, None, self.iso(&v["quota_reset_date_utc"]));
                if self.is_true(&premium["unlimited"]) {
                    w.credits = n(&premium["credits_used"])
                } else {
                    w.used = Some(100. - n(&premium["percent_remaining"])?)
                }
                windows.push(w);
                plan = v["copilot_plan"].as_str().map(|s| self.title(s));
            }
            Provider::Windsurf => {
                let quota = &v["quotaUsage"];
                for (prefix, kind) in [("daily", Daily), ("weekly", Weekly)] {
                    if let Some(left) = n(&quota[format!("{prefix}RemainingPercent")]) {
                        windows.push(window(
                            kind,
                            100. - left,
                            self.epoch(&quota[format!("{prefix}ResetAtUnix")], 1.),
                        ))
                    }
                }
                if windows.is_empty() {
                    let u = &v["usage"];
                    for (name, suffix, group) in [
                        ("messages", "Messages", "Chat"),
                        ("flowActions", "FlowActions", "Flow"),
                    ] {
                        let Some(total) = n(&u[name]).filter(|t| *t > 0.) else {
                            continue;
                        };
                        if let Some(used) = n(&u[format!("used{suffix}")])
                            .or_else(|| Some(total - n(&u[format!("remaining{suffix}")])?))
                        {
                            windows.push(named(
                                window(
                                    Monthly,
                                    (used / total * 100.).clamp(0., 100.),
                                    self.epoch(&v["endTimestamp"], 1000.),
                                ),
                                group,
                            ))
                        }
                    }
                }
                plan = label(&v["planName"]);
            }
            Provider::Kiro => {
                let value = |item: &Value, name: &str| {
                    n(&item[format!("{name}WithPrecision")]).or_else(|| n(&item[name]))
                };
                let credit = self
                    .items(&v["usageBreakdownList"])
                    .find(|item| item["resourceType"] == "CREDIT")?;
                let used = value(credit, "currentUsage")?
                    - value(credit, "currentOverages").unwrap_or_default();
                let cap = value(credit, "usageLimit")?
                    + self
                        .items(&credit["bonuses"])
                        .filter_map(|b| value(b, "usageLimit"))
                        .sum::<f64>();
                if cap <= 0. {
                    return None;
                }
                let reset = credit
                    .get("nextDateReset")
                    .filter(|x| self.0 == Platform::Mac || !x.is_null())
                    .unwrap_or(&v["nextDateReset"]);
                windows.push(window(
                    Monthly,
                    (used / cap * 100.).clamp(0., 100.),
                    self.epoch(reset, 1.),
                ));
                plan = v["subscriptionInfo"]["subscriptionTitle"]
                    .as_str()
                    .map(|s| self.title(&s.replace("KIRO ", "")));
            }
            Provider::Amp => return self.amp(v.as_str()?, at),
            Provider::Grok => {
                let c = &v["config"];
                let date = |name: &str, old: &str| {
                    self.iso(&c["currentPeriod"][name])
                        .or_else(|| self.iso(&c[old]))
                };
                let end = date("end", "billingPeriodEnd");
                let seconds = date("start", "billingPeriodStart")
                    .zip(end)
                    .map_or(0., |(a, b)| (b - a).num_seconds() as f64);
                let used = n(&c["creditUsagePercent"]).or_else(|| {
                    let cap = n(&c["onDemandCap"]["val"]).filter(|x| *x > 0.)?;
                    Some(n(&c["onDemandUsed"]["val"])? / cap * 100.)
                })?;
                windows.push(window(Kind::from_seconds(seconds), used, end))
            }
            Provider::Kimi => {
                let five = self.items(&v["limits"]).find(|x| {
                    n(&x["window"]["duration"]) == Some(300.)
                        && x["window"]["timeUnit"]
                            .as_str()
                            .is_some_and(|s| s.ends_with("MINUTE"))
                });
                for (kind, key, old) in [
                    (FiveHour, "limit_5h", five.map(|x| &x["detail"])),
                    (Weekly, "limit_7d", v.get("usage")),
                    (Monthly, "limit_month_total", None),
                ] {
                    let item = &v["usages"][key];
                    if let Some(ratio) = n(&item["used_ratio"]).filter(|x| *x >= 0.) {
                        windows.push(window(kind, ratio * 100., self.iso(&item["reset_time"])))
                    } else if let Some(count) = old
                        && let Some(limit) = n(&count["limit"]).filter(|x| *x > 0.)
                        && let Some(used) =
                            n(&count["used"]).or_else(|| Some(limit - n(&count["remaining"])?))
                    {
                        let reset = ["resetTime", "resetAt", "reset_time", "reset_at"]
                            .iter()
                            .find_map(|k| self.iso(&count[k]));
                        windows.push(window(kind, used / limit * 100., reset))
                    }
                }
            }
            Provider::WorkBuddy => {
                if n(&v["code"])? != 0. {
                    return None;
                }
                let data = &v["data"];
                let (mut total, mut used) = (0., 0.);
                for item in self.items(&data["Packages"]) {
                    let cap = n(&item["CycleTotalCapacity"]);
                    total += cap.unwrap_or_default();
                    used += n(&item["CycleUsedCapacity"])
                        .or_else(|| Some(cap? - n(&item["CycleRemainCapacity"])?))?;
                }
                if total <= 0. {
                    return None;
                }
                windows.push(window(Other, used / total * 100., None));
                plan = label(&data["SubscriptionPackageName"]);
            }
            Provider::GLM => {
                let data = &v["data"];
                for item in self.items(&data["limits"]) {
                    let (Some(percent), Some(unit), Some(count)) =
                        (n(&item["percentage"]), n(&item["unit"]), n(&item["number"]))
                    else {
                        continue;
                    };
                    let used = n(&item["usage"])
                        .filter(|x| *x > 0.)
                        .and_then(|limit| Some(n(&item["currentValue"])? / limit * 100.))
                        .unwrap_or(percent);
                    let reset = self.epoch(&item["nextResetTime"], 1000.);
                    match item["type"].as_str() {
                        Some("TIME_LIMIT") => {
                            windows.push(named(window(Monthly, used, reset), "MCP"))
                        }
                        Some("TOKENS_LIMIT" | "CREDIT_LIMIT") => {
                            let factor = match unit {
                                1. => 86400.,
                                3. => 3600.,
                                5. => 60.,
                                6. => 604800.,
                                _ => 0.,
                            };
                            windows.push(window(Kind::from_seconds(count * factor), used, reset))
                        }
                        _ => {}
                    }
                }
                plan = data["planName"]
                    .as_str()
                    .or_else(|| data["level"].as_str())
                    .map(|s| self.title(s));
            }
            Provider::OpenCodeGo => {
                for (name, kind) in [
                    ("rolling", FiveHour),
                    ("weekly", Weekly),
                    ("monthly", Monthly),
                ] {
                    let w = &v["usage"][name];
                    if let Some(used) = n(&w["percent"]) {
                        windows.push(window(kind, used, self.iso(&w["resetsAt"])))
                    }
                }
            }
        }
        reading(windows, at, plan)
    }

    fn amp(self, text: &str, at: Time) -> Option<Reading> {
        static PATTERNS: LazyLock<[Regex; 6]> = LazyLock::new(|| {
            [
                r"\x1b\[[0-9;]*m",
                r"Amp ([^\n:]+) Tier: agent usage \$([0-9.,]+) of \$([0-9.,]+) remaining",
                r"period [0-9]{4}-[0-9]{2}-[0-9]{2} to ([0-9]{4}-[0-9]{2}-[0-9]{2})",
                r"orb usage ([0-9.,]+)h of ([0-9.,]+)h",
                r"Amp Free: \$([0-9.,]+) ?/ ?\$([0-9.,]+) remaining",
                r"Amp Free: ([0-9.]+)% remaining",
            ]
            .map(|p| Regex::new(p).unwrap())
        });
        let [color, tier, date, orb, free, percent] = &*PATTERNS;
        let text = color.replace_all(text, "").replace("**", "");
        let number = |x: &str| x.replace(',', "").parse::<f64>().ok();
        let used = |a: &str, b: &str| {
            Some(((1. - number(a)? / number(b).filter(|x| *x > 0.)?) * 100.).clamp(0., 100.))
        };
        let mut windows = vec![];
        let mut plan = None;
        if let Some(t) = tier.captures(&text) {
            plan = Some(t[1].to_owned());
            let reset = date
                .captures(&text)
                .and_then(|m| format!("{}T00:00:00Z", &m[1]).parse().ok());
            if let Some(n) = used(&t[2], &t[3]) {
                windows.push(window(Monthly, n, reset))
            }
            if let Some(o) = orb.captures(&text)
                && let Some(n) = used(&o[1], &o[2])
            {
                windows.push(named(window(Monthly, n, reset), "Orb"))
            }
        }
        let share = free
            .captures(&text)
            .and_then(|m| used(&m[1], &m[2]))
            .or_else(|| Some(100. - number(&percent.captures(&text)?[1])?));
        if let Some(n) = share {
            windows.push(named(window(Daily, n, None), "Free"))
        }
        reading(windows, at, plan)
    }
}

//! Decode only the metadata required to account for a request.
use super::{Tokens, epoch, number};
use crate::model::{Platform, Provider, Time};
use chrono::NaiveDate;
use memchr::memmem;
use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Claude,
    Codex,
    Kimi,
    LegacyKimi,
    WorkBuddy,
    Grok,
}

impl Source {
    pub const ALL: [Self; 6] = [
        Self::Claude,
        Self::Codex,
        Self::Kimi,
        Self::LegacyKimi,
        Self::WorkBuddy,
        Self::Grok,
    ];

    pub fn provider(self) -> Provider {
        match self {
            Self::Claude => Provider::Claude,
            Self::Codex => Provider::Codex,
            Self::Kimi | Self::LegacyKimi => Provider::Kimi,
            Self::WorkBuddy => Provider::WorkBuddy,
            Self::Grok => Provider::Cursor,
        }
    }

    pub(super) fn marker(self) -> &'static [u8] {
        match self {
            Self::Claude => br#""usage":{"#,
            Self::Codex => br#""token_count""#,
            Self::Kimi => br#""usage.record""#,
            Self::LegacyKimi => br#""StatusUpdate""#,
            Self::WorkBuddy => br#""rawUsage""#,
            Self::Grok => b"Setting token details",
        }
    }
}

pub struct Sample<'a> {
    pub time: Time,
    pub(super) key: Cow<'a, str>,
    pub tokens: Tokens,
}

#[derive(Deserialize)]
struct ClaudeRecord<'a> {
    timestamp: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(borrow)]
    message: Message<'a>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    usage: ClaudeUsage,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ClaudeUsage {
    input_tokens: Value,
    output_tokens: Value,
    cache_creation_input_tokens: Value,
    cache_read_input_tokens: Value,
}

#[derive(Deserialize)]
struct CodexRecord<'a> {
    timestamp: &'a str,
    #[serde(borrow)]
    payload: Payload<'a>,
}

#[derive(Deserialize)]
struct Payload<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    info: Info,
}

#[derive(Deserialize)]
struct Info {
    last_token_usage: CodexUsage,
    total_token_usage: Total,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CodexUsage {
    input_tokens: Value,
    cached_input_tokens: Value,
    output_tokens: Value,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Total {
    total_tokens: Value,
}

#[derive(Deserialize)]
struct KimiRecord<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    time: Value,
    usage: KimiUsage,
}

#[derive(Deserialize)]
struct LegacyRecord<'a> {
    timestamp: Value,
    #[serde(borrow)]
    message: Status<'a>,
}

#[derive(Deserialize)]
struct Status<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    payload: LegacyUsage,
}

#[derive(Deserialize)]
struct LegacyUsage {
    message_id: Option<String>,
    token_usage: LegacyCounts,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct KimiUsage {
    input_other: Value,
    input_cache_creation: Value,
    input_cache_read: Value,
    output: Value,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LegacyCounts {
    input_other: Value,
    input_cache_creation: Value,
    input_cache_read: Value,
    output: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuddyRecord {
    timestamp: Value,
    id: Option<String>,
    provider_data: BuddyStep,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuddyStep {
    message_id: Option<String>,
    #[serde(default)]
    step_seq: Value,
    raw_usage: BuddyUsage,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BuddyUsage {
    prompt_tokens: Value,
    completion_tokens: Value,
    prompt_cache_hit_tokens: Value,
}

fn prefix_time(text: &str) -> Option<Time> {
    // All local ISO log formats share the same fixed-width UTC prefix.
    let b = text.as_bytes().get(..19)?;
    if [b[4], b[7], b[10], b[13], b[16]] != *b"--T::" {
        return None;
    }
    let pair = |i: usize| {
        let a = b[i].wrapping_sub(b'0');
        let z = b[i + 1].wrapping_sub(b'0');
        (a < 10 && z < 10).then(|| u32::from(a) * 10 + u32::from(z))
    };
    let year = pair(0)? * 100 + pair(2)?;
    let date = NaiveDate::from_ymd_opt(year as i32, pair(5)?, pair(8)?)?;
    Some(date.and_hms_opt(pair(11)?, pair(14)?, pair(17)?)?.and_utc())
}

fn log_time(text: &str, platform: Platform) -> Option<Time> {
    // Swift reads the leading UTC date. Windows also accepts an explicit offset.
    if platform == Platform::Mac || text.ends_with('Z') {
        return prefix_time(text);
    }
    super::iso(text).or_else(|| {
        if text.len() == 19 {
            prefix_time(text)
        } else {
            None
        }
    })
}

fn grok(line: &[u8]) -> Option<Sample<'_>> {
    let time = prefix_time(std::str::from_utf8(line.get(..19)?).ok()?)?;
    let field = |name: &[u8]| {
        let start = memmem::rfind(line, name)? + name.len();
        let digits = &line[start..];
        let end = digits
            .iter()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(digits.len());
        std::str::from_utf8(&digits[..end])
            .ok()?
            .parse::<i64>()
            .ok()
            .map(|n| n as u64)
    };
    let input = field(b" inputTokens: ")?;
    let output = field(b" outputTokens: ")?;
    let cached = field(b" cacheReadTokens: ").unwrap_or(0);
    Some(Sample {
        time,
        key: format!("{input}/{output}/{cached}").into(),
        tokens: Tokens {
            new: input.saturating_sub(cached).checked_add(output)?,
            cached,
        },
    })
}

pub fn parse(source: Source, line: &[u8]) -> Option<Sample<'_>> {
    parse_for(Platform::NATIVE, source, line)
}

pub(super) fn parse_for(platform: Platform, source: Source, line: &[u8]) -> Option<Sample<'_>> {
    let line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
    let count = |v: &Value| {
        if let Some(n) = v.as_u64()
            && n < 1_000_000_000_000_000
        {
            return n;
        }
        match platform {
            Platform::Mac => v
                .as_f64()
                .filter(|n| *n < i64::MAX as f64)
                .map_or_else(|| u64::from(v == true), |n| n as u64),
            Platform::Windows => number(v).filter(|n| *n < 1e15).unwrap_or_default() as u64,
        }
    };
    let kimi = |input: &Value, write: &Value, output: &Value, read: &Value| Tokens {
        new: count(input)
            .saturating_add(count(write))
            .saturating_add(count(output)),
        cached: count(read),
    };
    // These strings are part of the persisted cursor, including Swift's trailing ".0".
    let timestamp_key = |raw: f64, at: Time| match platform {
        Platform::Mac => format!("{raw:?}"),
        Platform::Windows => at.timestamp_millis().to_string(),
    };
    let (time, key, tokens) = match source {
        Source::Claude => {
            let r: ClaudeRecord = serde_json::from_slice(line).ok()?;
            if r.kind != "assistant" {
                return None;
            }
            let u = r.message.usage;
            (
                log_time(r.timestamp, platform)?,
                r.message.id,
                Tokens {
                    new: count(&u.input_tokens)
                        .checked_add(count(&u.cache_creation_input_tokens))?
                        .checked_add(count(&u.output_tokens))?,
                    cached: count(&u.cache_read_input_tokens),
                },
            )
        }
        Source::Codex => {
            let r: CodexRecord = serde_json::from_slice(line).ok()?;
            if r.payload.kind != "token_count" {
                return None;
            }
            let u = r.payload.info.last_token_usage;
            let cached = count(&u.cached_input_tokens);
            let key = count(&r.payload.info.total_token_usage.total_tokens).to_string();
            (
                log_time(r.timestamp, platform)?,
                key.into(),
                Tokens {
                    new: count(&u.input_tokens)
                        .saturating_sub(cached)
                        .checked_add(count(&u.output_tokens))?,
                    cached,
                },
            )
        }
        Source::Kimi => {
            let r: KimiRecord = serde_json::from_slice(line).ok()?;
            if r.kind != "usage.record" {
                return None;
            }
            let raw = number(&r.time)?;
            let at = epoch(raw / 1000., platform)?;
            let u = r.usage;
            let tokens = kimi(
                &u.input_other,
                &u.input_cache_creation,
                &u.output,
                &u.input_cache_read,
            );
            let key = format!(
                "{}/{}/{}",
                timestamp_key(raw, at),
                tokens.new,
                tokens.cached
            );
            (at, key.into(), tokens)
        }
        Source::LegacyKimi => {
            let r: LegacyRecord = serde_json::from_slice(line).ok()?;
            if r.message.kind != "StatusUpdate" {
                return None;
            }
            let raw = number(&r.timestamp)?;
            let at = epoch(raw, platform)?;
            let payload = r.message.payload;
            let key = payload.message_id.unwrap_or_else(|| timestamp_key(raw, at));
            let u = payload.token_usage;
            (
                at,
                key.into(),
                kimi(
                    &u.input_other,
                    &u.input_cache_creation,
                    &u.output,
                    &u.input_cache_read,
                ),
            )
        }
        Source::WorkBuddy => {
            let r: BuddyRecord = serde_json::from_slice(line).ok()?;
            let raw = number(&r.timestamp)?;
            let at = epoch(raw / 1000., platform)?;
            let step = r.provider_data;
            let key = step
                .message_id
                .zip(number(&step.step_seq))
                .map(|(id, n)| format!("{id}/{}", n as i64))
                .or(r.id)
                .unwrap_or_else(|| timestamp_key(raw, at));
            let u = step.raw_usage;
            let cached = count(&u.prompt_cache_hit_tokens);
            (
                at,
                key.into(),
                Tokens {
                    new: count(&u.prompt_tokens)
                        .saturating_sub(cached)
                        .checked_add(count(&u.completion_tokens))?,
                    cached,
                },
            )
        }
        Source::Grok => return grok(line),
    };
    Some(Sample { time, key, tokens })
}

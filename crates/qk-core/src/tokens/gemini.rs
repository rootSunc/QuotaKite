//! Incremental Antigravity generation metadata. Only digests leave this module.
use super::{Stats, Tokens, iso, number, oldest};
use crate::history::{GeminiCheckpoint, invalid};
use crate::model::{Platform, Provider, Time};
use base64::prelude::{BASE64_STANDARD, Engine};
use chrono::{Local, NaiveDate};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io;
use std::time::{Duration, Instant};
use uuid::Uuid;

const LIMIT: usize = 8 << 20;

fn digest(text: &str) -> String {
    BASE64_STANDARD.encode(&Sha256::digest(text.as_bytes())[..12])
}

#[derive(Deserialize)]
struct Index<'a> {
    #[serde(borrow, rename = "trajectorySummaries")]
    summaries: BTreeMap<&'a str, &'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    last_modified_time: String,
    created_time: Option<String>,
    #[serde(default)]
    step_count: Value,
    status: Option<String>,
}

struct Conversation<'a> {
    id: &'a str,
    key: String,
    revision: String,
    modified: Time,
    day: NaiveDate,
    single_day: bool,
}

fn day(at: Time) -> NaiveDate {
    at.with_timezone(&Local).date_naive()
}

impl<'a> Conversation<'a> {
    fn parse(platform: Platform, id: &'a str, raw: &RawValue) -> Option<Self> {
        if id.len() != 36 || Uuid::try_parse(id).is_err() {
            return None;
        }
        let s: Summary = serde_json::from_str(raw.get()).ok()?;
        let modified = iso(&s.last_modified_time)?;
        let steps = number(&s.step_count).unwrap_or_default();
        // Both applications hash this text. A Swift Double includes ".0" for integers.
        let count = match platform {
            Platform::Mac => format!("{steps:?}"),
            Platform::Windows => steps.to_string(),
        };
        let revision = digest(&format!(
            "{}/{count}/{}",
            s.last_modified_time,
            s.status.unwrap_or_default()
        ));
        let date = day(modified);
        Some(Self {
            id,
            key: digest(id),
            revision,
            modified,
            day: date,
            single_day: s.created_time.as_deref().and_then(iso).map(day) == Some(date),
        })
    }
}

#[derive(Deserialize)]
struct Generations<'a> {
    #[serde(borrow, rename = "generatorMetadata")]
    entries: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "chatModel")]
    model: Model,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    model_display_name: Option<String>,
    response_model: Option<String>,
    custom_metadata: Option<Metadata>,
    chat_start_metadata: Option<Start>,
    usage: Usage,
}

#[derive(Deserialize, Default)]
struct Metadata {
    cascade_id: Option<String>,
    request_id: Option<String>,
}

#[derive(Deserialize)]
struct Start {
    #[serde(rename = "createdAt")]
    created_at: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Usage {
    response_id: Option<String>,
    message_id: Option<String>,
    input_tokens: Value,
    output_tokens: Value,
    cache_write_tokens: Value,
    cache_read_tokens: Value,
}

fn reply(entry: &RawValue, owner: &str) -> Option<(String, Option<NaiveDate>, Tokens)> {
    let model = serde_json::from_str::<Entry>(entry.get()).ok()?.model;
    let meta = model.custom_metadata.unwrap_or_default();
    if meta.cascade_id.as_deref().is_some_and(|id| id != owner) {
        return None;
    }
    let name = model.model_display_name.or(model.response_model)?;
    if !name.get(..6)?.eq_ignore_ascii_case("gemini") {
        return None;
    }
    let u = model.usage;
    let id = u.response_id.or(u.message_id).or(meta.request_id)?;
    if id.is_empty() {
        return None;
    }
    let count = |v: &Value| {
        number(v)
            .filter(|n| *n > 0. && *n <= 1e9)
            .unwrap_or_default() as u64
    };
    // Output already includes thinking. Cache reads are separate from input.
    let tokens = Tokens {
        new: count(&u.input_tokens) + count(&u.output_tokens) + count(&u.cache_write_tokens),
        cached: count(&u.cache_read_tokens),
    };
    if tokens.total() == 0 {
        return None;
    }
    let at = model
        .chat_start_metadata
        .and_then(|m| m.created_at)
        .as_deref()
        .and_then(iso)
        .map(day);
    Some((digest(&id), at, tokens))
}

impl Stats {
    /// A fetch supplies a successful hub response. Failed conversations stay
    /// eligible on the next pass. Callers must bound the transport timeout too.
    pub fn update_gemini(
        &mut self,
        platform: Platform,
        now: Time,
        body: &[u8],
        mut fetch: impl FnMut(&str) -> io::Result<Vec<u8>>,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<bool> {
        if body.len() > LIMIT {
            return Err(invalid());
        }
        let index: Index = serde_json::from_slice(body).map_err(|_| invalid())?;
        let start = Instant::now();
        let oldest = oldest(day(now));
        let mut pending: Vec<_> = index
            .summaries
            .into_iter()
            .filter_map(|(id, raw)| Conversation::parse(platform, id, raw))
            .filter(|c| {
                c.modified <= now
                    && c.day >= oldest
                    && self
                        .gemini
                        .get(&c.key)
                        .is_none_or(|old| old.revision != c.revision)
            })
            .collect();
        pending.sort_by_key(|c| std::cmp::Reverse(c.modified));
        let mut changed = false;
        for c in pending.into_iter().take(20) {
            if cancelled() || start.elapsed() >= Duration::from_secs(2) {
                break;
            }
            let Ok(bytes) = fetch(c.id) else { continue };
            if bytes.len() > LIMIT {
                continue;
            }
            let Ok(generations) = serde_json::from_slice::<Generations>(&bytes) else {
                continue;
            };
            let previous = self.gemini.remove(&c.key);
            let fallback = (c.single_day || previous.is_some()).then_some(c.day);
            let mut replies = previous.map(|p| p.replies).unwrap_or_default();
            for entry in generations.entries {
                let Some((id, date, tokens)) = reply(entry, c.id) else {
                    continue;
                };
                // Mark undated replies seen even on the first multi-day snapshot.
                if !replies.insert(id) {
                    continue;
                }
                let Some(date) = date.or(fallback).filter(|d| *d >= oldest && *d <= c.day) else {
                    continue;
                };
                self.days
                    .entry(date)
                    .or_default()
                    .entry(Provider::Antigravity)
                    .or_default()
                    .add(tokens);
            }
            self.gemini.insert(
                c.key,
                GeminiCheckpoint {
                    day: c.day,
                    revision: c.revision,
                    replies,
                },
            );
            changed = true;
        }
        if changed {
            self.gemini.retain(|_, g| g.day >= oldest);
        }
        Ok(changed)
    }
}

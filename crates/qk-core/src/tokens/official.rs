//! Cursor's paginated usage responses. The platform adapter supplies the transport.
use super::{Stats, Tokens, epoch, midnight, number, oldest};
use crate::history::invalid;
use crate::model::{Platform, Time};
use chrono::{Local, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use std::collections::BTreeMap;
use std::io;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRequest {
    team_id: u32,
    pub start_date: String,
    pub end_date: String,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page<'a> {
    #[serde(borrow)]
    usage_events_display: Vec<&'a RawValue>,
    #[serde(default)]
    total_usage_events_count: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    timestamp: Value,
    token_usage: Usage,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Usage {
    input_tokens: Value,
    output_tokens: Value,
    cache_read_tokens: Value,
    cache_write_tokens: Value,
}

fn event(raw: &RawValue, platform: Platform) -> Option<(NaiveDate, Tokens)> {
    let event: Event = serde_json::from_str(raw.get()).ok()?;
    let at = epoch(number(&event.timestamp)? / 1000., platform)?;
    let u = event.token_usage;
    let limit = if platform == Platform::Windows {
        1e15
    } else {
        i64::MAX as f64
    };
    let count = |v: &Value| number(v).unwrap_or_default().clamp(0., limit) as u64;
    let tokens = Tokens {
        new: count(&u.input_tokens)
            .saturating_add(count(&u.cache_write_tokens))
            .saturating_add(count(&u.output_tokens)),
        cached: count(&u.cache_read_tokens),
    };
    Some((at.with_timezone(&Local).date_naive(), tokens))
}

impl Stats {
    /// Re-read the last completed day and today. Publish the entire batch
    /// together so a failed page cannot remove previously recorded usage.
    pub fn update_official(
        &mut self,
        platform: Platform,
        now: Time,
        mut fetch: impl FnMut(&UsageRequest) -> io::Result<Vec<u8>>,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<()> {
        let oldest = oldest(now.with_timezone(&Local).date_naive());
        let since = self
            .official_at
            .and_then(|at| match platform {
                Platform::Mac => at
                    .checked_sub_signed(TimeDelta::days(1))
                    .map(|d| d.with_timezone(&Local).date_naive()),
                Platform::Windows => at.with_timezone(&Local).date_naive().pred_opt(),
            })
            .unwrap_or(oldest)
            .max(oldest);
        let mut request = UsageRequest {
            team_id: 0,
            start_date: midnight(since)
                .ok_or_else(invalid)?
                .timestamp_millis()
                .to_string(),
            end_date: now.timestamp_millis().to_string(),
            page: 1,
            page_size: 1000,
        };
        let mut found = BTreeMap::<NaiveDate, Tokens>::new();
        let mut read = 0;
        for page in 1..=50 {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            request.page = page;
            let data = fetch(&request)?;
            let response: Page = serde_json::from_slice(&data).map_err(|_| invalid())?;
            let count = response.usage_events_display.len();
            for entry in response.usage_events_display {
                if let Some((day, tokens)) = event(entry, platform) {
                    found.entry(day).or_default().add(tokens);
                }
            }
            read += count;
            if count == 0
                || read >= number(&response.total_usage_events_count).unwrap_or_default() as usize
            {
                break;
            }
        }
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        for (&date, &tokens) in self.official.range(oldest..since) {
            found.entry(date).or_insert(tokens);
        }
        self.official = found;
        self.official_at = Some(now);
        Ok(())
    }
}

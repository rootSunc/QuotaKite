//! Native checkpoints. Totals and offsets are always replaced together.
use crate::model::{Platform, Provider, Time};
use crate::tokens::Tokens;
use chrono::{Days, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Write};

const REFERENCE: i64 = 978_307_200;

pub(crate) fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Incomplete or incompatible QuotaKite data",
    )
}

// Subtract whole seconds before converting to double. Adding the Unix epoch
// in floating point would lose a bit of precision in Swift timestamps.
pub(crate) fn swift_time(value: f64) -> io::Result<Time> {
    if !value.is_finite() {
        return Err(invalid());
    }
    let whole = value.floor();
    let nanos = ((value - whole) * 1e9).round() as u32;
    let seconds = (whole as i64)
        .checked_add(REFERENCE + i64::from(nanos / 1_000_000_000))
        .ok_or_else(invalid)?;
    Time::from_timestamp(seconds, nanos % 1_000_000_000).ok_or_else(invalid)
}

pub(crate) fn swift_seconds(time: Time) -> f64 {
    (time.timestamp() - REFERENCE) as f64 + f64::from(time.timestamp_subsec_nanos()) / 1e9
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredTime {
    Swift(f64),
    Offset(Time),
    Unspecified(NaiveDateTime),
}

impl StoredTime {
    fn decode<E: serde::de::Error>(self) -> Result<Time, E> {
        match self {
            Self::Swift(value) => swift_time(value).map_err(E::custom),
            Self::Offset(time) => Ok(time),
            Self::Unspecified(time) => Ok(time.and_utc()),
        }
    }
}

fn time<'de, D: Deserializer<'de>>(d: D) -> Result<Time, D::Error> {
    StoredTime::deserialize(d)?.decode()
}

fn optional_time<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Time>, D::Error> {
    Option::<StoredTime>::deserialize(d)?
        .map(StoredTime::decode)
        .transpose()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct Cursor {
    #[serde(alias = "offset")]
    pub offset: u64,
    #[serde(alias = "modified", deserialize_with = "time")]
    pub modified: Time,
    #[serde(alias = "at", default, deserialize_with = "optional_time")]
    pub at: Option<Time>,
    #[serde(alias = "key")]
    pub key: Option<String>,
    #[serde(alias = "tokens")]
    pub tokens: Tokens,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct GeminiCheckpoint {
    #[serde(alias = "day")]
    pub day: NaiveDate,
    #[serde(alias = "revision")]
    pub revision: String,
    #[serde(alias = "replies")]
    pub replies: BTreeSet<String>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct Stats {
    // System.Text.Json emits this computed getter. .NET derives it from Days on load.
    #[serde(rename = "Providers", default, skip_serializing)]
    _providers: Vec<Provider>,
    #[serde(alias = "days")]
    pub days: BTreeMap<NaiveDate, BTreeMap<Provider, Tokens>>,
    #[serde(alias = "files")]
    pub(crate) files: HashMap<String, Cursor>,
    #[serde(default, alias = "gemini")]
    pub gemini: BTreeMap<String, GeminiCheckpoint>,
    #[serde(default, alias = "official")]
    pub official: BTreeMap<NaiveDate, Tokens>,
    #[serde(
        default,
        alias = "officialAt",
        deserialize_with = "optional_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub official_at: Option<Time>,
}

impl Tokens {
    pub fn total(self) -> u64 {
        self.new.saturating_add(self.cached)
    }
}

impl Stats {
    pub fn file_count(&self) -> usize {
        self.files.len()
    }
    pub fn checkpoint(&self, id: &str) -> Option<&Cursor> {
        self.files.get(id)
    }

    /// The official total replaces local Cursor usage only if it is larger.
    pub fn daily(&self, day: NaiveDate) -> BTreeMap<Provider, Tokens> {
        let mut totals = self.days.get(&day).cloned().unwrap_or_default();
        if let Some(official) = self.official.get(&day)
            && official.total()
                > totals
                    .get(&Provider::Cursor)
                    .copied()
                    .unwrap_or_default()
                    .total()
        {
            totals.insert(Provider::Cursor, *official);
        }
        totals
    }

    pub fn total(&self, today: NaiveDate, days: u32, provider: Option<Provider>) -> Tokens {
        let mut sum = Tokens::default();
        for back in 0..days {
            let Some(day) = today.checked_sub_days(Days::new(back.into())) else {
                break;
            };
            for (p, value) in self.daily(day) {
                if provider.is_none_or(|selected| selected == p) {
                    sum.add(value);
                }
            }
        }
        sum
    }

    pub(crate) fn legacy_json(data: &[u8]) -> io::Result<Self> {
        let mut json: serde_json::Value = serde_json::from_slice(data)?;
        let fields = json.as_object_mut().ok_or_else(invalid)?;
        for name in ["gemini", "official"] {
            if fields.get(name).is_some_and(serde_json::Value::is_null) {
                fields.remove(name);
            }
        }
        let mut stats: Self = serde_json::from_value(json)?;
        // Only the 0.4 trial JSON used "grok" for Grok Bot.
        for day in stats.days.values_mut() {
            if let Some(old) = day.remove(&Provider::Grok) {
                day.entry(Provider::Cursor).or_default().add(old);
            }
        }
        Ok(stats)
    }

    pub fn from_tsv(data: &[u8]) -> io::Result<Self> {
        fn number<T: std::str::FromStr>(s: &str) -> io::Result<T> {
            s.parse().map_err(|_| invalid())
        }
        fn counts(new: &str, cached: &str) -> io::Result<Tokens> {
            Ok(Tokens {
                new: number(new)?,
                cached: number(cached)?,
            })
        }
        let text = std::str::from_utf8(data).map_err(|_| invalid())?;
        let mut lines = text.strip_suffix('\n').ok_or_else(invalid)?.split('\n');
        if !matches!(
            lines.next(),
            Some("quotakite-tokens 1" | "quotabar-tokens 1")
        ) || lines.next_back() != Some("end")
        {
            return Err(invalid());
        }
        let mut stats = Self::default();
        for line in lines {
            let parts: Vec<_> = line.split('\t').collect();
            match parts.as_slice() {
                ["day", day, provider, new, cached] => {
                    let p = Provider::parse(Platform::Mac, provider).ok_or_else(invalid)?;
                    stats
                        .days
                        .entry(number(day)?)
                        .or_default()
                        .insert(p, counts(new, cached)?);
                }
                ["official", day, new, cached] => {
                    stats.official.insert(number(day)?, counts(new, cached)?);
                }
                ["officialAt", at] => stats.official_at = Some(swift_time(number(at)?)?),
                ["gemini", id, day, revision, replies] => {
                    stats.gemini.insert(
                        (*id).into(),
                        GeminiCheckpoint {
                            day: number(day)?,
                            revision: (*revision).into(),
                            replies: replies
                                .split(',')
                                .filter(|v| !v.is_empty())
                                .map(String::from)
                                .collect(),
                        },
                    );
                }
                ["log", id, offset, modified, at, new, cached, key] => {
                    stats.files.insert(
                        (*id).into(),
                        Cursor {
                            offset: number(offset)?,
                            modified: swift_time(number(modified)?)?,
                            at: if at.is_empty() {
                                None
                            } else {
                                Some(swift_time(number(at)?)?)
                            },
                            key: (!key.is_empty()).then(|| (*key).into()),
                            tokens: counts(new, cached)?,
                        },
                    );
                }
                _ => return Err(invalid()),
            }
        }
        Ok(stats)
    }

    pub fn write_tsv(&self, mut out: impl Write) -> io::Result<()> {
        fn safe(s: &str) -> bool {
            !s.contains(['\t', '\n', '\0'])
        }
        writeln!(out, "quotakite-tokens 1")?;
        for (day, values) in &self.days {
            for (p, t) in values {
                writeln!(
                    out,
                    "day\t{day}\t{}\t{}\t{}",
                    p.id(Platform::Mac),
                    t.new,
                    t.cached
                )?;
            }
        }
        for (id, g) in &self.gemini {
            if !safe(id)
                || !safe(&g.revision)
                || g.replies.iter().any(|r| !safe(r) || r.contains(','))
            {
                return Err(invalid());
            }
            let replies = g
                .replies
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(",");
            writeln!(out, "gemini\t{id}\t{}\t{}\t{replies}", g.day, g.revision)?;
        }
        if let Some(at) = self.official_at {
            writeln!(out, "officialAt\t{}", swift_seconds(at))?;
        }
        for (day, t) in &self.official {
            writeln!(out, "official\t{day}\t{}\t{}", t.new, t.cached)?;
        }
        for (id, c) in &self.files {
            if !safe(id) {
                return Err(invalid());
            }
            let key = c.key.as_deref().filter(|k| safe(k)).unwrap_or_default();
            let at =
                c.at.map(|d| swift_seconds(d).to_string())
                    .unwrap_or_default();
            writeln!(
                out,
                "log\t{id}\t{}\t{}\t{at}\t{}\t{}\t{key}",
                c.offset,
                swift_seconds(c.modified),
                c.tokens.new,
                c.tokens.cached
            )?;
        }
        writeln!(out, "end")
    }
}

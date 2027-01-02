//! Translate only schema fields. Account keys, labels, directory names and
//! unrecognized fields must keep their original spelling on both platforms.
use crate::history::{invalid, swift_seconds, swift_time};
use crate::model::{Cache, Kind, Platform, Provider, Time};
use crate::settings::Settings;
use serde_json::{Value, json};
use std::io;

#[derive(Clone, Copy)]
enum Direction {
    Load,
    Save,
}

struct Codec {
    platform: Platform,
    direction: Direction,
}

impl Codec {
    fn fields(&self, value: &mut Value, names: &[&str]) -> io::Result<()> {
        let map = value.as_object_mut().ok_or_else(invalid)?;
        if self.platform == Platform::Mac {
            return Ok(());
        }
        for &lower in names {
            let upper = if lower == "menuBar" {
                "Tray".to_owned()
            } else {
                capitalized(lower)
            };
            let (from, to) = match self.direction {
                Direction::Load => (upper.as_str(), lower),
                Direction::Save => (lower, upper.as_str()),
            };
            if let Some(v) = map.remove(from)
                && map.insert(to.to_owned(), v).is_some()
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    fn date(&self, value: &mut Value, field: &str) -> io::Result<()> {
        if self.platform == Platform::Mac
            && let Some(v) = value.get_mut(field).filter(|v| !v.is_null())
        {
            *v = match self.direction {
                Direction::Load => json!(swift_time(v.as_f64().ok_or_else(invalid)?)?),
                Direction::Save => json!(swift_seconds(serde_json::from_value::<Time>(v.take())?)),
            }
        }
        Ok(())
    }

    fn settings(&self, root: &mut Value) -> io::Result<()> {
        const FIELDS: &[&str] = &[
            "names",
            "hidden",
            "menuBar",
            "cursor",
            "seen",
            "loginItemSet",
            "language",
            "checksForUpdates",
            "lastUpdateCheck",
            "latestRelease",
            "countsTokens",
            "keys",
            "terminalAutoSwitch",
            "terminalRules",
            "terminalAccounts",
            "terminalDefaults",
        ];
        if matches!(self.direction, Direction::Load) {
            self.fields(root, FIELDS)?;
            let map = root.as_object_mut().ok_or_else(invalid)?;
            if self.platform == Platform::Mac {
                if FIELDS[..5].iter().any(|k| !map.contains_key(*k)) {
                    return Err(invalid());
                }
                for &field in &FIELDS[5..] {
                    if map.get(field).is_some_and(Value::is_null) {
                        map.remove(field);
                    }
                }
            }
        }
        if self.platform == Platform::Windows
            && let Some(language) = root.get_mut("language")
        {
            *language = match self.direction {
                Direction::Load => match language.as_u64() {
                    Some(0) => json!("en"),
                    Some(1) => json!("zh"),
                    _ => return Err(invalid()),
                },
                Direction::Save => json!(u8::from(language == "zh")),
            };
        }
        self.date(root, "lastUpdateCheck")?;
        if let Some(release) = root.get_mut("latestRelease").filter(|v| !v.is_null()) {
            self.fields(release, &["tag", "digest"])?;
        }
        for group in ["cursor", "keys"] {
            if let Some(entries) = root.get_mut(group).and_then(Value::as_array_mut) {
                for entry in entries {
                    if group == "keys" {
                        if self.platform == Platform::Mac
                            && matches!(self.direction, Direction::Save)
                        {
                            let p: Provider = serde_json::from_value(entry["provider"].take())?;
                            entry["provider"] = json!(p.id(self.platform));
                        }
                        self.fields(entry, &["id", "label", "provider"])?;
                    } else {
                        self.fields(entry, &["id", "label"])?;
                    }
                }
            }
        }
        if let Some(entries) = root.get_mut("seen").and_then(Value::as_object_mut) {
            for entry in entries.values_mut() {
                self.date(entry, "since")?;
                self.fields(entry, &["id", "since"])?;
            }
        }
        if let Some(rules) = root.get_mut("terminalRules").and_then(Value::as_object_mut) {
            for rule in rules.values_mut() {
                self.fields(rule, &["enabled", "custom", "order"])?;
            }
        }
        if matches!(self.direction, Direction::Save) {
            self.fields(root, FIELDS)?;
        }
        Ok(())
    }

    fn cache(&self, root: &mut Value) -> io::Result<()> {
        let fields = &["windows", "at", "plan"];
        for reading in root.as_object_mut().ok_or_else(invalid)?.values_mut() {
            if matches!(self.direction, Direction::Load) {
                self.fields(reading, fields)?;
            }
            self.date(reading, "at")?;
            for window in reading["windows"].as_array_mut().ok_or_else(invalid)? {
                self.date(window, "resetsAt")?;
                self.fields(window, &["kind", "used", "group", "resetsAt", "credits"])?;
                if self.platform == Platform::Windows {
                    let field = match self.direction {
                        Direction::Load => "kind",
                        Direction::Save => "Kind",
                    };
                    let kind = window[field].as_str().ok_or_else(invalid)?;
                    let mut text = kind.to_owned();
                    let first = text.get_mut(..1).ok_or_else(invalid)?;
                    match self.direction {
                        Direction::Load => first.make_ascii_lowercase(),
                        Direction::Save => first.make_ascii_uppercase(),
                    }
                    window[field] = Value::String(text);
                }
            }
            if matches!(self.direction, Direction::Save) {
                self.fields(reading, fields)?;
            }
        }
        Ok(())
    }
}

fn capitalized(s: &str) -> String {
    let mut name = s.to_owned();
    name[..1].make_ascii_uppercase();
    name
}

pub fn decode_settings(platform: Platform, data: &[u8]) -> io::Result<Settings> {
    let mut root = serde_json::from_slice(data)?;
    Codec {
        platform,
        direction: Direction::Load,
    }
    .settings(&mut root)?;
    let mut settings: Settings = serde_json::from_value(root)?;
    settings.platform = platform;
    Ok(settings)
}

pub fn encode_settings(settings: &Settings) -> io::Result<Vec<u8>> {
    let mut root = serde_json::to_value(settings)?;
    Codec {
        platform: settings.platform(),
        direction: Direction::Save,
    }
    .settings(&mut root)?;
    Ok(serde_json::to_vec(&root)?)
}

pub fn decode_cache(platform: Platform, data: &[u8]) -> io::Result<Cache> {
    let mut root = serde_json::from_slice(data)?;
    Codec {
        platform,
        direction: Direction::Load,
    }
    .cache(&mut root)?;
    let mut cache: Cache = serde_json::from_value(root)?;
    for (key, reading) in &mut cache {
        if key
            .split_once(':')
            .is_some_and(|(p, _)| p == Provider::Cursor.id(platform))
            && matches!(reading.windows.as_slice(),[a,b] if a.kind==Kind::Weekly && b.kind==Kind::Monthly)
        {
            reading.windows.pop();
        }
    }
    Ok(cache)
}

pub fn encode_cache(platform: Platform, cache: &Cache) -> io::Result<Vec<u8>> {
    let mut root = serde_json::to_value(cache)?;
    Codec {
        platform,
        direction: Direction::Save,
    }
    .cache(&mut root)?;
    Ok(serde_json::to_vec(&root)?)
}

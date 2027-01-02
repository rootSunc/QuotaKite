//! Offline replay of Claude and Codex session logs. No account discovery or network I/O.
use crate::model::{Platform, Provider, Time};
use chrono::{DateTime, Days, Local, NaiveDate, Utc};
use memchr::{memchr_iter, memmem};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAX_LINE: usize = 8 << 20;
const BLOCK: usize = 256 << 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Claude,
    Codex,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tokens {
    #[serde(rename = "New", alias = "new")]
    pub new: u64,
    #[serde(rename = "Cached", alias = "cached")]
    pub cached: u64,
}

#[derive(Deserialize)]
struct ClaudeRecord<'a> {
    timestamp: DateTime<Utc>,
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(borrow)]
    message: Message<'a>,
}

#[derive(Deserialize)]
struct CodexRecord<'a> {
    timestamp: DateTime<Utc>,
    #[serde(borrow)]
    payload: Payload<'a>,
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
    input_tokens: u64,
    cache_creation_input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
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
    input_tokens: u64,
    cached_input_tokens: u64,
    output_tokens: u64,
}

#[derive(Deserialize)]
struct Total {
    total_tokens: u64,
}

pub struct Sample<'a> {
    time: DateTime<Utc>,
    key: Cow<'a, str>,
    pub tokens: Tokens,
}

pub fn parse(source: Source, line: &[u8]) -> Option<Sample<'_>> {
    let (time, key, new, cached) = match source {
        Source::Claude => {
            let record: ClaudeRecord = serde_json::from_slice(line).ok()?;
            if record.kind != "assistant" {
                return None;
            }
            let message = record.message;
            let u = message.usage;
            (
                record.timestamp,
                message.id,
                u.input_tokens
                    .checked_add(u.cache_creation_input_tokens)?
                    .checked_add(u.output_tokens)?,
                u.cache_read_input_tokens,
            )
        }
        Source::Codex => {
            let record: CodexRecord = serde_json::from_slice(line).ok()?;
            let p = record.payload;
            if p.kind != "token_count" {
                return None;
            }
            let u = p.info.last_token_usage;
            (
                record.timestamp,
                Cow::Owned(p.info.total_token_usage.total_tokens.to_string()),
                u.input_tokens
                    .saturating_sub(u.cached_input_tokens)
                    .checked_add(u.output_tokens)?,
                u.cached_input_tokens,
            )
        }
    };
    Some(Sample {
        time,
        key,
        tokens: Tokens { new, cached },
    })
}

use crate::history::Cursor;
pub use crate::history::Stats;

pub struct Scanner {
    platform: Platform,
    oldest: NaiveDate,
    buffer: Vec<u8>,
    markers: [memmem::Finder<'static>; 2],
}

impl Scanner {
    pub fn new(today: NaiveDate) -> Self {
        Self::for_platform(today, Platform::NATIVE)
    }

    pub fn for_platform(today: NaiveDate, platform: Platform) -> Self {
        Self {
            platform,
            oldest: today
                .checked_sub_days(Days::new(29))
                .unwrap_or(NaiveDate::MIN),
            buffer: vec![0; BLOCK],
            markers: [
                memmem::Finder::new(b"\"usage\":{"),
                memmem::Finder::new(b"\"token_count\""),
            ],
        }
    }

    /// The replay root contains one subdirectory per source. Only visit regular files.
    pub fn scan(&mut self, root: &Path, stats: &mut Stats) -> io::Result<()> {
        self.scan_until(root, stats, || false)
    }

    /// Cancellation is checked between files and input blocks. Earlier files
    /// stay committed, and the interrupted file retains its previous offset.
    pub fn scan_until(
        &mut self,
        root: &Path,
        stats: &mut Stats,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<()> {
        for (dir, source) in [("claude", Source::Claude), ("codex", Source::Codex)] {
            let folder = root.join(dir);
            if folder.is_dir() && !folder.is_symlink() {
                let mut pending = vec![folder];
                while let Some(dir) = pending.pop() {
                    for entry in fs::read_dir(dir)? {
                        if cancelled() {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        let entry = entry?;
                        let kind = entry.file_type()?;
                        let path = entry.path();
                        if kind.is_dir() {
                            pending.push(path);
                        } else if kind.is_file()
                            && path.extension().is_some_and(|ext| ext == "jsonl")
                        {
                            self.scan_file(path, source, stats, &mut cancelled)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub fn scan_path(
        &mut self,
        path: PathBuf,
        source: Source,
        stats: &mut Stats,
    ) -> io::Result<()> {
        self.scan_file(path, source, stats, &mut || false)
    }

    fn scan_file(
        &mut self,
        path: PathBuf,
        source: Source,
        stats: &mut Stats,
        cancelled: &mut impl FnMut() -> bool,
    ) -> io::Result<()> {
        let metadata = path.symlink_metadata()?;
        if !metadata.is_file()
            || DateTime::<Local>::from(metadata.modified()?).date_naive() < self.oldest
        {
            return Ok(());
        }
        let id = match self.platform {
            #[cfg(unix)]
            Platform::Mac => {
                use std::os::unix::fs::MetadataExt;
                metadata.ino().to_string()
            }
            #[cfg(not(unix))]
            Platform::Mac => {
                return Err(io::Error::other(
                    "Scanning a Mac checkpoint requires inode support",
                ));
            }
            Platform::Windows => {
                use sha2::{Digest, Sha256};
                let full = std::path::absolute(&path)?;
                let text = full
                    .to_str()
                    .ok_or_else(|| io::Error::other("Invalid path"))?;
                format!("{:x}", Sha256::digest(text.as_bytes()))[..16].to_owned()
            }
        };
        if stats
            .files
            .get(&id)
            .is_some_and(|c| c.offset == metadata.len())
        {
            return Ok(());
        }

        let mut file = File::open(path)?;
        let cursor = stats.files.get(&id).cloned().unwrap_or_default();
        let modified = Time::from(metadata.modified()?);
        let (start, counted) = if metadata.len() < cursor.offset {
            (0, cursor.at)
        } else {
            (cursor.offset, None)
        };
        file.seek(SeekFrom::Start(start))?;
        // Bound each pass even when the producer keeps appending.
        let input = file.take(metadata.len() - start);
        let index = source as usize;
        let mut pending = BTreeMap::<NaiveDate, Tokens>::new();
        // Keep the checkpoint unchanged on a failed read.
        let mut last = cursor.at;
        let mut key = cursor.key.unwrap_or_default();
        let mut counts = cursor.tokens;
        let bytes = complete_lines(input, &mut self.buffer, cancelled, |line| {
            if self.markers[index].find(line).is_none() {
                return;
            }
            let Some(sample) = parse(source, line) else {
                return;
            };
            let day = sample.time.with_timezone(&Local).date_naive();
            // Both reference log readers drop fractional seconds.
            let at = Time::from_timestamp(sample.time.timestamp(), 0).unwrap();
            if day < self.oldest || counted.is_some_and(|t| at <= t) {
                return;
            }
            if key != sample.key {
                key.clear();
                key.push_str(&sample.key);
                counts = Tokens::default();
            }
            last = Some(at);
            let added = Tokens {
                new: sample.tokens.new.saturating_sub(counts.new),
                cached: sample.tokens.cached.saturating_sub(counts.cached),
            };
            counts.new += added.new;
            counts.cached += added.cached;
            if added != Tokens::default() {
                pending.entry(day).or_default().add(added);
            }
        })?;
        stats.files.insert(
            id,
            Cursor {
                offset: start + bytes,
                modified,
                at: last,
                key: (!key.is_empty()).then_some(key),
                tokens: counts,
            },
        );
        let provider = [Provider::Claude, Provider::Codex][index];
        for (day, delta) in pending {
            stats
                .days
                .entry(day)
                .or_default()
                .entry(provider)
                .or_default()
                .add(delta);
        }
        Ok(())
    }
}

impl Tokens {
    pub(crate) fn add(&mut self, other: Tokens) {
        self.new = self.new.saturating_add(other.new);
        self.cached = self.cached.saturating_add(other.cached);
    }
}

/// Borrow lines within a block. Only copy records that span blocks.
/// A trailing partial line is replayed from its start on the next pass.
fn complete_lines(
    mut reader: impl Read,
    buffer: &mut [u8],
    cancelled: &mut impl FnMut() -> bool,
    mut visit: impl FnMut(&[u8]),
) -> io::Result<u64> {
    let mut consumed = 0;
    let mut read = 0;
    let mut carry = Vec::new();
    let mut skip = false;
    loop {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = reader.read(buffer)?;
        if n == 0 {
            return Ok(consumed);
        }
        let mut start = 0;
        for end in memchr_iter(b'\n', &buffer[..n]) {
            let tail = &buffer[start..end];
            if !skip && carry.len() + tail.len() <= MAX_LINE {
                if carry.is_empty() {
                    visit(tail);
                } else {
                    carry.extend_from_slice(tail);
                    visit(&carry);
                }
            }
            carry.clear();
            skip = false;
            start = end + 1;
            consumed = read + start as u64;
        }
        let tail = &buffer[start..n];
        skip |= carry.len() + tail.len() > MAX_LINE;
        if !skip {
            carry.extend_from_slice(tail);
        }
        read += n as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::Write;

    fn claude(at: DateTime<Utc>, key: &str, output: u64) -> String {
        serde_json::json!({
            "timestamp": at, "type":"assistant",
            "message":{"id":key,"usage":{"input_tokens":1,"cache_creation_input_tokens":10,
                "cache_read_input_tokens":500,"output_tokens":output}}
        })
        .to_string()
            + "\n"
    }

    fn codex(at: DateTime<Utc>, total: u64) -> String {
        serde_json::json!({
            "timestamp":at,"payload":{"type":"token_count","info":{
                "total_token_usage":{"total_tokens":total},
                "last_token_usage":{"input_tokens":100,"cached_input_tokens":80,
                    "output_tokens":7,"reasoning_output_tokens":3}
            }}
        })
        .to_string()
            + "\n"
    }

    #[test]
    fn adjacent_usage_only_adds_increases() {
        let now = Utc::now();
        let today = now.with_timezone(&Local).date_naive();
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("claude/project");
        fs::create_dir_all(&folder).unwrap();
        let content = claude(now, "m1", 5)
            + "{}\n"
            + &claude(now, "m1", 9)
            + &claude(now, "m1", 3)
            + &claude(now, "m2", 1);
        fs::write(folder.join("a.jsonl"), &content).unwrap();
        fs::write(folder.join("b.jsonl"), &content).unwrap();
        fs::write(folder.join("b.txt"), &content).unwrap();
        let mut stats = Stats::default();
        let mut scanner = Scanner::new(today);
        scanner.scan(root.path(), &mut stats).unwrap();
        scanner.scan(root.path(), &mut stats).unwrap();
        assert_eq!(stats.file_count(), 2);
        assert_eq!(
            stats.days[&today][&Provider::Claude],
            Tokens {
                new: 64,
                cached: 2000
            }
        );
    }

    #[test]
    fn codex_cached_input_is_already_included() {
        let now = Utc::now();
        let day = now.with_timezone(&Local).date_naive();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        fs::write(&path, codex(now, 107) + &codex(now, 107) + &codex(now, 214)).unwrap();
        let mut stats = Stats::default();
        Scanner::new(day)
            .scan_path(path, Source::Codex, &mut stats)
            .unwrap();
        assert_eq!(
            stats.days[&day][&Provider::Codex],
            Tokens {
                new: 54,
                cached: 160
            }
        );
    }

    #[test]
    fn checkpoint_handles_partial_tail_and_duplicate_after_restart() {
        let now = Utc::now();
        let day = now.with_timezone(&Local).date_naive();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let later = claude(now, "m2", 1);
        let (head, tail) = later.split_at(later.len() - 20);
        fs::write(&path, claude(now, "m1", 5) + head).unwrap();
        let mut stats = Stats::default();
        let mut scanner = Scanner::new(day);
        scanner
            .scan_path(path.clone(), Source::Claude, &mut stats)
            .unwrap();
        assert_eq!(stats.days[&day][&Provider::Claude].new, 16);
        let encoded = serde_json::to_vec(&stats).unwrap();
        assert!(serde_json::from_slice::<Stats>(&encoded[..encoded.len() - 1]).is_err());
        let mut resumed = serde_json::from_slice(&encoded).unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        write!(file, "{tail}{later}{}", claude(now, "m2", 4)).unwrap();
        drop(file);
        scanner
            .scan_path(path, Source::Claude, &mut resumed)
            .unwrap();
        assert_eq!(
            resumed.days[&day][&Provider::Claude],
            Tokens {
                new: 31,
                cached: 1000
            }
        );
    }

    #[test]
    fn old_records_and_malformed_lines_are_skipped() {
        let now = Utc::now();
        let day = now.with_timezone(&Local).date_naive();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let old = now - Days::new(32);
        fs::write(
            &path,
            claude(old, "old", 10) + "{\"usage\":{\n" + &claude(now, "ok", 1),
        )
        .unwrap();
        let mut stats = Stats::default();
        Scanner::new(day)
            .scan_path(path, Source::Claude, &mut stats)
            .unwrap();
        assert_eq!(stats.days.len(), 1);
        assert_eq!(stats.days[&day][&Provider::Claude].new, 12);
    }

    #[test]
    fn oversized_and_unfinished_lines_do_not_hide_complete_neighbors() {
        let mut data = b"start\n".to_vec();
        data.resize(MAX_LINE + 2048, b'x');
        data.extend_from_slice(b"\nend\npartial");
        let mut seen = Vec::new();
        let pos = complete_lines(&data[..], &mut [0; 301], &mut || false, |line| {
            seen.push(line.to_vec())
        })
        .unwrap();
        assert_eq!(seen, [b"start".to_vec(), b"end".to_vec()]);
        assert_eq!(pos as usize, data.len() - 7);
    }

    #[test]
    fn cancelled_append_does_not_commit_partial_counts() {
        let now = Utc::now();
        let today = now.with_timezone(&Local).date_naive();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = root.join("claude/test.jsonl");
        fs::create_dir(root.join("claude")).unwrap();
        fs::write(&path, claude(now, "a", 1)).unwrap();
        let mut scanner = Scanner::new(today);
        let mut stats = Stats::default();
        scanner.scan(root, &mut stats).unwrap();
        let before = serde_json::to_vec(&stats).unwrap();
        let mut out = OpenOptions::new().append(true).open(path).unwrap();
        write!(
            out,
            "{}{}\n{}",
            claude(now, "b", 1),
            " ".repeat(BLOCK),
            claude(now, "c", 1)
        )
        .unwrap();
        drop(out);
        let mut checks = 0;
        let err = scanner
            .scan_until(root, &mut stats, || {
                checks += 1;
                checks == 3
            })
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(before, serde_json::to_vec(&stats).unwrap());
        scanner.scan(root, &mut stats).unwrap();
        assert_eq!(stats.total(today, 1, None).new, 36);
    }

    #[test]
    fn truncation_skips_already_counted_time() {
        let now = Utc::now();
        let day = now.with_timezone(&Local).date_naive();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let original = claude(now, "m1", 5);
        fs::write(&path, original.clone() + &original).unwrap();
        let mut scanner = Scanner::new(day);
        let mut stats = Stats::default();
        scanner
            .scan_path(path.clone(), Source::Claude, &mut stats)
            .unwrap();
        fs::write(&path, claude(now, "m2", 9)).unwrap();
        scanner.scan_path(path, Source::Claude, &mut stats).unwrap();
        assert_eq!(stats.days[&day][&Provider::Claude].new, 16);
    }

    #[cfg(unix)]
    #[test]
    fn rename_keeps_the_cursor_and_symlinks_are_ignored() {
        let now = Utc::now();
        let day = now.with_timezone(&Local).date_naive();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("claude");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a.jsonl");
        fs::write(&path, claude(now, "m1", 5)).unwrap();
        fs::write(dir.path().join("outside"), claude(now, "other", 9)).unwrap();
        std::os::unix::fs::symlink(dir.path().join("outside"), folder.join("link.jsonl")).unwrap();
        let mut stats = Stats::default();
        let mut scanner = Scanner::new(day);
        scanner.scan(dir.path(), &mut stats).unwrap();
        fs::rename(path, folder.join("b.jsonl")).unwrap();
        scanner.scan(dir.path(), &mut stats).unwrap();
        assert_eq!(stats.days[&day][&Provider::Claude].new, 16);
        assert_eq!(stats.file_count(), 1);
    }
}

//! Incremental token accounting for local logs and recorded provider responses.
mod batch;
mod engine;
mod gemini;
mod local;
mod official;
mod roots;
use crate::model::{Platform, Time};
use chrono::{DateTime, Days, Local, NaiveDate, TimeDelta, TimeZone};
pub use engine::{Refresh, TokenEngine, TokenFeeds};
pub use local::{Sample, Source, parse};
use memchr::{memchr_iter, memmem};
pub use official::UsageRequest;
pub use roots::LogRoots;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAX_LINE: usize = 8 << 20;
const BLOCK: usize = 256 << 10;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tokens {
    #[serde(rename = "New", alias = "new")]
    pub new: u64,
    #[serde(rename = "Cached", alias = "cached")]
    pub cached: u64,
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}

fn epoch(seconds: f64, platform: Platform) -> Option<Time> {
    if !(-62135596800.0..253402300800.0).contains(&seconds) {
        return None;
    }
    let whole = seconds.floor();
    // DateTimeOffset.AddSeconds truncates the fractional part to 100 ns.
    // This also affects ToUnixTimeMilliseconds in legacy request keys.
    let fraction = seconds - whole;
    let nanos = match platform {
        Platform::Windows => (fraction * 1e7) as u32 * 100,
        Platform::Mac => (fraction * 1e9).round() as u32,
    };
    Time::from_timestamp(whole as i64, nanos)
}

fn iso(text: &str) -> Option<Time> {
    Time::from_timestamp(text.parse::<Time>().ok()?.timestamp(), 0)
}

pub(super) fn oldest(today: NaiveDate) -> NaiveDate {
    today
        .checked_sub_days(Days::new(29))
        .unwrap_or(NaiveDate::MIN)
}

fn midnight(day: NaiveDate) -> Option<Time> {
    // At a daylight saving transition the first local hour can be skipped.
    (0..24).find_map(|h| {
        Local
            .from_local_datetime(&day.and_hms_opt(h, 0, 0)?)
            .earliest()
            .map(Into::into)
    })
}

// FileInfo.FullName expands DOS aliases (including short user names in TEMP).
// Keep the original casing and logical path. Resolving junctions or lowercasing
// here would give files a different checkpoint from the Windows app.
#[cfg(windows)]
fn expand_short_path(path: PathBuf) -> PathBuf {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;

    if !path.as_os_str().as_encoded_bytes().contains(&b'~') {
        return path;
    }
    let input: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut buffer = vec![0u16; input.len().max(260)];
    loop {
        // SAFETY: input is NUL terminated and the output capacity is in UTF-16 units.
        let len =
            unsafe { GetLongPathNameW(input.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) }
                as usize;
        if len == 0 || len > 32768 {
            return path;
        }
        if len < buffer.len() {
            return std::ffi::OsString::from_wide(&buffer[..len]).into();
        }
        buffer.resize(len + 1, 0);
    }
}

#[cfg(windows)]
#[test]
fn short_and_long_windows_names_share_a_checkpoint() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Sample session transcript.jsonl");
    std::fs::write(&file, b"").unwrap();
    let input: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut output = vec![0u16; 32768];
    // SAFETY: input is NUL terminated and output has the specified length.
    let n = unsafe { GetShortPathNameW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32) }
        as usize;
    assert!((1..output.len()).contains(&n));
    let alias = PathBuf::from(std::ffi::OsString::from_wide(&output[..n]));
    assert_eq!(windows_id(&alias).unwrap(), windows_id(&file).unwrap());
}

fn windows_id(path: &Path) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    let full = std::path::absolute(path)?;
    #[cfg(windows)]
    let full = expand_short_path(full);
    let text = full
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid path"))?;
    Ok(format!("{:x}", Sha256::digest(text.as_bytes()))[..16].to_owned())
}

use crate::history::Cursor;
pub use crate::history::Stats;
use batch::{Delta, Job, optional};

pub struct Scanner {
    platform: Platform,
    oldest: NaiveDate,
    buffer: Vec<u8>,
    markers: [memmem::Finder<'static>; Source::ALL.len()],
}

impl Scanner {
    pub fn new(today: NaiveDate) -> Self {
        Self::for_platform(today, Platform::NATIVE)
    }

    pub fn for_platform(today: NaiveDate, platform: Platform) -> Self {
        Self::with_cutoff(oldest(today), platform)
    }

    fn with_cutoff(oldest: NaiveDate, platform: Platform) -> Self {
        Self {
            platform,
            oldest,
            buffer: vec![0; BLOCK],
            markers: Source::ALL.map(|s| memmem::Finder::new(s.marker())),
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
        self.scan_roots(&LogRoots::replay(root), stats, &mut cancelled, |_| Ok(()))
            .map(|_| ())
    }

    pub fn scan_roots(
        &mut self,
        roots: &LogRoots,
        stats: &mut Stats,
        mut cancelled: impl FnMut() -> bool,
        mut progress: impl FnMut(&Stats) -> io::Result<()>,
    ) -> io::Result<bool> {
        let mut changed = false;
        let mut batch = Vec::new();
        let mut commit = |stats: &Stats| {
            changed = true;
            progress(stats)
        };
        roots.visit(|source, path| {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if let Some(job) = optional(self.prepare(path, source, stats))?.flatten() {
                batch.push(job);
                if batch.len() == 512 {
                    self.run_batch(
                        std::mem::take(&mut batch),
                        stats,
                        &mut cancelled,
                        &mut commit,
                    )?;
                }
            }
            Ok(())
        })?;
        self.run_batch(batch, stats, &mut cancelled, &mut commit)?;
        if changed && let Some(start) = midnight(self.oldest) {
            let stale = start - TimeDelta::days(5);
            stats.files.retain(|_, cursor| cursor.modified >= stale);
        }
        Ok(changed)
    }

    pub fn scan_changed(
        &mut self,
        roots: &LogRoots,
        path: &Path,
        stats: &mut Stats,
        cancelled: &mut impl FnMut() -> bool,
    ) -> io::Result<bool> {
        let Some(source) = roots.source(path) else {
            return Ok(false);
        };
        self.scan_file(path.into(), source, stats, cancelled)
    }

    pub fn scan_path(
        &mut self,
        path: PathBuf,
        source: Source,
        stats: &mut Stats,
    ) -> io::Result<()> {
        self.scan_file(path, source, stats, &mut || false)
            .map(|_| ())
    }

    fn scan_file(
        &mut self,
        path: PathBuf,
        source: Source,
        stats: &mut Stats,
        cancelled: &mut impl FnMut() -> bool,
    ) -> io::Result<bool> {
        let Some(job) = self.prepare(path, source, stats)? else {
            return Ok(false);
        };
        Ok(self.read_file(job, cancelled)?.commit(stats))
    }

    fn prepare(&self, path: PathBuf, source: Source, stats: &Stats) -> io::Result<Option<Job>> {
        let metadata = path.symlink_metadata()?;
        if !metadata.is_file()
            || DateTime::<Local>::from(metadata.modified()?).date_naive() < self.oldest
        {
            return Ok(None);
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
                if source == Source::Grok
                    && path.file_name().is_some_and(|name| name == "daemon.log.1")
                    && stats
                        .files
                        .contains_key(&windows_id(&path.with_file_name("daemon.log"))?)
                {
                    return Ok(None);
                }
                windows_id(&path)?
            }
        };
        if stats
            .files
            .get(&id)
            .is_some_and(|c| c.offset == metadata.len())
        {
            return Ok(None);
        }

        Ok(Some(Job {
            path,
            source,
            modified: metadata.modified()?.into(),
            size: metadata.len(),
            previous: stats.files.get(&id).cloned(),
            id,
        }))
    }

    fn read_file(&mut self, job: Job, cancelled: &mut impl FnMut() -> bool) -> io::Result<Delta> {
        let Job {
            path,
            source,
            id,
            modified,
            size,
            previous,
        } = job;
        let mut file = File::open(path)?;
        #[cfg(unix)]
        if self.platform == Platform::Mac {
            use std::os::unix::fs::MetadataExt;
            if file.metadata()?.ino().to_string() != id {
                // A rotated file will be rediscovered on the next pass.
                return Err(io::ErrorKind::NotFound.into());
            }
        }
        let expected = previous.as_ref().map(|c| c.offset);
        let cursor = previous.unwrap_or_default();
        let (start, counted) = if size < cursor.offset {
            (0, cursor.at)
        } else {
            (cursor.offset, None)
        };
        file.seek(SeekFrom::Start(start))?;
        // Bound each pass even when the producer keeps appending.
        let mut input = file.take(size - start);
        let index = source as usize;
        let mut pending = BTreeMap::<NaiveDate, Tokens>::new();
        // Keep the checkpoint unchanged on a failed read.
        let mut last = cursor.at;
        let mut key = cursor.key.unwrap_or_default();
        let mut counts = cursor.tokens;
        let bytes = complete_lines(&mut input, &mut self.buffer, cancelled, |line| {
            if self.markers[index].find(line).is_none() {
                return;
            }
            let Some(sample) = local::parse_for(self.platform, source, line) else {
                return;
            };
            let day = sample.time.with_timezone(&Local).date_naive();
            let at = sample.time;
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
        if input.limit() != 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(Delta {
            id,
            expected,
            provider: source.provider(),
            pending,
            cursor: Cursor {
                offset: start + bytes,
                modified,
                at: last,
                key: (!key.is_empty()).then_some(key),
                tokens: counts,
            },
        })
    }
}

impl Tokens {
    pub(crate) fn add(&mut self, other: Tokens) {
        self.new = self.new.saturating_add(other.new);
        self.cached = self.cached.saturating_add(other.cached);
    }
}

/// Borrow lines within a block. Only copy records that span blocks.
/// Byte-identical adjacent records have the same timestamp, key and counts,
/// so the second cannot increase usage. Skip it before decoding JSON.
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
        let mut previous = None;
        for end in memchr_iter(b'\n', &buffer[..n]) {
            let tail = &buffer[start..end];
            if !skip && carry.len() + tail.len() <= MAX_LINE {
                if carry.is_empty() {
                    if previous != Some(tail) {
                        visit(tail);
                    }
                    previous = Some(tail);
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
    use crate::model::Provider;
    use chrono::Utc;
    use std::fs::{self, OpenOptions};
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

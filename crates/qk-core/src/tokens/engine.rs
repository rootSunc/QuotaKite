//! One counter per profile. Its owner serializes refreshes off the UI thread.
use super::{LogRoots, Scanner, Stats, UsageRequest, oldest};
use crate::model::{Platform, Time};
use crate::store::Writer;
use chrono::{Local, TimeDelta};
use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Supply successful responses from a native adapter or a recording.
/// An unavailable source has no effect on the other sources.
pub trait TokenFeeds {
    fn summaries(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn generations(&mut self, _id: &str) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn usage(&mut self, _request: &UsageRequest) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[derive(Default, Debug)]
pub struct Refresh {
    pub changed_files: usize,
    pub gemini_changed: bool,
    pub official_changed: bool,
    pub gemini_error: Option<io::ErrorKind>,
    pub official_error: Option<io::ErrorKind>,
}

pub struct TokenEngine {
    scanner: Scanner,
    pending: BTreeSet<PathBuf>,
    full_at: Option<Time>,
    save_at: Option<Time>,
    asked_at: Option<Time>,
}

impl TokenEngine {
    pub fn new(platform: Platform, now: Time) -> Self {
        Self {
            scanner: Scanner::for_platform(now.with_timezone(&Local).date_naive(), platform),
            pending: BTreeSet::new(),
            full_at: None,
            save_at: None,
            asked_at: None,
        }
    }

    /// Use a full pass on startup, wake, watcher overflow or directory changes.
    pub fn reconcile(&mut self) {
        self.full_at = None;
        self.pending.clear();
    }

    pub fn changed(&mut self, path: PathBuf) {
        if self.full_at.is_some() {
            self.pending.insert(path);
            if self.pending.len() > 1024 {
                self.reconcile();
            }
        }
    }

    pub fn deadline(&self, now: Time) -> Time {
        if !self.pending.is_empty() {
            return now;
        }
        let full = self.full_at.unwrap_or(now);
        self.save_at.map_or(full, |save| full.min(save))
    }

    /// The caller can supply a no-op checkpoint for an isolated, read-only replay.
    /// On a failed write the next pass retries the same complete in-memory state.
    pub fn refresh(
        &mut self,
        now: Time,
        roots: &LogRoots,
        stats: &mut Stats,
        feeds: &mut impl TokenFeeds,
        mut cancelled: impl FnMut() -> bool,
        mut checkpoint: impl FnMut(&Stats) -> io::Result<()>,
    ) -> io::Result<Refresh> {
        let mut report = Refresh::default();
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let full = self.full_at.is_none_or(|t| t <= now);
        self.scanner.oldest = oldest(now.with_timezone(&Local).date_naive());
        if full {
            self.reconcile();
            let mut last = Instant::now();
            self.scanner
                .scan_roots(roots, stats, &mut cancelled, |stats| {
                    report.changed_files += 1;
                    self.save_at.get_or_insert(now);
                    if last.elapsed() >= Duration::from_secs(15) {
                        checkpoint(stats)?;
                        last = Instant::now();
                    }
                    Ok(())
                })?;
            self.full_at = Some(now + TimeDelta::minutes(5));
            let platform = self.scanner.platform;
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let gemini = feeds.summaries().and_then(|body| match body {
                Some(bytes) => stats.update_gemini(
                    platform,
                    now,
                    &bytes,
                    |id| feeds.generations(id),
                    &mut cancelled,
                ),
                None => Ok(false),
            });
            match gemini {
                Ok(changed) => report.gemini_changed = changed,
                Err(err) => report.gemini_error = Some(err.kind()),
            }
            if report.gemini_changed {
                self.save_at = Some(now);
            }
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let last = self.asked_at.max(stats.official_at);
            if last.is_none_or(|t| now - t >= TimeDelta::hours(1)) {
                self.asked_at = Some(now);
                match stats.update_official(platform, now, |page| feeds.usage(page), &mut cancelled)
                {
                    Ok(()) => {
                        self.save_at = Some(now);
                        report.official_changed = true;
                    }
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => return Err(err),
                    Err(err) if err.kind() == io::ErrorKind::Unsupported => {}
                    Err(err) => report.official_error = Some(err.kind()),
                }
            }
        } else {
            // Coalesce a burst without restarting the checkpoint timer.
            while let Some(path) = self.pending.pop_first() {
                match self
                    .scanner
                    .scan_changed(roots, &path, stats, &mut cancelled)
                {
                    Ok(true) => {
                        report.changed_files += 1;
                        self.save_at.get_or_insert(now + TimeDelta::seconds(15));
                    }
                    Ok(false) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => self.reconcile(),
                    Err(e) => {
                        self.reconcile();
                        return Err(e);
                    }
                }
            }
        }
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.save_at.is_some_and(|t| full || t <= now) {
            checkpoint(stats)?;
            self.save_at = None;
        }
        Ok(report)
    }
}

impl Writer<'_> {
    /// Hold the profile lock across the entire scan, including intermediate saves.
    pub fn refresh_tokens(
        &mut self,
        engine: &mut TokenEngine,
        now: Time,
        roots: &LogRoots,
        feeds: &mut impl TokenFeeds,
        cancelled: impl FnMut() -> bool,
    ) -> io::Result<Refresh> {
        if self.settings.platform() != engine.scanner.platform {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if !self.settings.counts_tokens {
            return Ok(Refresh::default());
        }
        let mut history = std::mem::take(&mut self.history);
        let result = engine.refresh(now, roots, &mut history, feeds, cancelled, |s| {
            self.write_history(s)
        });
        self.history = history;
        result
    }
}

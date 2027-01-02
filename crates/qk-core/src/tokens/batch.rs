//! Bound both queued paths and live read buffers during a large import.
//! Only the owner applies completed files and publishes checkpoints.
use super::{Cursor, Scanner, Source, Stats, Tokens};
use crate::model::{Provider, Time};
use chrono::NaiveDate;
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::Duration;

pub(super) struct Job {
    pub path: PathBuf,
    pub source: Source,
    pub id: String,
    pub modified: Time,
    pub size: u64,
    pub previous: Option<Cursor>,
}

impl Job {
    fn remaining(&self) -> u64 {
        let offset = self.previous.as_ref().map_or(0, |c| c.offset);
        self.size.checked_sub(offset).unwrap_or(self.size)
    }
}

pub(super) struct Delta {
    pub id: String,
    pub expected: Option<u64>,
    pub cursor: Cursor,
    pub provider: Provider,
    pub pending: BTreeMap<NaiveDate, Tokens>,
}

impl Delta {
    pub(super) fn commit(self, stats: &mut Stats) -> bool {
        // A hard link can expose a second path to the same inode in this batch.
        if stats.files.get(&self.id).map(|c| c.offset) != self.expected {
            return false;
        }
        let changed = self.expected != Some(self.cursor.offset);
        stats.files.insert(self.id, self.cursor);
        for (day, delta) in self.pending {
            stats
                .days
                .entry(day)
                .or_default()
                .entry(self.provider)
                .or_default()
                .add(delta);
        }
        changed
    }
}

// A producer may rotate or truncate a file between enumeration and EOF.
// Leave its last checkpoint intact and let the next pass rediscover it.
pub(super) fn optional<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound
                    | io::ErrorKind::PermissionDenied
                    | io::ErrorKind::UnexpectedEof
            ) =>
        {
            Ok(None)
        }
        result => result.map(Some),
    }
}

impl Scanner {
    pub(super) fn run_batch(
        &mut self,
        mut jobs: Vec<Job>,
        stats: &mut Stats,
        cancelled: &mut impl FnMut() -> bool,
        progress: &mut impl FnMut(&Stats) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut apply = |result| {
            if let Some(delta) = optional::<Delta>(result)?
                && delta.commit(stats)
            {
                progress(stats)?;
            }
            Ok::<_, io::Error>(())
        };
        let large = jobs.len() > 1
            && jobs.iter().map(Job::remaining).fold(0, u64::saturating_add) >= 32 << 20;
        let workers = if large {
            thread::available_parallelism()
                .map_or(1, usize::from)
                .min(4)
                .min(jobs.len())
        } else {
            1
        };
        if workers == 1 {
            for job in jobs {
                apply(self.read_file(job, cancelled))?;
            }
            return Ok(());
        }
        // Spread large logs across readers. A slow checkpoint can only hold up
        // one queued result per worker, even with thousands of small files.
        jobs.sort_unstable_by_key(|job| std::cmp::Reverse(job.remaining()));
        let mut lanes: Vec<Vec<_>> = (0..workers).map(|_| vec![]).collect();
        for (i, job) in jobs.into_iter().enumerate() {
            lanes[i % workers].push(job);
        }
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            let (send, recv) = mpsc::sync_channel(workers);
            for jobs in lanes {
                let send = send.clone();
                let stop = &stop;
                let mut reader = Scanner::with_cutoff(self.oldest, self.platform);
                thread::Builder::new().spawn_scoped(scope, move || {
                    for job in jobs {
                        let result = reader.read_file(job, &mut || stop.load(Ordering::Relaxed));
                        if stop.load(Ordering::Relaxed) || send.send(result).is_err() {
                            break;
                        }
                    }
                })?;
            }
            drop(send);
            let result = loop {
                if cancelled() {
                    break Err(io::ErrorKind::Interrupted.into());
                }
                match recv.recv_timeout(Duration::from_millis(10)) {
                    Ok(file) => {
                        if let Err(e) = apply(file) {
                            break Err(e);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            };
            stop.store(true, Ordering::Relaxed);
            result
        })
    }
}

//! Single-owner scheduler. A host runs one local scan and bounded remote queries
//! concurrently, then posts their results back with the original tickets.
use crate::model::{Account, Cache, Failure, Platform, Provider, Reading, Row, Time};
use crate::settings::{Seen, Settings};
use chrono::TimeDelta as Span;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trigger {
    Event,
    Timer,
    Open,
    Manual,
}

impl Provider {
    pub fn max_age(self) -> Span {
        Span::minutes(match self {
            Self::Windsurf => 1440,
            Self::Claude | Self::Antigravity | Self::Copilot | Self::Kiro | Self::Amp => 30,
            _ => 15,
        })
    }

    pub fn event_gap(self) -> Option<Span> {
        match self {
            Self::Cursor => Some(Span::minutes(1)),
            Self::Antigravity => Some(Span::minutes(2)),
            _ => None,
        }
    }

    pub fn delay(
        self,
        age: Span,
        expired: bool,
        monitored: bool,
        trigger: Trigger,
    ) -> Option<Span> {
        let limit = match trigger {
            Trigger::Manual => Span::seconds(10),
            Trigger::Event if monitored => {
                return Some(
                    self.event_gap()?
                        .checked_sub(&age)
                        .unwrap_or(Span::MAX)
                        .max(Span::zero()),
                );
            }
            Trigger::Event => return None,
            _ if !monitored => Span::hours(6),
            Trigger::Open | Trigger::Timer if expired || trigger == Trigger::Open => {
                self.event_gap().unwrap_or(Span::minutes(5))
            }
            _ => self.max_age(),
        };
        (age >= limit).then_some(Span::zero())
    }
}

struct Pending {
    due: Time,
    trigger: Trigger,
    paths: Option<BTreeSet<String>>,
}

pub struct Scan {
    id: u64,
    pub provider: Provider,
    pub trigger: Trigger,
    /// None means full reconciliation, including after a watcher overflow.
    pub paths: Option<BTreeSet<String>>,
}

#[derive(Clone, Debug)]
pub struct Query {
    id: u64,
    pub account: Account,
}

struct Block {
    until: Time,
    server: bool,
    count: u32,
}

pub struct Scheduler {
    pub settings: Settings,
    pub cache: Cache,
    accounts: BTreeMap<Provider, Vec<Account>>,
    errors: BTreeMap<String, Failure>,
    blocked: BTreeMap<String, Block>,
    last_scan: BTreeMap<Provider, Time>,
    pending: BTreeMap<Provider, Pending>,
    local: Option<(Provider, u64)>,
    queue: VecDeque<Account>,
    remote: BTreeMap<u64, Account>,
    quiet_until: Option<Time>,
    serial: u64,
    timer: Option<Time>,
    wake: Option<Time>,
    save_due: Option<Time>,
}

impl Scheduler {
    pub fn new(settings: Settings, cache: Cache) -> Self {
        Self {
            settings,
            cache,
            accounts: BTreeMap::new(),
            errors: BTreeMap::new(),
            blocked: BTreeMap::new(),
            last_scan: BTreeMap::new(),
            pending: BTreeMap::new(),
            local: None,
            queue: VecDeque::new(),
            remote: BTreeMap::new(),
            quiet_until: None,
            serial: 0,
            timer: None,
            wake: None,
            save_due: None,
        }
    }

    /// Use already discovered identities without starting file or network work.
    pub fn with_accounts(mut self, accounts: impl IntoIterator<Item = Account>) -> Self {
        for account in accounts {
            self.accounts
                .entry(account.provider)
                .or_default()
                .push(account);
        }
        self
    }

    pub fn accounts(&self) -> impl Iterator<Item = &Account> {
        self.accounts.values().flatten()
    }

    pub fn refreshing(&self) -> bool {
        self.local.is_some()
            || !self.queue.is_empty()
            || !self.remote.is_empty()
            || !self.pending.is_empty()
    }

    pub fn loaded(&self) -> bool {
        self.last_scan.len() == Provider::ALL.len() && self.local.is_none()
    }

    pub fn rows(&self, now: Time) -> Vec<Row<'_>> {
        self.accounts
            .values()
            .flatten()
            .filter_map(|account| {
                let key = account.key(self.settings.platform());
                if self.settings.hidden.contains(&key) {
                    return None;
                }
                let active = self.settings.active(account);
                let reading = self.cache.get(&key);
                Some(Row {
                    account,
                    active,
                    reading,
                    name: self.settings.names.get(&key).unwrap_or(&account.label),
                    included: self
                        .settings
                        .menu_bar
                        .get(&key)
                        .copied()
                        .unwrap_or_else(|| self.settings.monitors(account)),
                    stale: reading.is_some_and(|r| self.settings.stale(account, r, now)),
                    error: self.errors.get(&key).copied(),
                })
            })
            .collect()
    }

    /// The host arms one timer at the earliest deadline. A missed interval
    /// produces one reconciliation on resume, with no catch-up polling.
    pub fn start(&mut self, now: Time) {
        self.timer = Some(now + Span::minutes(5));
        self.refresh(Trigger::Timer, now);
    }

    pub fn wake(&mut self, now: Time) {
        self.wake = Some(now + Span::seconds(5));
    }

    pub fn tick(&mut self, now: Time) {
        let periodic = self.timer.is_some_and(|t| t <= now);
        let awake = self.wake.is_some_and(|t| t <= now);
        if periodic {
            self.timer = Some(now + Span::minutes(5));
        }
        if awake {
            self.wake = None;
        }
        if periodic || awake {
            self.refresh(Trigger::Timer, now);
        }
    }

    pub fn save_due(&self) -> Option<Time> {
        self.save_due
    }

    /// Keep a failed save dirty. The host can also flush immediately on exit.
    pub fn flush<E>(&mut self, save: impl FnOnce(&Cache) -> Result<(), E>) -> Result<(), E> {
        if self.save_due.is_some() {
            save(&self.cache)?;
            self.save_due = None;
        }
        Ok(())
    }

    pub fn refresh(&mut self, trigger: Trigger, now: Time) {
        for &p in Provider::ALL {
            self.request(p, trigger, now, None);
        }
    }

    pub fn request(&mut self, p: Provider, trigger: Trigger, now: Time, path: Option<String>) {
        let mut due = now;
        if trigger == Trigger::Event {
            if p == Provider::Antigravity
                && (self.quiet_until.is_some_and(|t| t > now)
                    || self.remote.values().any(|a| a.provider == p)
                    || self.queue.iter().any(|a| a.provider == p))
            {
                return;
            }
            if let Some(last) = self.last_scan.get(&p) {
                due = due.max(*last + Span::seconds(2));
            }
        }
        let work = self.pending.entry(p).or_insert_with(|| Pending {
            due,
            trigger,
            paths: Some(BTreeSet::new()),
        });
        work.trigger = work.trigger.max(trigger);
        work.due = work.due.min(due);
        if trigger != Trigger::Event || path.is_none() {
            work.paths = None;
        } else if let (Some(paths), Some(path)) = (&mut work.paths, path) {
            paths.insert(path);
            if paths.len() > 1024 {
                work.paths = None;
            }
        }
    }

    pub fn next_deadline(&self) -> Option<Time> {
        let scan = if self.local.is_some() {
            None
        } else {
            self.pending.values().map(|p| p.due).min()
        };
        [scan, self.timer, self.wake, self.save_due]
            .into_iter()
            .flatten()
            .min()
    }

    pub fn next_scan(&mut self, now: Time) -> Option<Scan> {
        if self.local.is_some() {
            return None;
        }
        let (&provider, _) = self
            .pending
            .iter()
            .filter(|(_, w)| w.due <= now)
            .min_by_key(|(_, w)| w.due)?;
        let work = self.pending.remove(&provider)?;
        self.serial += 1;
        self.local = Some((provider, self.serial));
        self.last_scan.insert(provider, now);
        Some(Scan {
            id: self.serial,
            provider,
            trigger: work.trigger,
            paths: work.paths,
        })
    }

    fn store(&mut self, key: String, reading: Reading, now: Time) {
        self.errors.remove(&key);
        self.cache.insert(key, reading);
        let due = match self.settings.platform() {
            Platform::Mac => now + Span::seconds(30),
            Platform::Windows => self.timer.unwrap_or(now + Span::minutes(5)),
        };
        self.save_due.get_or_insert(due);
    }

    /// The host supplies the exact default account folder, including its native separators.
    pub fn merge(
        &mut self,
        scan: Scan,
        found: Vec<(Account, Option<Reading>)>,
        default_codex: &str,
        now: Time,
    ) -> bool {
        let p = scan.provider;
        if self.local != Some((p, scan.id)) {
            return false;
        }
        self.local = None;
        let platform = self.settings.platform();
        let mut accounts = vec![];
        let mut seen = BTreeSet::new();
        for (a, local) in found {
            let key = a.key(platform);
            if a.provider != p || !seen.insert(key.clone()) {
                continue;
            }
            let mut cutoff = None;
            if p == Provider::Codex {
                let folder = a.home.as_deref().unwrap_or(default_codex);
                let old = self.settings.seen.get(folder);
                if old.is_none_or(|s| s.id != a.id) {
                    let since = if old.is_some() {
                        now
                    } else {
                        // Foundation's distantPast and DateTimeOffset.MinValue.
                        Time::from_timestamp(
                            if platform == Platform::Mac {
                                -62135769600
                            } else {
                                -62135596800
                            },
                            0,
                        )
                        .unwrap()
                    };
                    self.settings.seen.insert(
                        folder.into(),
                        Seen {
                            id: a.id.clone(),
                            since,
                            extra: Default::default(),
                        },
                    );
                }
                cutoff = self.settings.seen.get(folder).map(|seen| seen.since);
            }
            if let Some(reading) = local
                && cutoff.is_none_or(|since| reading.at >= since)
                && self.cache.get(&key).is_none_or(|r| reading.at > r.at)
            {
                self.store(key, reading, now);
            }
            accounts.push(a);
        }
        let valid = |a: &Account| a.provider != p || accounts.contains(a);
        self.queue.retain(&valid);
        self.remote.retain(|_, a| valid(a));
        for a in &accounts {
            let key = a.key(platform);
            if self.settings.hidden.contains(&key)
                || self.queue.contains(a)
                || self.remote.values().any(|account| account == a)
                || self
                    .blocked
                    .get(&key)
                    .is_some_and(|b| b.until > now && (b.server || scan.trigger != Trigger::Manual))
            {
                continue;
            }
            let reading = self.cache.get(&key);
            let expired = reading.is_some_and(|r| r.windows.iter().any(|w| w.expired(now)));
            let age = reading.map_or(Span::MAX, |r| now - r.at);
            if let Some(delay) = p.delay(age, expired, self.settings.monitors(a), scan.trigger) {
                if delay.is_zero() {
                    self.queue.push_back(a.clone());
                } else {
                    let due = now + delay.max(Span::milliseconds(50));
                    let pending = self.pending.entry(p).or_insert_with(|| Pending {
                        due,
                        trigger: Trigger::Event,
                        paths: Some(BTreeSet::new()),
                    });
                    pending.due = pending.due.min(due);
                }
            }
        }
        self.accounts.insert(p, accounts);
        true
    }

    pub fn next_query(&mut self) -> Option<Query> {
        if !self.remote.is_empty() {
            return None;
        }
        self.next_matching(|_| true)
    }

    /// The host reserves independent slots for CLI processes and HTTP.
    /// Skipping a busy transport preserves the order of its pending accounts.
    pub fn next_matching(&mut self, available: impl Fn(Provider) -> bool) -> Option<Query> {
        while let Some(index) = self.queue.iter().position(|a| available(a.provider)) {
            let account = self.queue.remove(index)?;
            if self
                .settings
                .hidden
                .contains(&account.key(self.settings.platform()))
            {
                continue;
            }
            self.serial += 1;
            let q = Query {
                id: self.serial,
                account,
            };
            self.remote.insert(q.id, q.account.clone());
            return Some(q);
        }
        None
    }

    pub fn finish(
        &mut self,
        q: Query,
        result: Result<Reading, (Failure, Option<Span>)>,
        now: Time,
    ) -> bool {
        if self.remote.get(&q.id) != Some(&q.account) {
            return false;
        }
        self.remote.remove(&q.id);
        if q.account.provider == Provider::Antigravity {
            self.quiet_until = Some(now + Span::seconds(3));
        }
        let key = q.account.key(self.settings.platform());
        match result {
            Ok(reading) => {
                self.blocked.remove(&key);
                if self.cache.get(&key).is_none_or(|r| reading.at >= r.at) {
                    self.store(key, reading, now);
                }
            }
            Err((error, retry)) => {
                self.errors.insert(key.clone(), error);
                let count = self.blocked.get(&key).map_or(1, |b| (b.count + 1).min(6));
                let wait = retry.unwrap_or(Span::minutes((1 << count).min(60)));
                self.blocked.insert(
                    key,
                    Block {
                        until: now.checked_add_signed(wait).unwrap_or(Time::MAX_UTC),
                        server: retry.is_some(),
                        count,
                    },
                );
            }
        }
        true
    }

    pub fn cancel(&mut self, provider: Provider) {
        self.pending.remove(&provider);
        self.queue.retain(|a| a.provider != provider);
        if self.local.is_some_and(|(p, _)| p == provider) {
            self.local = None;
        }
        self.remote.retain(|_, a| a.provider != provider);
    }
}

impl Settings {
    pub fn stale(&self, account: &Account, reading: &Reading, now: Time) -> bool {
        let limit = if self.active(account) {
            (account.provider.max_age() + Span::minutes(10)).max(Span::minutes(20))
        } else {
            Span::hours(12)
        };
        now - reading.at > limit
    }
}

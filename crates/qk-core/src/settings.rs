//! Preferences and consent. The saved account descriptors never contain credentials.
use crate::model::{Account, Extra, Platform, Provider, Time};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

impl Saved {
    pub fn new(id: String, label: String) -> Self {
        Self {
            id,
            label,
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedKey {
    pub provider: Provider,
    #[serde(flatten)]
    pub login: Saved,
}

impl SavedKey {
    pub fn id(secret: &[u8], host: Option<&str>) -> String {
        use sha2::{Digest, Sha256};
        let digest = format!("{:x}", Sha256::digest(secret));
        let mut id = format!("key-{}", &digest[..12]);
        if let Some(host) = host {
            id.push('@');
            id.push_str(host);
        }
        id
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Seen {
    pub id: String,
    pub since: Time,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub tag: String,
    pub digest: Option<String>,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

impl Release {
    pub fn new(tag: String, digest: Option<String>) -> Self {
        Self {
            tag,
            digest,
            extra: Extra::new(),
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub enabled: bool,
    pub custom: bool,
    pub order: Vec<String>,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

impl Rule {
    fn append(&mut self, keys: impl IntoIterator<Item = String>) {
        self.order.extend(keys);
        let mut seen = BTreeSet::new();
        self.order.retain(|key| seen.insert(key.clone()));
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Zh,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    #[serde(skip, default = "native")]
    pub(crate) platform: Platform,
    pub names: BTreeMap<String, String>,
    pub hidden: BTreeSet<String>,
    pub menu_bar: BTreeMap<String, bool>,
    pub cursor: Vec<Saved>,
    pub seen: BTreeMap<String, Seen>,
    // Foundation checks for an absent field on first launch from Applications.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_item_set: Option<bool>,
    pub language: Language,
    pub checks_for_updates: bool,
    pub last_update_check: Option<Time>,
    pub latest_release: Option<Release>,
    pub counts_tokens: bool,
    pub keys: Vec<SavedKey>,
    pub terminal_auto_switch: bool,
    pub terminal_rules: BTreeMap<String, Rule>,
    pub terminal_accounts: BTreeSet<String>,
    pub terminal_defaults: BTreeMap<String, String>,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

fn native() -> Platform {
    Platform::NATIVE
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            platform: native(),
            names: BTreeMap::new(),
            hidden: BTreeSet::new(),
            menu_bar: BTreeMap::new(),
            cursor: vec![],
            seen: BTreeMap::new(),
            login_item_set: None,
            language: Language::En,
            checks_for_updates: true,
            last_update_check: None,
            latest_release: None,
            counts_tokens: true,
            keys: vec![],
            terminal_auto_switch: false,
            terminal_rules: BTreeMap::new(),
            terminal_accounts: BTreeSet::new(),
            terminal_defaults: BTreeMap::new(),
            extra: Extra::new(),
        }
    }
}

impl Settings {
    pub fn new(platform: Platform) -> Self {
        Self {
            platform,
            ..Self::default()
        }
    }
    pub fn platform(&self) -> Platform {
        self.platform
    }

    pub fn switching(&self, provider: Provider) -> Rule {
        self.terminal_rules
            .get(provider.id(self.platform))
            .cloned()
            .unwrap_or_else(|| Rule {
                enabled: self.terminal_auto_switch,
                ..Rule::default()
            })
    }

    pub fn update_switching(&mut self, provider: Provider, edit: impl FnOnce(&mut Rule)) {
        if !provider.terminal() {
            return;
        }
        if self.terminal_auto_switch {
            for p in Provider::ALL.iter().filter(|p| p.terminal()) {
                self.terminal_rules
                    .entry(p.id(self.platform).into())
                    .or_insert_with(|| Rule {
                        enabled: true,
                        ..Rule::default()
                    });
            }
            self.terminal_auto_switch = false;
        }
        edit(
            self.terminal_rules
                .entry(provider.id(self.platform).into())
                .or_default(),
        );
    }

    pub fn approved<'a>(&self, provider: Provider, accounts: &'a [Account]) -> Vec<&'a Account> {
        let rule = self.switching(provider);
        let mut seen = BTreeSet::new();
        let mut selected: Vec<_> = accounts
            .iter()
            .filter(|a| {
                a.provider == provider
                    && a.is_terminal()
                    && self.terminal_accounts.contains(&a.key(self.platform))
                    && seen.insert(&a.id)
            })
            .collect();
        if rule.custom {
            selected.sort_by_cached_key(|a| {
                let key = a.key(self.platform);
                rule.order
                    .iter()
                    .position(|k| k == &key)
                    .unwrap_or(rule.order.len())
            });
        }
        selected
    }

    pub fn allow_sharing(&mut self, account: &Account) {
        if !account.is_terminal() {
            return;
        }
        let key = account.key(self.platform);
        self.terminal_accounts.insert(key.clone());
        if let Some(rule) = self
            .terminal_rules
            .get_mut(account.provider.id(self.platform))
            && (rule.custom || !rule.order.is_empty())
        {
            rule.append([key]);
        }
    }

    pub fn set_custom(&mut self, provider: Provider, custom: bool, accounts: &[Account]) {
        let keys = self
            .approved(provider, accounts)
            .into_iter()
            .map(|a| a.key(self.platform))
            .collect::<Vec<_>>();
        self.update_switching(provider, |r| {
            r.custom = custom;
            if custom {
                r.append(keys);
            }
        });
    }

    pub fn move_account(&mut self, account: &Account, offset: isize, accounts: &[Account]) {
        let provider = account.provider;
        if !matches!(offset, -1 | 1) || !self.switching(provider).custom {
            return;
        }
        let keys: Vec<_> = self
            .approved(provider, accounts)
            .into_iter()
            .map(|a| a.key(self.platform))
            .collect();
        let key = account.key(self.platform);
        let Some(i) = keys.iter().position(|k| k == &key) else {
            return;
        };
        let Some(next) = i.checked_add_signed(offset).and_then(|j| keys.get(j)) else {
            return;
        };
        self.update_switching(provider, |r| {
            r.append(keys.iter().cloned());
            let find = |target| r.order.iter().position(|k| k == target).unwrap();
            let pair = (find(&key), find(next));
            r.order.swap(pair.0, pair.1);
        });
    }

    pub fn active(&self, account: &Account) -> bool {
        if !account.is_terminal() {
            return account.current;
        }
        match self
            .terminal_defaults
            .get(account.provider.id(self.platform))
        {
            Some(key) => *key == account.key(self.platform),
            None => !account.provider.uses_open_code() && account.current,
        }
    }
    pub fn monitors(&self, account: &Account) -> bool {
        (account.provider.uses_open_code()
            && account.id.starts_with("key-")
            && !self
                .terminal_defaults
                .contains_key(account.provider.id(self.platform)))
            || self.active(account)
    }
    pub fn select(&mut self, account: &Account) {
        if !account.is_terminal() {
            return;
        }
        let provider = account.provider.id(self.platform);
        if account.provider.uses_home() && account.home.is_none() {
            self.terminal_defaults.remove(provider);
        } else {
            self.terminal_defaults
                .insert(provider.into(), account.key(self.platform));
        }
    }
    pub fn forget(&mut self, account: &Account) {
        let key = account.key(self.platform);
        let provider = account.provider.id(self.platform);
        self.terminal_accounts.remove(&key);
        if let Some(rule) = self.terminal_rules.get_mut(provider) {
            rule.order.retain(|k| k != &key);
        }
        if self.terminal_defaults.get(provider) == Some(&key) {
            self.terminal_defaults.remove(provider);
        }
    }

    /// The caller validates the checkpoint and supplies current quota observations.
    pub fn destination<'a>(
        &self,
        current: &Account,
        accounts: &'a [Account],
        visited: &BTreeSet<String>,
        explicit_limit: bool,
        mut usage: impl FnMut(&Account) -> Option<f64>,
    ) -> Option<&'a Account> {
        let rule = self.switching(current.provider);
        if !rule.enabled || !current.is_terminal() {
            return None;
        }
        let approved = self.approved(current.provider, accounts);
        if !approved.contains(&current) || (!explicit_limit && usage(current) != Some(100.0)) {
            return None;
        }
        let mut best = None;
        let mut lowest = 100.0;
        for a in approved {
            if current.can_continue(a)
                && !visited.contains(&a.key(self.platform))
                && let Some(used) = usage(a)
                && (0.0..lowest).contains(&used)
            {
                if rule.custom {
                    return Some(a);
                }
                best = Some(a);
                lowest = used;
            }
        }
        best
    }
}

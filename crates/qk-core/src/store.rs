//! All paths are explicit. A read-only preview never creates a directory,
//! migrates data, acquires a lock or touches a credential store.
use crate::codec::{decode_cache, decode_settings, encode_cache, encode_settings};
use crate::history::{Stats, invalid};
use crate::model::{Account, Cache, Platform, Provider};
use crate::settings::Settings;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

/// Only the lookup address crosses into the native credential adapter.
#[derive(Debug, PartialEq, Eq)]
pub enum CredentialId {
    Keychain { service: String, account: String },
    Windows(String),
}

pub struct Store {
    name: &'static str,
    pub support: PathBuf,
    pub claude_live: PathBuf,
    platform: Platform,
}

fn legacy_settings(platform: Platform, data: &[u8]) -> bool {
    if platform == Platform::Mac {
        return decode_settings(platform, data).is_ok();
    }
    let Ok(v) = serde_json::from_slice::<Value>(data) else {
        return false;
    };
    ["Names", "Tray", "Seen"].iter().all(|k| v[*k].is_object())
        && ["Hidden", "Cursor"].iter().all(|k| v[*k].is_array())
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Store {
    pub fn platform(&self) -> Platform {
        self.platform
    }

    pub fn resolve(base: &Path, platform: Platform) -> io::Result<Self> {
        let current = base.join("QuotaKite");
        let old = base.join("QuotaBar");
        let legacy = !current.join("settings.json").try_exists()?
            && read(&old.join("settings.json"))?
                .is_some_and(|data| legacy_settings(platform, &data));
        Ok(Self {
            name: if legacy { "QuotaBar" } else { "QuotaKite" },
            claude_live: current.join("claude"),
            support: if legacy { old } else { current },
            platform,
        })
    }

    pub fn credential(&self, account: &Account) -> CredentialId {
        let (kind, id) = if account.provider == Provider::Cursor {
            ("cursor", account.id.clone())
        } else {
            ("key", account.key(self.platform))
        };
        match self.platform {
            Platform::Mac => CredentialId::Keychain {
                service: format!("{}-{kind}", self.name),
                account: id,
            },
            Platform::Windows => CredentialId::Windows(format!("{}/{kind}/{id}", self.name)),
        }
    }

    pub fn accounts(&self, provider: Provider) -> PathBuf {
        let id = provider.id(self.platform);
        let folder = if self.platform == Platform::Windows {
            id.to_ascii_lowercase()
        } else {
            id.into()
        };
        self.support.join("accounts").join(folder)
    }

    pub fn settings(&self) -> io::Result<Settings> {
        match read(&self.support.join("settings.json"))? {
            Some(data) => decode_settings(self.platform, &data),
            None => Ok(Settings::new(self.platform)),
        }
    }

    pub fn cache(&self) -> io::Result<Cache> {
        match read(&self.support.join("cache.json"))? {
            Some(data) => decode_cache(self.platform, &data),
            None => Ok(Cache::new()),
        }
    }

    pub fn history(&self) -> io::Result<Stats> {
        self.read_history(self.settings()?.counts_tokens)
    }

    pub(crate) fn read_history(&self, enabled: bool) -> io::Result<Stats> {
        if !enabled {
            return Ok(Stats::default());
        }
        if self.platform == Platform::Mac
            && let Some(data) = read(&self.support.join("tokens.tsv"))?
        {
            return Stats::from_tsv(&data);
        }
        match read(&self.support.join("tokens.json"))? {
            None => Ok(Stats::default()),
            Some(data) if self.platform == Platform::Mac => Stats::legacy_json(&data),
            Some(data) => Ok(serde_json::from_slice(&data)?),
        }
    }

    /// Keep ownership across the read/modify/write cycle. Only one version
    /// should run against a profile. Older apps do not understand this lock.
    pub fn writer(&self) -> io::Result<Writer<'_>> {
        self.writer_with_lock(|| {})
    }

    /// Notify the desktop as soon as the profile is exclusively owned.
    /// Decoding history can then continue off the event loop.
    pub fn writer_with_lock(&self, ready: impl FnOnce()) -> io::Result<Writer<'_>> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&self.support)?;
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.support.join(".writer.lock"))?;
        lock.try_lock()?;
        ready();
        let settings = self.settings()?;
        let history = self.read_history(settings.counts_tokens)?;
        Ok(Writer {
            store: self,
            _lock: lock,
            settings,
            cache: self.cache()?,
            history,
        })
    }
}

pub struct Writer<'a> {
    store: &'a Store,
    _lock: File,
    pub settings: Settings,
    pub cache: Cache,
    pub history: Stats,
}

impl Writer<'_> {
    fn replace(
        &self,
        name: &str,
        write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(&self.store.support)?;
        {
            let mut out = BufWriter::new(temp.as_file_mut());
            write(&mut out)?;
            out.flush()?;
        }
        temp.as_file().sync_all()?;
        temp.persist(self.store.support.join(name))?;
        Ok(())
    }

    pub fn save_settings(&self) -> io::Result<()> {
        if self.settings.platform() != self.store.platform {
            return Err(invalid());
        }
        let data = encode_settings(&self.settings)?;
        self.replace("settings.json", |out| out.write_all(&data))
    }

    pub fn save_cache(&self) -> io::Result<()> {
        let data = encode_cache(self.store.platform, &self.cache)?;
        self.replace("cache.json", |out| out.write_all(&data))
    }

    pub fn save_history(&self) -> io::Result<()> {
        self.write_history(&self.history)
    }

    pub fn write_history(&self, history: &Stats) -> io::Result<()> {
        if !self.settings.counts_tokens || !self.store.settings()?.counts_tokens {
            return Err(io::Error::other("Token counting disabled"));
        }
        match self.store.platform {
            Platform::Mac => self.replace("tokens.tsv", |out| history.write_tsv(out)),
            Platform::Windows => self.replace("tokens.json", |out| {
                Ok(serde_json::to_writer(out, history)?)
            }),
        }
    }

    /// Called only on an explicit request to disable and erase the counter.
    pub fn disable_and_clear(&mut self) -> io::Result<()> {
        self.settings.counts_tokens = false;
        self.save_settings()?;
        self.history = Stats::default();
        for name in ["tokens.json", "tokens.tsv"] {
            if name == "tokens.tsv" && self.store.platform == Platform::Windows {
                continue;
            }
            match fs::remove_file(self.store.support.join(name)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::Tokens;
    use std::process::{self, Command};

    #[test]
    fn abrupt_exit_on_either_side_of_replace() {
        let day = "2026-12-25".parse().unwrap();
        // Only the child process exits without running destructors.
        if let Some(base) = std::env::var_os("QK_TEST_REPLACE_ROOT") {
            let store = Store::resolve(Path::new(&base), Platform::NATIVE).unwrap();
            let mut writer = store.writer().unwrap();
            if std::env::var_os("QK_TEST_EXIT_BEFORE").is_some() {
                let name = if cfg!(windows) {
                    "tokens.json"
                } else {
                    "tokens.tsv"
                };
                writer
                    .replace(name, |out| {
                        out.write_all(b"partial checkpoint")?;
                        out.flush()?;
                        process::exit(31);
                    })
                    .unwrap();
            }
            writer
                .history
                .official
                .insert(day, Tokens { new: 2, cached: 5 });
            writer.save_history().unwrap();
            process::exit(32);
        }

        let temp = tempfile::tempdir().unwrap();
        let store = Store::resolve(temp.path(), Platform::NATIVE).unwrap();
        {
            let mut writer = store.writer().unwrap();
            writer
                .history
                .official
                .insert(day, Tokens { new: 2, cached: 1 });
            writer.save_history().unwrap();
        }
        for (code, total) in [(31, 3), (32, 7)] {
            let mut child = Command::new(std::env::current_exe().unwrap());
            child
                .args([
                    "--exact",
                    "store::tests::abrupt_exit_on_either_side_of_replace",
                ])
                .env("QK_TEST_REPLACE_ROOT", temp.path());
            if code == 31 {
                child.env("QK_TEST_EXIT_BEFORE", "1");
            }
            assert_eq!(child.output().unwrap().status.code(), Some(code));
            assert_eq!(
                store.writer().unwrap().history.total(day, 1, None).total(),
                total
            );
        }
    }
}

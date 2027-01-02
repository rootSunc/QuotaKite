//! Native sign-in discovery, quota transports and refresh scheduling.
mod local;
pub use local::github_users;
pub mod parse;
mod remote;
pub use remote::http_failure;
pub mod engine;
mod hub;
mod transport;

use chrono::{TimeDelta, Utc};
use qk_core::model::{Account, Failure, Platform, Provider, Reading, Time};
use qk_core::settings::Settings;
use qk_core::store::{CredentialId, Store};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

use parse::Parser;
#[cfg(windows)]
pub use transport::command_job;
pub use transport::{System, find};
pub type Fetch = Result<Reading, (Failure, Option<TimeDelta>)>;
pub type Discovered = Vec<(Account, Option<Reading>)>;

pub struct Paths {
    pub home: PathBuf,
    pub local: PathBuf,
    pub roaming: PathBuf,
    pub store: Store,
}
impl Paths {
    pub fn new(
        home: PathBuf,
        local: PathBuf,
        roaming: PathBuf,
        platform: Platform,
    ) -> io::Result<Self> {
        let store = Store::resolve(&local, platform)?;
        Ok(Self {
            home,
            local,
            roaming,
            store,
        })
    }
    pub fn native() -> io::Result<Self> {
        let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
        #[cfg(windows)]
        let (local, roaming) = (
            std::env::var_os("LOCALAPPDATA")
                .ok_or(io::ErrorKind::NotFound)?
                .into(),
            std::env::var_os("APPDATA")
                .ok_or(io::ErrorKind::NotFound)?
                .into(),
        );
        #[cfg(not(windows))]
        let (local, roaming) = (
            home.join("Library/Application Support"),
            home.join("Library/Application Support"),
        );
        Self::new(home, local, roaming, Platform::NATIVE)
    }
    pub fn platform(&self) -> Platform {
        self.store.platform()
    }
}

// Requests and responses can contain private material. Never derive Debug or
// Serialize on these types or propagate a transport error containing headers.
pub struct Cli {
    pub name: &'static str,
    pub args: Vec<String>,
    pub env: Vec<(&'static str, String)>,
    pub timeout: u64,
    pub input: Option<&'static str>,
}
pub struct Output {
    pub success: bool,
    pub bytes: Vec<u8>,
}
pub struct Request {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
}
pub struct Response {
    pub status: u16,
    pub bytes: Vec<u8>,
    pub retry_after: Option<String>,
}

/// Tests use recordings with an explicit clock. Production implementations
/// should only pass credentials to the named vendor's transport.
pub trait Backend: Send + Sync {
    fn now(&self) -> Time {
        Utc::now()
    }
    fn installed(&self, paths: &Paths, name: &str) -> bool;
    fn run(&self, paths: &Paths, cmd: Cli) -> Option<Output>;
    fn credential(&self, paths: &Paths, id: CredentialId) -> Option<String>;
    fn send(&self, req: Request) -> io::Result<Response>;
}

pub struct Sources<B> {
    pub paths: Paths,
    backend: B,
    parser: Parser,
    cursor: Mutex<BTreeMap<String, String>>,
    keys: Mutex<BTreeMap<String, String>>,
}

impl<B: Backend> Sources<B> {
    pub fn new(paths: Paths, backend: B) -> Self {
        Self {
            parser: Parser(paths.platform()),
            paths,
            backend,
            cursor: Mutex::default(),
            keys: Mutex::default(),
        }
    }
    pub fn scan(
        &self,
        p: Provider,
        settings: &Settings,
        changed: Option<&BTreeSet<String>>,
    ) -> Discovered {
        let mut seen = BTreeSet::new();
        self.discover(p, settings)
            .into_iter()
            .filter(|a| seen.insert(a.id.clone()))
            .map(|a| {
                let local = self.local(&a, settings, changed);
                (a, local)
            })
            .collect()
    }
}

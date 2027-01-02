//! Native terminal handoff. Consent and quota ranking live in qk-core.
mod bridge;
pub mod integration;
mod launch;
pub mod live;
pub mod policy;
mod process;
mod runner;
pub mod turn;
use qk_core::model::{Account, Platform, Provider, Reading};
use qk_core::settings::{Language, Settings};
use qk_providers::{Backend, Sources};
pub use runner::run;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn text<'a>(lang: Language, en: &'a str, zh: &'a str) -> &'a str {
    if lang == Language::Zh { zh } else { en }
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn read(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
}
fn directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)
}
fn write(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    let parent = path.parent().ok_or_else(invalid)?;
    directory(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    if replace {
        file.persist(path)?;
    } else {
        file.persist_noclobber(path)?;
    }
    Ok(())
}
fn token(id: Uuid, p: Platform) -> String {
    if p == Platform::Mac {
        id.to_string().to_uppercase()
    } else {
        id.to_string()
    }
}
fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

#[cfg(test)]
mod tests;

use super::{Source, batch::optional};
use crate::{model::Platform, store::Store};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn json_log(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        if cfg!(windows) {
            ext.eq_ignore_ascii_case("jsonl")
        } else {
            ext == "jsonl"
        }
    })
}

/// Log roots are explicit so offline replay can never pick up personal data.
pub struct LogRoots(Vec<(Source, PathBuf)>);

impl LogRoots {
    pub fn replay(root: &Path) -> Self {
        Self(
            Source::ALL
                .into_iter()
                .zip([
                    "claude",
                    "codex",
                    "kimi",
                    "kimi-legacy",
                    "workbuddy",
                    "grok",
                ])
                .map(|(source, name)| (source, root.join(name)))
                .collect(),
        )
    }

    pub fn profile(home: &Path, store: &Store) -> io::Result<Self> {
        let mut roots = vec![
            (Source::Kimi, home.join(".kimi-code/sessions")),
            (Source::LegacyKimi, home.join(".kimi/sessions")),
            (Source::Grok, home.join(".grok/agent-host-daemon")),
        ];
        for name in [".workbuddy", ".workbuddy-ai", ".codebuddy"] {
            roots.push((Source::WorkBuddy, home.join(name).join("projects")));
        }
        for (source, folder, logs) in [
            (Source::Claude, ".claude", "projects"),
            (Source::Codex, ".codex", "sessions"),
        ] {
            roots.push((source, home.join(folder).join(logs)));
            let path = store.accounts(source.provider());
            let Some(entries) = optional(fs::read_dir(path))? else {
                continue;
            };
            for entry in entries {
                let Some(entry) = optional(entry)? else {
                    continue;
                };
                if !entry.path().is_dir()
                    || (store.platform() == Platform::Mac
                        && entry.file_name().to_string_lossy().starts_with('.'))
                {
                    continue;
                }
                roots.push((source, entry.path().join(logs)));
            }
        }
        // Swift resolves explicitly configured session roots before walking
        // them physically. Nested links remain excluded from both scan paths.
        if store.platform() == Platform::Mac {
            for (_, dir) in &mut roots {
                if dir.is_symlink()
                    && let Ok(target) = dir.canonicalize()
                {
                    *dir = target;
                }
            }
        }
        Ok(Self(roots))
    }

    pub fn directories(&self) -> impl Iterator<Item = &Path> {
        self.0.iter().map(|(_, root)| root.as_path())
    }

    pub(super) fn source(&self, path: &Path) -> Option<Source> {
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return None;
        }
        self.0.iter().find_map(|&(source, ref root)| {
            let relative = path.strip_prefix(root).ok()?;
            // A watcher can report a path below a symlink skipped by visit().
            if relative
                .parent()?
                .ancestors()
                .any(|dir| root.join(dir).is_symlink())
            {
                return None;
            }
            if source == Source::Grok {
                return (relative == Path::new("daemon.log")
                    || relative == Path::new("daemon.log.1"))
                .then_some(source);
            }
            json_log(path).then_some(source)
        })
    }

    pub(super) fn visit(
        &self,
        mut visit: impl FnMut(Source, PathBuf) -> io::Result<()>,
    ) -> io::Result<()> {
        for (source, folder) in &self.0 {
            if !folder.is_dir() || folder.is_symlink() {
                continue;
            }
            if *source == Source::Grok {
                // Inspect the rotated file first. On Windows the live path's
                // pre-scan checkpoint determines if the rotated file is new.
                for name in ["daemon.log.1", "daemon.log"] {
                    let path = folder.join(name);
                    if path.is_file() {
                        visit(*source, path)?;
                    }
                }
                continue;
            }
            let mut pending = vec![folder.clone()];
            while let Some(dir) = pending.pop() {
                let Some(entries) = optional(fs::read_dir(dir))? else {
                    continue;
                };
                for entry in entries {
                    let Some(entry) = optional(entry)? else {
                        continue;
                    };
                    let Some(kind) = optional(entry.file_type())? else {
                        continue;
                    };
                    let path = entry.path();
                    if kind.is_dir() {
                        pending.push(path);
                    } else if kind.is_file() && json_log(&path) {
                        visit(*source, path)?;
                    }
                }
            }
        }
        Ok(())
    }
}

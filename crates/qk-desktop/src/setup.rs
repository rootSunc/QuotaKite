use super::*;
use qk_core::{
    settings::{Saved, SavedKey},
    store::CredentialId,
};
use qk_providers::{Backend, Cli, Paths, Sources, System, find};
use qk_terminal::integration;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}
fn require(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("operation failed"))
    }
}
pub fn valid(value: &str) -> bool {
    (8..=4096).contains(&value.len())
        && value
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'"' | b'\\'))
}
pub fn packaged() -> bool {
    std::env::current_exe().is_ok_and(|p| p.ends_with("Contents/MacOS/QuotaKite"))
}
pub fn installed() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    if cfg!(windows) {
        exe.with_file_name("uninstall.exe").is_file()
    } else {
        exe.starts_with("/Applications") && packaged()
    }
}
fn terminal() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    if cfg!(windows) {
        let terminal = exe.with_file_name("qk-terminal.exe");
        if terminal.is_file() {
            return Ok(terminal);
        }
        return Ok(exe.with_file_name("QuotaKite.Terminal.exe"));
    }
    Ok(exe)
}
#[cfg(windows)]
fn documents() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Shell::{CSIDL_PERSONAL, SHGetFolderPathW};
    let mut path = [0; 260];
    // SAFETY: SHGetFolderPathW requires a MAX_PATH buffer.
    unsafe {
        if SHGetFolderPathW(
            std::ptr::null_mut(),
            CSIDL_PERSONAL as _,
            std::ptr::null_mut(),
            0,
            path.as_mut_ptr(),
        ) != 0
        {
            return None;
        }
    }
    Some(
        String::from_utf16(&path[..path.iter().position(|&x| x == 0)?])
            .ok()?
            .into(),
    )
}
fn profiles(p: &Paths) -> Vec<(&'static str, PathBuf)> {
    #[cfg(windows)]
    {
        let root = documents().unwrap_or_else(|| p.home.join("Documents"));
        vec![
            (
                "PowerShell 7",
                root.join("PowerShell/Microsoft.PowerShell_profile.ps1"),
            ),
            (
                "Windows PowerShell",
                root.join("WindowsPowerShell/Microsoft.PowerShell_profile.ps1"),
            ),
        ]
    }
    #[cfg(not(windows))]
    {
        vec![
            ("Zsh", p.home.join(".zshrc")),
            ("Bash", p.home.join(".bashrc")),
        ]
    }
}
fn profile(raw: &[u8]) -> String {
    match raw {
        [255, 254, ..] | [254, 255, ..] => String::from_utf16_lossy(
            &raw[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&v| {
                    if raw[0] == 255 {
                        u16::from_le_bytes(v)
                    } else {
                        u16::from_be_bytes(v)
                    }
                })
                .collect::<Vec<_>>(),
        ),
        _ => String::from_utf8_lossy(raw).into_owned(),
    }
}
fn plugin_info(p: &Paths) -> Option<Vec<String>> {
    let file = fs::read(p.home.join(".claude/plugins/installed_plugins.json")).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&file).ok()?;
    let installed = json["plugins"]["quotakite@quotakite"].as_array()?;
    Some(
        installed
            .iter()
            .map(|entry| entry["version"].as_str().unwrap_or_default().to_owned())
            .collect(),
    )
}
pub fn inspect(p: &Paths) -> Integration {
    let shells = profiles(p)
        .into_iter()
        .map(|(name, path)| {
            let (enabled, old) =
                integration::installed(p.platform(), &profile(&fs::read(path).unwrap_or_default()));
            (name, enabled, old)
        })
        .collect();
    let cursor = terminal().is_ok_and(|bin| {
        integration::connected(
            p.platform(),
            &p.home.join(".cursor/hooks.json"),
            &bin.to_string_lossy(),
        )
    });
    Integration {
        shells,
        cursor,
        plugin: plugin_info(p).is_some(),
        ..Default::default()
    }
}
fn cli(p: &Paths, args: &[&str], env: Vec<(&'static str, String)>) -> io::Result<()> {
    let command = Cli {
        name: "claude",
        env,
        args: args.iter().map(|s| s.to_string()).collect(),
        timeout: 60,
        input: None,
    };
    require(System::default().run(p, command).is_some_and(|o| o.success))
}
fn plugin_dir() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or_else(invalid)?.join(if cfg!(windows) {
        "claude-plugin"
    } else {
        "../Resources/claude-plugin"
    });
    require(dir.join(".claude-plugin/plugin.json").is_file())?;
    dir.canonicalize()
}
fn plugin(p: &Paths, on: bool) -> io::Result<()> {
    if on {
        cli(
            p,
            &[
                "plugin",
                "install",
                "quotakite",
                "--marketplace",
                plugin_dir()?.to_str().ok_or_else(invalid)?,
                "--scope",
                "user",
            ],
            vec![],
        )
    } else {
        cli(p, &["plugin", "uninstall", "quotakite@quotakite"], vec![])?;
        cli(p, &["plugin", "marketplace", "remove", "quotakite"], vec![])
    }
}
pub fn upgrade_plugin() {
    let Ok(p) = Paths::native() else { return };
    if let Some(old) = plugin_info(&p)
        && let Ok(folder) = plugin_dir()
        && let Ok(data) = fs::read(folder.join(".claude-plugin/plugin.json"))
        && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&data)
        && let Some(v) = json["version"].as_str()
        && old.iter().any(|entry| entry != v)
    {
        let _ = cli(&p, &["plugin", "update", "quotakite@quotakite"], vec![]);
    }
}
#[cfg(target_os = "macos")]
fn credential(id: CredentialId, secret: Option<&str>) -> io::Result<()> {
    use std::{ffi::c_void, ptr::null_mut};
    type Item = *mut c_void;
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecKeychainFindGenericPassword(
            list: Item,
            n: u32,
            s: *const u8,
            m: u32,
            a: *const u8,
            len: *mut u32,
            data: *mut Item,
            item: *mut Item,
        ) -> i32;
        fn SecKeychainAddGenericPassword(
            chain: Item,
            n: u32,
            s: *const u8,
            m: u32,
            a: *const u8,
            l: u32,
            data: *const u8,
            item: *mut Item,
        ) -> i32;
        fn SecKeychainItemModifyAttributesAndData(
            item: Item,
            attrs: Item,
            len: u32,
            data: *const u8,
        ) -> i32;
        fn SecKeychainItemDelete(item: Item) -> i32;
        fn CFRelease(item: Item);
    }
    let CredentialId::Keychain { service, account } = id else {
        return Err(invalid());
    };
    let mut item = null_mut();
    let (n, s, m, a) = (
        service.len() as u32,
        service.as_ptr(),
        account.len() as u32,
        account.as_ptr(),
    );
    // SAFETY: Security copies each length-delimited input synchronously.
    unsafe {
        let status = SecKeychainFindGenericPassword(
            null_mut(),
            n,
            s,
            m,
            a,
            null_mut(),
            null_mut(),
            &mut item,
        );
        if status == -25300 {
            return match secret {
                None => Ok(()),
                Some(v) => require(
                    SecKeychainAddGenericPassword(
                        null_mut(),
                        n,
                        s,
                        m,
                        a,
                        v.len() as _,
                        v.as_ptr(),
                        null_mut(),
                    ) == 0,
                ),
            };
        }
        require(status == 0 && !item.is_null())?;
        let status = match secret {
            None => SecKeychainItemDelete(item),
            Some(v) => {
                SecKeychainItemModifyAttributesAndData(item, null_mut(), v.len() as _, v.as_ptr())
            }
        };
        CFRelease(item);
        require(status == 0)
    }
}
#[cfg(windows)]
fn credential(id: CredentialId, secret: Option<&str>) -> io::Result<()> {
    use windows_sys::Win32::Security::Credentials::*;
    let CredentialId::Windows(target) = id else {
        return Err(invalid());
    };
    let mut name: Vec<_> = target.encode_utf16().chain([0]).collect();
    // SAFETY: the name and the UTF-8 blob are live until the call returns.
    unsafe {
        if let Some(v) = secret {
            let entry = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: name.as_mut_ptr(),
                CredentialBlobSize: v.len() as _,
                CredentialBlob: v.as_ptr().cast_mut(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            require(CredWriteW(&entry, 0) != 0)
        } else {
            require(
                CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                    || io::Error::last_os_error().raw_os_error() == Some(1168),
            )
        }
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
fn credential(_: CredentialId, _: Option<&str>) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn add_key(
    p: Paths,
    provider: Provider,
    host: Option<&str>,
    name: String,
    value: String,
) -> io::Result<Change> {
    require(
        valid(&value)
            && matches!(
                (provider, host),
                (Provider::Kimi | Provider::OpenCodeGo, None)
                    | (Provider::GLM, Some("api.z.ai" | "open.bigmodel.cn"))
            ),
    )?;
    let id = SavedKey::id(value.as_bytes(), host);
    let account = Account {
        provider,
        id: id.clone(),
        label: name.clone(),
        home: None,
        current: true,
        desktop: false,
    };
    let old = System::default().credential(&p, p.store.credential(&account));
    if old.as_deref() != Some(&value) {
        credential(p.store.credential(&account), Some(&value))?;
    }
    let src = Sources::new(p, System::default());
    if src.terminal_token(&account).as_ref() != Some(&value)
        || matches!(
            src.remote(&account),
            Err((Failure::SignedOut | Failure::NoPlan, _))
        )
    {
        if old.as_deref() != Some(&value) {
            credential(src.paths.store.credential(&account), old.as_deref())?
        }
        return Err(invalid());
    }
    Ok(Change::Key(SavedKey {
        provider,
        login: Saved::new(id, name),
    }))
}
#[cfg(windows)]
pub(super) fn open(target: &str) -> io::Result<()> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let wide: Vec<_> = target.encode_utf16().chain([0]).collect();
    // SAFETY: wide is NUL terminated and remains live through ShellExecuteW.
    require(
        unsafe { ShellExecuteW(null_mut(), null(), wide.as_ptr(), null(), null(), 1) } as isize
            > 32,
    )
}
#[cfg(not(windows))]
pub(super) fn open(target: &str) -> io::Result<()> {
    require(
        Command::new("/usr/bin/open")
            .arg(target)
            .status()?
            .success(),
    )
}

fn setup(p: Paths, provider: Provider) -> io::Result<Change> {
    use Provider::*;
    let tool = match provider {
        Claude => "claude",
        Codex => "codex",
        Antigravity => "agy",
        Copilot => "gh",
        Cursor => "cursor-agent",
        _ => {
            open(match provider {
                Windsurf => "https://windsurf.com",
                Kiro => "https://kiro.dev",
                Amp => "https://ampcode.com",
                Grok => "https://grok.com",
                WorkBuddy => "https://www.workbuddy.cn",
                _ => return Err(invalid()),
            })?;
            return Ok(Change::Inspect);
        }
    };
    let exe = find(&p, tool).ok_or(io::ErrorKind::NotFound)?;
    let dir = p
        .store
        .accounts(provider)
        .join(&uuid::Uuid::new_v4().simple().to_string()[..8]);
    let mut vars = vec![];
    if provider.uses_home() {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(dir.parent().unwrap())?;
        builder.recursive(false).create(&dir)?;
        let home = dir.to_str().ok_or_else(invalid)?;
        match provider {
            Claude => vars.push(("CLAUDE_CONFIG_DIR", home)),
            Codex => vars.push(("CODEX_HOME", home)),
            _ => {
                vars.extend([
                    ("HOME", home),
                    ("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "true"),
                    ("AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
                ]);
                if cfg!(windows) {
                    vars.push(("USERPROFILE", home))
                }
            }
        }
    }
    let mut result = Change::Login;
    let src = Sources::new(p, System::default());
    let p = &src.paths;
    if provider == Cursor {
        let current = src
            .discover(Cursor, &p.store.settings()?)
            .into_iter()
            .find(|a| a.current && !a.desktop);
        if let Some(a) = current {
            let token = src.terminal_token(&a).ok_or_else(invalid)?;
            credential(p.store.credential(&a), Some(&token))?;
            require(System::default().credential(p, p.store.credential(&a)) == Some(token))?;
            result = Change::Cursor(Saved::new(a.id, a.label));
        } else {
            require(!src.has_cursor_sign_in())?;
        }
    }
    let args: &[&str] = if provider == Claude {
        &["auth", "login"]
    } else {
        &["login"]
    };
    #[cfg(not(windows))]
    {
        use std::{io::Write, os::unix::fs::PermissionsExt};
        let quote = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
        let tool = quote(exe.to_str().ok_or_else(invalid)?);
        let mut script = String::from("#!/bin/zsh\n/bin/rm -f -- \"$0\"\n");
        if provider == Copilot {
            script += &format!(
                r#"old=$({tool} api user --jq .login 2>/dev/null)
protocol=$({tool} config get git_protocol --host github.com 2>/dev/null)
[ -n "$protocol" ] || protocol=https
{tool} auth login --hostname github.com --git-protocol "$protocol" --skip-ssh-key --web
[ -n "$old" ] && {tool} auth switch --hostname github.com --user "$old"
"#
            );
        } else {
            for (k, v) in vars {
                script += &format!("{k}={} ", quote(v))
            }
            script += &format!("{tool} {}\n", args.join(" "));
        }
        let mut file = tempfile::Builder::new()
            .prefix("login-")
            .suffix(".command")
            .tempfile_in(&p.store.support)?;
        file.write_all(script.as_bytes())?;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o700))?;
        let (_, path) = file.keep()?;
        open(path.to_str().ok_or_else(invalid)?)?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(&exe);
        cmd.creation_flags(0x10).envs(vars);
        if provider == Copilot {
            let read = |args: &[&str]| {
                System::default()
                    .run(
                        p,
                        Cli {
                            name: "gh",
                            args: args.iter().map(|s| s.to_string()).collect(),
                            timeout: 15,
                            env: vec![],
                            input: None,
                        },
                    )
                    .filter(|o| o.success)
                    .map(|o| String::from_utf8_lossy(&o.bytes).trim().to_owned())
            };
            let old = read(&["api", "user", "--jq", ".login"]);
            let protocol = read(&["config", "get", "git_protocol", "--host", "github.com"])
                .unwrap_or_else(|| "https".into());
            let status = cmd
                .args([
                    "auth",
                    "login",
                    "--hostname",
                    "github.com",
                    "--git-protocol",
                    &protocol,
                    "--skip-ssh-key",
                    "--web",
                ])
                .status()?;
            if let Some(name) = old.filter(|s| !s.is_empty()) {
                require(
                    Command::new(&exe)
                        .creation_flags(0x08000000)
                        .args([
                            "auth",
                            "switch",
                            "--hostname",
                            "github.com",
                            "--user",
                            &name,
                        ])
                        .status()?
                        .success(),
                )?;
            }
            require(status.success())?;
        } else {
            cmd.args(args).spawn()?;
        }
    }
    Ok(result)
}
fn remove(p: &Paths, a: &Account) -> io::Result<()> {
    if let Some(home) = &a.home {
        let path = Path::new(home);
        let parent = p.store.accounts(a.provider);
        require(
            a.provider.uses_home()
                && path.parent() == Some(&parent)
                && !path.is_symlink()
                && path.is_dir()
                && path.canonicalize()?.parent() == Some(&parent.canonicalize()?)
                && !parent.is_symlink(),
        )?;
        if a.provider == Provider::Claude {
            let _ = cli(
                p,
                &["auth", "logout"],
                vec![("CLAUDE_CONFIG_DIR", home.clone())],
            );
        }
        #[cfg(not(windows))]
        require(Command::new("/usr/bin/trash").arg(path).status()?.success())?;
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Shell::*;
            let names: Vec<_> = home.encode_utf16().chain([0, 0]).collect();
            let mut op = SHFILEOPSTRUCTW {
                wFunc: FO_DELETE,
                pFrom: names.as_ptr(),
                fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as _,
                ..Default::default()
            };
            // SAFETY: names is a double-NUL-terminated list of one validated path.
            require(unsafe { SHFileOperationW(&mut op) } == 0 && op.fAnyOperationsAborted == 0)?;
        }
        return Ok(());
    }
    require(
        a.provider == Provider::Cursor && !a.current && !a.desktop
            || a.provider.uses_open_code() && a.id.starts_with("key-"),
    )?;
    credential(p.store.credential(a), None)
}
pub(super) fn execute(job: Job) -> io::Result<Change> {
    match job {
        Job::Check => return Ok(Change::Release(update::check())),
        Job::Update(r) => return update::install(r),
        _ => {}
    }
    let p = Paths::native()?;
    match job {
        Job::Key(provider, domain, name, value) => {
            return add_key(p, provider, domain, name, value);
        }
        Job::Setup(provider) => return setup(p, provider),
        Job::Remove(a) => {
            remove(&p, &a)?;
            return Ok(Change::Remove(a));
        }
        Job::Plugin(on) => plugin(&p, on)?,
        Job::Cursor(on) => integration::set_cursor(
            p.platform(),
            &p.home.join(".cursor/hooks.json"),
            terminal()?.to_str().ok_or_else(invalid)?,
            on,
        )?,
        Job::Shell(i, on) => {
            let shell = profiles(&p);
            let path = &shell.get(i).ok_or_else(invalid)?.1;
            let exe = terminal()?;
            require(!on || exe.is_file())?;
            integration::set_profile(p.platform(), path, exe.to_str().ok_or_else(invalid)?, on)?;
            if !on {
                return Ok(Change::ShellRemoved);
            }
        }
        _ => unreachable!(),
    }
    Ok(Change::Inspect)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_status_respects_utf16_byte_order_and_legacy_markers() {
        let text = integration::block(Platform::Windows, "C:\\Example\\QuotaKite.Terminal.exe");
        for little in [true, false] {
            let mut raw = vec![];
            for word in std::iter::once(0xfeff).chain(text.encode_utf16()) {
                raw.extend(if little {
                    word.to_le_bytes()
                } else {
                    word.to_be_bytes()
                })
            }
            assert_eq!(
                integration::installed(Platform::Windows, &profile(&raw)),
                (true, false)
            );
        }
        let legacy = text.replace("# v2\r\n", "");
        assert_eq!(
            integration::installed(Platform::Windows, &legacy),
            (true, true)
        );
    }
    #[test]
    fn input_limits_and_managed_directory_boundary() {
        assert!(!valid("short") && !valid(&"a".repeat(4097)));
        assert!(valid("fixture-only"));
        for c in [" ", "\t", "\"", "\\", "\n", "密"] {
            assert!(!valid(&format!("fixture-{c}")))
        }
        let root = tempfile::tempdir().unwrap();
        let base = root.path().to_owned();
        let p = Paths::new(base.clone(), base.clone(), base.clone(), Platform::NATIVE).unwrap();
        let other = base.join("unmanaged");
        fs::create_dir(&other).unwrap();
        let a = Account {
            provider: Provider::Codex,
            id: "fixture".into(),
            label: "Example".into(),
            current: false,
            desktop: false,
            home: Some(other.to_string_lossy().to_string()),
        };
        assert!(remove(&p, &a).is_err());
        assert!(other.is_dir());
    }
}

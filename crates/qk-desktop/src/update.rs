use super::*;
use qk_core::settings::Release;
use qk_providers::{Backend, Request, System};
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path, time::Duration};
const CURRENT: &str = include_str!("../../../VERSION");
const ASSET: &str = if cfg!(windows) {
    "QuotaKite-Setup.exe"
} else {
    "QuotaKite.dmg"
};
const BASE: &str = "https://github.com/rootSunc/QuotaKite/releases";

pub fn due(last: Option<Time>, at: Time) -> bool {
    last.is_none_or(|t| t > at || at - t >= TimeDelta::days(7))
}
fn parts(s: &str) -> Option<Vec<u32>> {
    s.split('.')
        .map(|v| {
            if (1..=8).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_digit()) {
                v.parse().ok()
            } else {
                None
            }
        })
        .collect()
}
pub fn newer(tag: &str, current: &str) -> bool {
    let (Some(mut new), Some(mut old)) =
        (parts(tag.strip_prefix('v').unwrap_or(tag)), parts(current))
    else {
        return false;
    };
    let width = new.len().max(old.len());
    new.resize(width, 0);
    old.resize(width, 0);
    new > old
}
pub fn available(s: &Settings) -> Option<&Release> {
    s.latest_release
        .as_ref()
        .filter(|r| s.checks_for_updates && newer(&r.tag, CURRENT.trim()))
}
fn parse(bytes: &[u8]) -> Option<Release> {
    let obj: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let tag = obj["tag_name"].as_str()?;
    parts(tag.strip_prefix('v').unwrap_or(tag))?;
    let digest = obj["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|f| f["name"] == ASSET))
        .and_then(|f| f["digest"].as_str())
        .map(str::to_ascii_lowercase)
        .filter(|s| {
            s.strip_prefix("sha256:")
                .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        });
    Some(Release::new(tag.into(), digest))
}
pub(super) fn check() -> Option<Release> {
    let response = System::default()
        .send(Request {
            url: "https://api.github.com/repos/rootSunc/QuotaKite/releases/latest".into(),
            headers: vec![("Accept", "application/vnd.github+json".into())],
            body: None,
        })
        .ok()?;
    if response.status != 200 {
        return None;
    }
    parse(&response.bytes)
}
fn verify(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}
fn download(url: &str, digest: &str, target: &Path) -> io::Result<()> {
    use std::io::{Read, Write};
    use ureq::{
        Agent,
        tls::{RootCerts, TlsConfig, TlsProvider},
    };
    // Asset redirects use a separate HTTPS client without provider headers.
    let agent: Agent = Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .https_only(true)
        .user_agent("QuotaKite")
        .max_redirects(5)
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let mut res = agent
        .get(url)
        .call()
        .map_err(|_| io::ErrorKind::NotConnected)?;
    verify(res.status() == 200)?;
    let mut reader = res
        .body_mut()
        .with_config()
        .limit(512 * 1024 * 1024)
        .reader();
    let mut file = fs::File::create_new(target)?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    file.sync_all()?;
    verify(format!("sha256:{:x}", hash.finalize()) == digest)
}
pub(super) fn install(r: Release) -> io::Result<Change> {
    verify(newer(&r.tag, CURRENT.trim()))?;
    let Some(digest) = r.digest else {
        setup::open(&format!("{BASE}/tag/{}", r.tag))?;
        return Ok(Change::Inspect);
    };
    let url = format!("{BASE}/download/{}/{ASSET}", r.tag);
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe()?;
        let app = exe.ancestors().nth(3).ok_or(io::ErrorKind::NotFound)?;
        verify(app.extension().is_some_and(|e| e == "app"))?;
        let dir = tempfile::Builder::new()
            .prefix(".QuotaKite-")
            .tempdir_in(app.parent().unwrap())?;
        let disk = dir.path().join(ASSET);
        download(&url, &digest, &disk)?;
        replace(app, dir, r.tag.trim_start_matches('v'))?;
        Ok(Change::Restart)
    }
    #[cfg(windows)]
    {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join(ASSET);
        download(&url, &digest, &file)?;
        let name = file.to_str().ok_or(io::ErrorKind::InvalidData)?;
        fs::write(
            format!("{name}:Zone.Identifier"),
            format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={url}\r\n"),
        )?;
        // Let Explorer apply its download checks. The installer closes the
        // installed app itself. Cancelling must leave the current UI running.
        use windows_sys::Win32::{
            Foundation::{CloseHandle, ERROR_CANCELLED},
            System::Threading::{INFINITE, WaitForSingleObject},
            UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        };
        let path: Vec<_> = name.encode_utf16().chain([0]).collect();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as _,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpFile: path.as_ptr(),
            nShow: 1,
            ..Default::default()
        };
        // SAFETY: path is NUL terminated and remains alive through the call.
        // This runs on the installer worker, never on the window thread.
        unsafe {
            if ShellExecuteExW(&mut info) == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_CANCELLED as i32) {
                    return Err(error);
                }
            } else if !info.hProcess.is_null() {
                WaitForSingleObject(info.hProcess, INFINITE);
                CloseHandle(info.hProcess);
            }
        }
        Ok(Change::Inspect)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (url, digest);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(target_os = "macos")]
fn replace(app: &Path, dir: tempfile::TempDir, version: &str) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt, process::Command};
    fn validate(bundle: &Path, expected: &str) -> io::Result<()> {
        verify(bundle.is_dir() && !bundle.is_symlink())?;
        for (key, value) in [
            ("CFBundleIdentifier", "local.quotakite"),
            ("CFBundleExecutable", "QuotaKite"),
            ("CFBundleShortVersionString", expected),
        ] {
            let info = Command::new("/usr/bin/plutil")
                .args(["-extract", key, "raw", "-o", "-"])
                .arg(bundle.join("Contents/Info.plist"))
                .output()?;
            verify(info.status.success() && String::from_utf8_lossy(&info.stdout).trim() == value)?;
        }
        Ok(())
    }
    validate(app, CURRENT.trim())?;
    let mount = dir.path().join("mount");
    let staged = dir.path().join("QuotaKite.app");
    verify(
        Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-readonly",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&mount)
            .arg(dir.path().join(ASSET))
            .output()?
            .status
            .success(),
    )?;
    let source = mount.join("QuotaKite.app");
    let copy = validate(&source, version).and_then(|_| {
        Command::new("/usr/bin/ditto")
            .arg(source)
            .arg(&staged)
            .status()
    });
    if !Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .output()
        .is_ok_and(|r| r.status.success())
    {
        // Avoid recursive cleanup inside a mounted image.
        let _ = dir.keep();
        return Err(io::Error::other("could not detach disk"));
    }
    verify(copy?.success())?;
    validate(&staged, version)?;
    let signature = Command::new("/usr/bin/codesign")
        .args(["-d", "-vv", "-r-"])
        .arg(app)
        .output()?;
    verify(signature.status.success())?;
    let description = String::from_utf8_lossy(&signature.stderr);
    let mut check = Command::new("/usr/bin/codesign");
    check.args(["--verify", "--strict", "--deep", "--all-architectures"]);
    if !description.lines().any(|l| l == "Signature=adhoc") {
        let output = String::from_utf8_lossy(&signature.stdout);
        let req = output
            .lines()
            .chain(description.lines())
            .find_map(|s| s.strip_prefix("designated => "))
            .filter(|s| !s.is_empty())
            .ok_or(io::ErrorKind::InvalidData)?;
        check.arg(format!("-R={req}"));
    }
    verify(check.arg(&staged).status()?.success())?;
    let a = CString::new(app.as_os_str().as_bytes())?;
    let b = CString::new(staged.as_os_str().as_bytes())?;
    // SAFETY: the two same-volume paths are NUL terminated and live across both swaps.
    let swap = || unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) == 0 };
    verify(swap())?;
    if !Command::new("/usr/bin/open")
        .arg("-n")
        .arg(app)
        .args(["--args", "--after-update"])
        .status()
        .is_ok_and(|s| s.success())
    {
        if !swap() {
            let _ = dir.keep();
        }
        return Err(io::Error::other("could not launch update"));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_contract() {
        assert!(newer("v0.10", "0.9.9"));
        for tag in [
            "v0.9.0.0",
            "0..11",
            "0.10-pre",
            "../1",
            "v+1",
            "vv1",
            "９",
            "123456789",
        ] {
            assert!(!newer(tag, "0.9"));
        }
        let t = now();
        assert!(
            due(None, t)
                && due(Some(t + TimeDelta::seconds(1)), t)
                && due(Some(t - TimeDelta::days(7)), t)
        );
        assert!(!due(Some(t - TimeDelta::days(6)), t));
        let sample = |s: &str| {
            parse(
                serde_json::json!({"tag_name":"v99","assets":[{"name":ASSET,"digest":s}]})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap()
        };
        assert!(sample("sha256:bad").digest.is_none());
        assert_eq!(
            sample(&format!("SHA256:{}", "A".repeat(64))).digest,
            Some(format!("sha256:{}", "a".repeat(64)))
        );
    }
}

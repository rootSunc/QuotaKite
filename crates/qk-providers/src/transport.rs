//! The native transports are used only by the explicit live refresh host.
use super::*;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

pub struct System {
    http: Agent,
}
impl Default for System {
    fn default() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let http = Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .user_agent("QuotaKite")
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_global(Some(Duration::from_secs(15)))
            .max_idle_age(Duration::from_secs(20))
            .build()
            .into();
        Self { http }
    }
}
pub(super) fn exchange(agent: &Agent, req: Request, limit: u64) -> io::Result<Response> {
    let method = if req.body.is_some() { "POST" } else { "GET" };
    let mut builder = ureq::http::Request::builder().method(method).uri(req.url);
    for (name, value) in req.headers {
        builder = builder.header(name, value)
    }
    let request = builder
        .body(req.body.unwrap_or_default())
        .map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut response = agent
        .run(request)
        .map_err(|_| io::ErrorKind::NotConnected)?;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| io::ErrorKind::InvalidData)?;
    Ok(Response {
        status,
        bytes,
        retry_after,
    })
}
impl Backend for System {
    fn installed(&self, paths: &Paths, name: &str) -> bool {
        find(paths, name).is_some()
    }
    fn run(&self, paths: &Paths, cmd: Cli) -> Option<Output> {
        run(paths, &find(paths, cmd.name)?, cmd)
    }
    fn credential(&self, paths: &Paths, id: CredentialId) -> Option<String> {
        match id {
            #[cfg(target_os = "macos")]
            CredentialId::Keychain { service, account } => {
                let mut args = vec!["find-generic-password".into(), "-s".into(), service];
                if !account.is_empty() {
                    args.extend(["-a".into(), account]);
                }
                args.push("-w".into());
                let output = run(
                    paths,
                    Path::new("/usr/bin/security"),
                    Cli {
                        name: "security",
                        args,
                        timeout: 60,
                        env: vec![],
                        input: None,
                    },
                )?;
                if !output.success {
                    return None;
                }
                Some(String::from_utf8(output.bytes).ok()?.trim().to_owned())
            }
            #[cfg(windows)]
            CredentialId::Windows(target) => {
                let _ = paths;
                use windows_sys::Win32::Security::Credentials::{
                    CRED_TYPE_GENERIC, CredFree, CredReadW,
                };
                if target.contains('\0') {
                    return None;
                }
                let name: Vec<u16> = target.encode_utf16().chain([0]).collect();
                let mut ptr = std::ptr::null_mut();
                // CredReadW owns the allocation until CredFree. The legacy
                // CredentialBlob stores exactly BlobSize bytes of UTF-8.
                unsafe {
                    if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0
                        || ptr.is_null()
                    {
                        return None;
                    }
                    let blob = (*ptr).CredentialBlob;
                    let len = (*ptr).CredentialBlobSize as usize;
                    let value = if blob.is_null() || len == 0 {
                        None
                    } else {
                        std::str::from_utf8(std::slice::from_raw_parts(blob, len))
                            .ok()
                            .map(str::to_owned)
                    };
                    CredFree(ptr.cast());
                    value
                }
            }
            _ => {
                let _ = paths;
                None
            }
        }
    }
    fn send(&self, req: Request) -> io::Result<Response> {
        exchange(&self.http, req, 4 << 20)
    }
}

pub fn find(paths: &Paths, name: &str) -> Option<PathBuf> {
    if !matches!(
        name,
        "codex" | "claude" | "agy" | "gh" | "amp" | "grok" | "cursor-agent"
    ) {
        return None;
    }
    let mut dirs = vec![
        paths.home.join(".local/bin"),
        paths.home.join(".grok/bin"),
        paths.home.join(".amp/bin"),
    ];
    let endings = if cfg!(windows) {
        dirs.extend([
            paths.home.join(".opencode/bin"),
            paths.local.join("cursor-agent"),
            paths.local.join("agy/bin"),
            paths.local.join("Programs/OpenAI/Codex/bin"),
            paths.roaming.join("npm"),
        ]);
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path).filter(|p| p.is_absolute()))
        }
        &[".exe", ".cmd"][..]
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
        &[""][..]
    };
    for dir in dirs {
        for ext in endings {
            let path = dir.join(format!("{name}{ext}"));
            if !path.is_file() {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if !path
                    .metadata()
                    .ok()
                    .is_some_and(|m| m.permissions().mode() & 0o111 != 0)
                {
                    continue;
                }
            }
            return Some(path);
        }
    }
    None
}

// An npm launcher may start another executable and keep its pipes open.
// Closing this private job on timeout also terminates its descendants.
#[cfg(windows)]
pub fn command_job(child: &std::process::Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // The job is unnamed and owned by this invocation. The child handle and
    // limits remain valid for the duration of both synchronous calls.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return None;
        }
        let job = OwnedHandle::from_raw_handle(raw);
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return None;
        }
        Some(job)
    }
}

fn run(paths: &Paths, exe: &Path, cmd: Cli) -> Option<Output> {
    if exe
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("cmd"))
        && cmd
            .args
            .iter()
            .any(|a| a.contains(['"', '&', '|', '<', '>', '^', '%', '!', '\r', '\n']))
    {
        return None;
    }
    let mut c = Command::new(exe);
    c.env_clear()
        .args(cmd.args)
        .current_dir(std::env::temp_dir())
        .stdin(if cmd.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    let inherit = {
        use std::os::unix::process::CommandExt;
        c.process_group(0)
            .env("HOME", &paths.home)
            .env("LANG", "en_US.UTF-8")
            .env(
                "PATH",
                format!(
                    "{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
                    exe.parent()?.display()
                ),
            );
        ["USER", "LOGNAME", "TMPDIR"]
    };
    #[cfg(windows)]
    let inherit = {
        use std::os::windows::process::CommandExt;
        let _ = paths;
        c.creation_flags(0x08000000);
        [
            "SystemRoot",
            "SystemDrive",
            "windir",
            "ComSpec",
            "PATHEXT",
            "TEMP",
            "TMP",
            "TMPDIR",
            "USERPROFILE",
            "HOMEDRIVE",
            "HOMEPATH",
            "HOME",
            "USERNAME",
            "USERDOMAIN",
            "USER",
            "APPDATA",
            "LOCALAPPDATA",
            "ProgramData",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "CommonProgramFiles",
            "PROCESSOR_ARCHITECTURE",
            "NUMBER_OF_PROCESSORS",
            "OS",
            "PATH",
        ]
    };
    for k in inherit {
        if let Some(v) = std::env::var_os(k) {
            c.env(k, v);
        }
    }
    c.envs(cmd.env);
    let mut child = c.spawn().ok()?;
    #[cfg(windows)]
    let job = command_job(&child);
    let timeout = Duration::from_secs(cmd.timeout);
    let started = Instant::now();
    let early = cmd.input.is_some();
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    // Keep app-server stdin open until the matching JSON-RPC response arrives.
    // Even a process that never closes stdout has a bounded lifetime.
    let reader = std::thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let mut block = [0; 8192];
        let mut offset = 0;
        loop {
            let Ok(n) = stdout.read(&mut block) else {
                return;
            };
            if n == 0 {
                break;
            }
            if bytes.len() + n > 4 << 20 {
                return;
            }
            bytes.extend_from_slice(&block[..n]);
            if early && let Some(i) = bytes[offset..].iter().rposition(|b| *b == b'\n') {
                let end = offset + i + 1;
                if remote::answer(&bytes[offset..end]).is_some() {
                    break;
                }
                offset = end;
            }
        }
        let _ = tx.send(bytes);
    });
    let bytes = if reader.is_ok()
        && cmd.input.is_none_or(|input| {
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(input.as_bytes())
                .is_ok()
        }) {
        rx.recv_timeout(timeout.saturating_sub(started.elapsed()))
            .ok()
    } else {
        None
    };
    drop(child.stdin.take());
    if !early && bytes.is_some() {
        while started.elapsed() < timeout {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return Some(Output {
                        success: status.success(),
                        bytes: bytes?,
                    });
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => break,
            }
        }
    }
    // A group created for this invocation can also contain a CLI's launcher.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    drop(job);
    let _ = child.kill();
    let _ = child.wait();
    if early {
        Some(Output {
            success: false,
            bytes: bytes?,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_redirects_and_does_not_follow_location() {
        use std::net::TcpListener;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let target = url.clone();
        let worker = std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            let mut buf = [0; 1024];
            let _ = client.read(&mut buf).unwrap();
            write!(client,"HTTP/1.1 302 Found\r\nLocation: {target}next\r\nRetry-After: 70\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let agent = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        let result = exchange(
            &agent,
            Request {
                url,
                headers: vec![],
                body: None,
            },
            256,
        )
        .unwrap();
        worker.join().unwrap();
        assert_eq!(result.status, 302);
        assert_eq!(result.retry_after.as_deref(), Some("70"));
    }
}

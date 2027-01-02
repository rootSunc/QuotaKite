//! Token feeds are separate from the quota queue. Never launch the desktop app.
use super::*;
use local::Login;
use qk_core::tokens::{TokenFeeds, UsageRequest};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::Duration;

struct Feeds<'a, B> {
    sources: &'a Sources<B>,
    hub: Option<Hub>,
    cursor: Option<Login>,
}
impl<B: Backend> Sources<B> {
    pub fn token_feeds(&self) -> impl TokenFeeds + '_ {
        Feeds {
            sources: self,
            hub: None,
            cursor: None,
        }
    }
}
impl<B: Backend> TokenFeeds for Feeds<'_, B> {
    fn summaries(&mut self) -> io::Result<Option<Vec<u8>>> {
        self.hub = Hub::connect(&self.sources.paths.home);
        self.hub
            .as_ref()
            .map(|h| h.request("GetAllCascadeTrajectories", json!({})))
            .transpose()
    }
    fn generations(&mut self, id: &str) -> io::Result<Vec<u8>> {
        let hub = self.hub.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        hub.request(
            "GetCascadeTrajectoryGeneratorMetadata",
            json!({"cascadeId":id}),
        )
    }
    fn usage(&mut self, req: &UsageRequest) -> io::Result<Vec<u8>> {
        if req.page == 1 {
            self.cursor = self.sources.current_cursor()
        }
        let login = self.cursor.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        let request = Request::cursor(
            self.sources.paths.platform(),
            &login.account.id,
            &login.token,
            "dashboard/get-filtered-usage-events",
        )
        .post(json!(req));
        let res = self.sources.backend.send(request)?;
        if res.status != 200 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(res.bytes)
    }
}

struct Hub {
    agent: ureq::Agent,
    port: u16,
    csrf: String,
}
impl Hub {
    fn connect(home: &Path) -> Option<Self> {
        let dir = home.join(".gemini/antigravity/daemon");
        for entry in fs::read_dir(dir).ok()?.flatten() {
            let name = entry.file_name();
            let Some(name) = name
                .to_str()
                .filter(|n| n.starts_with("hub_") && n.ends_with(".json"))
            else {
                continue;
            };
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
            if !meta.is_file() || meta.len() >= 4096 {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // getuid takes no arguments and returns the invoking user.
                if meta.uid() != unsafe { libc::getuid() } || meta.mode() & 0o077 != 0 {
                    continue;
                }
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            let v = local::read(entry.path());
            if let Some((pid, port, csrf)) = record(name, &v)
                && owns_listener(pid, port)
            {
                let agent = ureq::Agent::config_builder()
                    .proxy(None)
                    .max_redirects(0)
                    .max_redirects_will_error(false)
                    .timeout_global(Some(Duration::from_secs(2)))
                    .build()
                    .into();
                return Some(Self {
                    agent,
                    port,
                    csrf: csrf.into(),
                });
            }
        }
        None
    }
    fn request(&self, method: &str, body: Value) -> io::Result<Vec<u8>> {
        let req = Request {
            url: format!(
                "http://127.0.0.1:{}/exa.language_server_pb.LanguageServerService/{method}",
                self.port
            ),
            headers: vec![
                ("Content-Type", "application/json".into()),
                ("Connect-Protocol-Version", "1".into()),
                ("X-Codeium-Csrf-Token", self.csrf.clone()),
            ],
            body: Some(body.to_string().into_bytes()),
        };
        let res = transport::exchange(&self.agent, req, 8 << 20)?;
        if res.status != 200 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(res.bytes)
    }
}
fn record<'a>(name: &str, v: &'a Value) -> Option<(i32, u16, &'a str)> {
    let port = u16::try_from(v["httpPort"].as_u64()?).ok()?;
    let pid = i32::try_from(v["pid"].as_u64()?).ok()?;
    let csrf = v["csrfToken"].as_str()?;
    (pid > 0
        && port > 0
        && v["subclientType"] == "hub"
        && name == format!("hub_{port}.json")
        && !csrf.is_empty()
        && csrf.bytes().all(|b| b.is_ascii_graphic()))
    .then_some((pid, port, csrf))
}

// A stale record must never send the hub token to a reused local port.
#[cfg(target_os = "macos")]
fn owns_listener(pid: i32, port: u16) -> bool {
    use libproc::libproc::proc_pid::pidpath;
    pidpath(pid)
        .is_ok_and(|s| s.ends_with("/Antigravity.app/Contents/Resources/bin/language_server"))
        && listening(pid, port)
}
#[cfg(target_os = "macos")]
fn listening(pid: i32, port: u16) -> bool {
    use libproc::libproc::{
        bsd_info::BSDInfo,
        file_info::{ListFDs, ProcFDType, pidfdinfo},
        net_info::{SocketFDInfo, SocketInfoKind},
        proc_pid::{listpidinfo, pidinfo},
    };
    let Ok(info) = pidinfo::<BSDInfo>(pid, 0) else {
        return false;
    };
    let Ok(fds) = listpidinfo::<ListFDs>(pid, info.pbi_nfiles as usize + 8) else {
        return false;
    };
    fds.into_iter().any(|fd| {
        if !matches!(ProcFDType::from(fd.proc_fdtype), ProcFDType::Socket) {
            return false;
        }
        let Ok(socket) = pidfdinfo::<SocketFDInfo>(pid, fd.proc_fd) else {
            return false;
        };
        if !matches!(
            SocketInfoKind::from(socket.psi.soi_kind),
            SocketInfoKind::Tcp
        ) || socket.psi.soi_family != libc::AF_INET
        {
            return false;
        }
        // The socket kind and address family select the TCP and IPv4 union fields.
        unsafe {
            let tcp = socket.psi.soi_proto.pri_tcp;
            tcp.tcpsi_state == 1
                && tcp.tcpsi_ini.insi_lport == i32::from(port.to_be())
                && tcp.tcpsi_ini.insi_laddr.ina_46.i46a_addr4.s_addr
                    == u32::from_ne_bytes([127, 0, 0, 1])
        }
    })
}
#[cfg(windows)]
fn owns_listener(pid: i32, port: u16) -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER},
        System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
    };
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // The path buffer is writable for len UTF-16 units. Close the handle on
    // both success and failure before inspecting the independent TCP table.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
        if handle.is_null() {
            return false;
        }
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0
            || !String::from_utf16_lossy(&path[..len as usize])
                .to_ascii_lowercase()
                .ends_with(r"\antigravity\resources\bin\language_server.exe")
        {
            return false;
        }
    }
    let mut size = 0;
    // MIB_TCPTABLE_OWNER_PID begins with a row count, then six DWORDs per row.
    unsafe {
        GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            2,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
    }
    if !(4..=4 << 20).contains(&size) {
        return false;
    }
    let mut table = vec![0u32; (size as usize).div_ceil(4)];
    if unsafe {
        GetExtendedTcpTable(
            table.as_mut_ptr().cast(),
            &mut size,
            0,
            2,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        )
    } != 0
    {
        return false;
    }
    table[1..]
        .as_chunks::<6>()
        .0
        .iter()
        .take(table[0] as usize)
        .any(|row| row[5] == pid as u32 && row[1] == 0x0100007f && row[2] as u16 == port.to_be())
}
#[cfg(not(any(windows, target_os = "macos")))]
fn owns_listener(_: i32, _: u16) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_stale_hub_records() {
        let mut v = json!({"pid":42,"httpPort":9876,"subclientType":"hub","csrfToken":"sample"});
        assert!(record("hub_9876.json", &v).is_some());
        assert!(record("hub_9875.json", &v).is_none());
        v["csrfToken"] = json!("bad\nvalue");
        assert!(record("hub_9876.json", &v).is_none());
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn listener_must_also_belong_to_the_vendor() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let pid = std::process::id() as i32;
        assert!(listening(pid, port));
        assert!(!owns_listener(pid, port));
    }
}

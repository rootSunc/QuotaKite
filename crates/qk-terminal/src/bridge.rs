//! Observe the CLI's private loopback server. Approval requests always go
//! unanswered here so that only the foreground TUI can authorize actions.
use super::*;
use std::io::Read;
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::{
    Message,
    client::{IntoClientRequest, client_with_config},
    protocol::WebSocketConfig,
};
use turn::{Point, Turn};

pub(crate) struct Bridge {
    server: Child,
    #[cfg(windows)]
    _job: Option<std::os::windows::io::OwnedHandle>,
    socket: Option<TcpStream>,
    state: Arc<Mutex<Option<Turn>>>,
    monitor: Option<thread::JoinHandle<()>>,
}
impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(socket) = &self.socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
        let _ = self.server.kill();
        let _ = self.server.wait();
        if let Some(thread) = self.monitor.take() {
            let _ = thread.join();
        }
    }
}
fn address(mut stderr: std::process::ChildStderr, tx: mpsc::Sender<u16>) {
    let mut line = Vec::new();
    let mut buf = [0; 4096];
    while let Ok(n) = stderr.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' {
                if let Some((_, s)) =
                    String::from_utf8_lossy(&line).rsplit_once("listening on: ws://127.0.0.1:")
                    && let Ok(port) = s.trim_end().parse::<u16>()
                    && port > 0
                {
                    let _ = tx.send(port);
                    drop(tx);
                    let _ = io::copy(&mut stderr, &mut io::sink());
                    return;
                }
                line.clear();
            } else {
                if line.len() >= 16384 {
                    line.drain(..16256);
                }
                line.push(b)
            }
        }
    }
}
impl Bridge {
    pub fn turn(&self) -> Option<Turn> {
        self.state.lock().unwrap().clone()
    }
    pub fn connected(&self) -> bool {
        self.monitor.as_ref().is_some_and(|t| !t.is_finished())
    }
    pub fn start(
        cmd: &mut Command,
        folder: &Path,
        from: Option<&Point>,
        lang: Language,
        events: mpsc::SyncSender<()>,
    ) -> io::Result<Self> {
        let secret = format!("{}{}", Uuid::new_v4(), Uuid::new_v4());
        let key = folder.join("key");
        write(&key, secret.as_bytes(), false)?;
        let mut start = Command::new(cmd.get_program());
        start.envs(cmd.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            start.creation_flags(0x08000000);
        }
        let server = start
            .args([
                "app-server",
                "--listen",
                "ws://127.0.0.1:0",
                "--ws-auth",
                "capability-token",
                "--ws-token-file",
            ])
            .arg(&key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut bridge = Self {
            #[cfg(windows)]
            _job: qk_providers::command_job(&server),
            server,
            socket: None,
            state: Arc::default(),
            monitor: None,
        };
        let stderr = bridge.server.stderr.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new().spawn(move || address(stderr, tx))?;
        let deadline = Instant::now() + Duration::from_secs(15);
        let port = rx
            .recv_timeout(Duration::from_secs(if cfg!(windows) { 15 } else { 8 }))
            .map_err(|_| invalid())?;
        let endpoint = format!("ws://127.0.0.1:{port}");
        let mut request = endpoint
            .as_str()
            .into_client_request()
            .map_err(|_| invalid())?;
        request.headers_mut().insert(
            "Authorization",
            format!("Bearer {secret}").parse().map_err(|_| invalid())?,
        );
        let deadline = if cfg!(windows) {
            deadline
        } else {
            Instant::now() + Duration::from_secs(15)
        };
        let remaining = || deadline.saturating_duration_since(Instant::now());
        let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), remaining())?;
        stream.set_read_timeout(Some(remaining()))?;
        stream.set_write_timeout(Some(remaining()))?;
        bridge.socket = Some(stream.try_clone()?);
        let (ready, rx) = mpsc::sync_channel(1);
        let state = bridge.state.clone();
        let cwd = std::env::current_dir()?.to_string_lossy().to_string();
        let mut rpc = Observer {
            cwd: cwd.clone(),
            from: from.cloned(),
            root: None,
            attached: false,
            turn: None,
            ready: Some(ready),
        };
        let observe = move || {
            let config = WebSocketConfig::default()
                .max_message_size(Some(32 << 20))
                .max_frame_size(Some(32 << 20));
            let Ok((mut ws, _)) = client_with_config(request, stream, Some(config)) else {
                return;
            };
            let initialize = json!({
                "method": "initialize", "id": 1,
                "params": {
                    "clientInfo": {"name": "quotakite", "version": "1"},
                    "capabilities": {"experimentalApi": true}
                }
            });
            if ws.send(Message::text(initialize.to_string())).is_err() {
                return;
            }
            'read: while let Ok(message) = ws.read() {
                if !message.is_text() {
                    continue;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&message.into_data()) else {
                    continue;
                };
                let initializing = rpc.ready.is_some();
                let Ok(out) = rpc.receive(&v) else { break };
                for v in out {
                    if ws.send(Message::text(v.to_string())).is_err() {
                        break 'read;
                    }
                }
                if initializing && rpc.ready.is_none() {
                    let _ = ws.get_ref().set_read_timeout(None);
                }
                let mut observed = state.lock().unwrap();
                if *observed != rpc.turn {
                    observed.clone_from(&rpc.turn);
                    let _ = events.try_send(());
                }
            }
            *state.lock().unwrap() = None;
            let _ = events.try_send(());
        };
        bridge.monitor = Some(thread::Builder::new().spawn(observe)?);
        let fork = rx.recv_timeout(remaining()).map_err(|_| invalid())?;
        fs::remove_file(key)?;
        cmd.env("QUOTAKITE_SERVER_TOKEN", secret).args([
            "--remote",
            &endpoint,
            "--remote-auth-token-env",
            "QUOTAKITE_SERVER_TOKEN",
        ]);
        if let Some(id) = fork {
            cmd.args(["resume", &id, launch::prompt(lang)]);
        } else {
            cmd.args(["-C", &cwd]);
        }
        Ok(bridge)
    }
}
struct Observer {
    cwd: String,
    from: Option<Point>,
    root: Option<Point>,
    attached: bool,
    turn: Option<Turn>,
    ready: Option<mpsc::SyncSender<Option<String>>>,
}
impl Observer {
    fn started(&mut self, id: Option<String>) {
        if let Some(tx) = self.ready.take() {
            let _ = tx.send(id);
        }
    }
    fn clear(&mut self) {
        self.root = None;
        self.turn = None;
        self.attached = false
    }
    fn receive(&mut self, v: &Value) -> io::Result<Vec<Value>> {
        let mut send = Vec::new();
        let method = v["method"].as_str();
        let reply = if method.is_none() {
            v["id"].as_u64().or_else(|| v["id"].as_str()?.parse().ok())
        } else {
            None
        };
        let params = &v["params"];
        if reply == Some(1) {
            if !v["result"].is_object() {
                return Err(invalid());
            }
            send.push(json!({"method":"initialized"}));
            if let Some(from) = &self.from {
                send.push(json!({"method":"thread/fork","id":2,"params":{"threadId":from.id,"path":from.path,"cwd":self.cwd,"excludeTurns":true}}));
            } else {
                self.started(None)
            }
        }
        let fork = reply == Some(2);
        if method == Some("thread/started") || fork {
            let t = if fork {
                &v["result"]["thread"]
            } else {
                &params["thread"]
            };
            let child = !t["parentThreadId"].is_null() || !t["source"]["subAgent"].is_null();
            if !child
                && let (Some(id), Some(path), Some(dir)) =
                    (t["id"].as_str(), t["path"].as_str(), t["cwd"].as_str())
                && turn::same(Platform::NATIVE, &self.cwd, dir)
            {
                if fork {
                    let from = self.from.as_ref().ok_or_else(invalid)?;
                    if id == from.id || t["forkedFromId"] != from.id {
                        return Err(invalid());
                    }
                    self.started(Some(id.into()));
                }
                if fork || self.root.as_ref().is_none_or(|root| root.id != id) {
                    self.clear();
                    self.root = Some(Point {
                        explicit: true,
                        ..Point::new(id, path)
                    });
                    self.attached = fork;
                }
            } else if fork {
                return Err(invalid());
            } else if !child {
                self.clear()
            }
        }
        let Some(root) = &self.root else {
            return Ok(send);
        };
        if reply == Some(3) && v.get("error").is_some() {
            self.attached = false
        }
        if params["threadId"] != root.id {
            return Ok(send);
        }
        if method == Some("thread/closed") {
            self.clear();
            return Ok(send);
        }
        self.turn = Turn::codex(v, root, self.turn.take());
        if !self.attached
            && method == Some("thread/status/changed")
            && params["status"]["type"] == "active"
        {
            send.push(json!({"method":"thread/resume","id":3,"params":{"threadId":root.id,"excludeTurns":true}}));
            self.attached = true;
        }
        Ok(send)
    }
}

//! Disposable loopback peer for benches/handoff.py. No external service or login.
use serde_json::{Value, json};
use std::net::TcpListener;
use std::{env, fs};
use tungstenite::{
    Message,
    handshake::server::{Request, Response},
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    assert_eq!(
        &args[..6],
        [
            "app-server",
            "--listen",
            "ws://127.0.0.1:0",
            "--ws-auth",
            "capability-token",
            "--ws-token-file"
        ]
    );
    let key = fs::read_to_string(&args[6]).unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    eprintln!("listening on: ws://{}", server.local_addr().unwrap());
    let stream = server.accept().unwrap().0;
    let mut ws = tungstenite::accept_hdr(stream, |req: &Request, res: Response| {
        assert!(req.headers()["authorization"] == format!("Bearer {key}"));
        Ok(res)
    })
    .unwrap();
    let id = "f8205189-1330-44bb-b5b8-d37de79300ea";
    let fork = "9cbd0991-95df-4ace-a544-44981be5070e";
    let cwd = env::current_dir().unwrap();
    let home = std::path::PathBuf::from(env::var_os("HOME").unwrap());
    let path = home.join(".codex/sessions").join(format!("log-{id}.jsonl"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "").unwrap();
    let root = json!({"id":id,"cwd":cwd,"path":path});
    let target = env::var_os("CODEX_HOME").is_some();
    while let Ok(msg) = ws.read() {
        let value: Value = serde_json::from_slice(&msg.into_data()).unwrap();
        let mut send = |data: Value| ws.send(Message::text(data.to_string())).unwrap();
        match value["method"].as_str().unwrap() {
            "initialize" => send(json!({"id":1,"result":{}})),
            "initialized" if target => (),
            "initialized" => {
                send(json!({"method":"thread/started","params":{"thread":root}}));
                send(
                    json!({"method":"thread/started","params":{"thread":{"id":"child","parentThreadId":id,"cwd":cwd,"path":path}}}),
                );
                send(
                    json!({"method":"thread/status/changed","params":{"threadId":id,"status":{"type":"active"}}}),
                );
            }
            "thread/resume" => {
                assert_eq!(value["params"], json!({"threadId":id,"excludeTurns":true}));
                send(json!({"id":3,"result":{}}));
                send(json!({"method":"turn/started","params":{"threadId":id,"turn":{"id":"a"}}}));
                send(
                    json!({"method":"turn/completed","params":{"threadId":id,"turn":{"id":"a","status":"completed"}}}),
                );
            }
            "thread/fork" => {
                assert_eq!(
                    value["params"],
                    json!({"threadId":id,"path":path,"cwd":cwd,"excludeTurns":true})
                );
                let case = env::var("TEST_CASE").unwrap();
                if case == "fork-cancel" {
                    let folder = env::var("QUOTAKITE_SESSION").unwrap();
                    fs::write(home.join("preparing"), folder).unwrap();
                    while !home.join("proceed").exists() {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
                let parent = if case == "fork-rejected" { "other" } else { id };
                send(
                    json!({"id":2,"result":{"thread":{"forkedFromId":parent,"id":fork,"cwd":cwd,"path":path}}}),
                );
            }
            _ => panic!("Unexpected client request"),
        }
    }
}

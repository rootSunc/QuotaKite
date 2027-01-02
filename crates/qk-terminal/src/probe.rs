//! P0 launcher experiment. Only runs its own fixture child, never a signed-in CLI.
use notify::{RecursiveMode, Watcher};
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;

enum Event {
    Changed,
    Failed(notify::Error),
    Exit(io::Result<std::process::ExitStatus>),
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args_os().nth(1).ok_or("Usage: qk-terminal DIR")?;
    if dir == "--fixture" {
        io::stdin().read_line(&mut String::new())?;
        return Ok(());
    }
    let dir = PathBuf::from(dir).canonicalize()?;
    let turn = dir.join("turn");
    let (tx, rx) = mpsc::sync_channel(1);
    let events = tx.clone();
    let mut watcher = notify::recommended_watcher(move |result| {
        // A pending event already covers a burst. Read the latest state on receipt.
        match result {
            Ok(_) => {
                let _ = events.try_send(Event::Changed);
            }
            Err(err) => {
                let _ = events.send(Event::Failed(err));
            }
        }
    })?;
    watcher.watch(&dir, RecursiveMode::NonRecursive)?;
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--fixture")
        .stdin(Stdio::inherit())
        .stdout(Stdio::null())
        .spawn()?;
    thread::spawn(move || {
        let _ = tx.send(Event::Exit(child.wait()));
    });

    // Reconcile once after subscribing, then block until a write or child exit.
    let mut previous = None;
    let mut checks = 0;
    println!("ready");
    loop {
        checks += 1;
        if let Ok(value) = std::fs::read_to_string(&turn)
            && let Ok(id) = value.trim().parse::<u64>()
            && previous != Some(id)
        {
            println!("turn {id} {checks}");
            previous = Some(id);
            checks = 0;
        }
        io::stdout().flush()?;
        match rx.recv()? {
            Event::Changed => {}
            Event::Failed(err) => return Err(err.into()),
            Event::Exit(status) => {
                if !status?.success() {
                    return Err("Fixture failed".into());
                }
                break;
            }
        }
    }
    Ok(())
}

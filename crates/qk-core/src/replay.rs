use chrono::{Local, NaiveDate};
use qk_core::tokens::{Scanner, Source, Stats, parse};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("Usage: qk-replay ROOT [--bench]")?);
    if !root.is_dir() {
        return Err("Missing replay directory".into());
    }
    let mut stats = Stats::default();
    if args.next().is_none_or(|arg| arg != "--bench") {
        let mut scanner = Scanner::new(Local::now().date_naive());
        let start = Instant::now();
        scanner.scan(&root, &mut stats)?;
        eprintln!("{} files, {:.2?}", stats.file_count(), start.elapsed());
        let totals: std::collections::BTreeMap<_, _> = stats
            .days
            .iter()
            .map(|(day, [claude, codex])| {
                (day, serde_json::json!({"claude": claude, "codex": codex}))
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&totals)?);
        return Ok(());
    }

    // Only the benchmark protocol uses a fixed date and disposable checkpoints.
    let mut scanner = Scanner::new(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
    let dir = tempfile::tempdir()?;
    let checkpoint = dir.path().join("stats.json");
    let claude = std::fs::read(root.join("claude.sample"))?;
    let codex = std::fs::read(root.join("codex.sample"))?;
    for line in io::stdin().lines() {
        let command = line?;
        if command == "fresh" {
            stats = Stats::default();
        }
        let start = Instant::now();
        match command.as_str() {
            "parse" => {
                let mut sum = 0;
                for _ in 0..10_000 {
                    for (source, bytes) in [(Source::Claude, &claude), (Source::Codex, &codex)] {
                        let t = parse(source, std::hint::black_box(bytes))
                            .ok_or("Malformed sample")?
                            .tokens;
                        sum += t.new + t.cached;
                    }
                }
                assert_eq!(sum, 6_230_000);
            }
            "fresh" | "all" => scanner.scan(&root, &mut stats)?,
            "one" => {
                scanner.scan_path(root.join("claude/0/0.jsonl"), Source::Claude, &mut stats)?
            }
            "save" => {
                let mut file = tempfile::NamedTempFile::new_in(dir.path())?;
                file.write_all(&serde_json::to_vec(&stats)?)?;
                file.persist(&checkpoint)?;
            }
            "load" => stats = serde_json::from_slice(&std::fs::read(&checkpoint)?)?,
            _ => return Err("Unknown command".into()),
        }
        let ns = start.elapsed().as_nanos();
        println!(
            "{} {} {}",
            ns,
            stats.file_count(),
            serde_json::to_string(&stats.days)?
        );
        io::stdout().flush()?;
    }
    Ok(())
}

use chrono::{Local, NaiveDate};
use qk_core::model::{Platform, Provider};
use qk_core::store::Store;
use qk_core::tokens::{Scanner, Source, Stats, parse};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Instant;

fn replay_values(
    day: &std::collections::BTreeMap<Provider, qk_core::tokens::Tokens>,
) -> [serde_json::Value; 2] {
    [Provider::Claude, Provider::Codex].map(|p| {
        let t = day.get(&p).copied().unwrap_or_default();
        serde_json::json!({"new":t.new,"cached":t.cached})
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("Usage: qk-replay ROOT [--bench]")?);
    if !root.is_dir() {
        return Err("Missing replay directory".into());
    }
    if args.next().is_none_or(|arg| arg != "--bench") {
        let mut stats = Stats::default();
        let mut scanner = Scanner::new(Local::now().date_naive());
        let start = Instant::now();
        scanner.scan(&root, &mut stats)?;
        eprintln!("{} files, {:.2?}", stats.file_count(), start.elapsed());
        let totals: std::collections::BTreeMap<_, _> = stats
            .days
            .iter()
            .map(|(day, values)| {
                let [claude, codex] = replay_values(values);
                (day, serde_json::json!({"claude": claude, "codex": codex}))
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&totals)?);
        return Ok(());
    }

    // Only the benchmark protocol uses a fixed date and disposable checkpoints.
    let mut scanner = Scanner::new(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
    let dir = tempfile::tempdir()?;
    let store = Store::resolve(dir.path(), Platform::NATIVE)?;
    let mut profile = store.writer()?;
    let claude = std::fs::read(root.join("claude.sample"))?;
    let codex = std::fs::read(root.join("codex.sample"))?;
    for line in io::stdin().lines() {
        let command = line?;
        if command == "fresh" {
            profile.history = Stats::default();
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
            "fresh" | "all" => scanner.scan(&root, &mut profile.history)?,
            "one" => scanner.scan_path(
                root.join("claude/0/0.jsonl"),
                Source::Claude,
                &mut profile.history,
            )?,
            "save" => profile.save_history()?,
            "load" => profile.history = store.history()?,
            _ => return Err("Unknown command".into()),
        }
        let ns = start.elapsed().as_nanos();
        println!(
            "{} {} {}",
            ns,
            profile.history.file_count(),
            serde_json::to_string(
                &profile
                    .history
                    .days
                    .iter()
                    .map(|(day, counts)| (day, replay_values(counts)))
                    .collect::<std::collections::BTreeMap<_, _>>()
            )?
        );
        io::stdout().flush()?;
    }
    Ok(())
}

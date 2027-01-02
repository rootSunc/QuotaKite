use chrono::{Days, Local, NaiveDate, Utc};
use qk_core::model::{Platform, Provider, Time};
use qk_core::store::Store;
use qk_core::tokens::{
    LogRoots, Scanner, Source, Stats, TokenEngine, TokenFeeds, Tokens, UsageRequest, parse,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

struct Recording<'a>(Option<&'a Path>);

impl Recording<'_> {
    fn load(&self, folder: &str, file: &str) -> io::Result<Vec<u8>> {
        let path = self.0.ok_or(io::ErrorKind::Unsupported)?.join(folder);
        let source = path.join(file);
        if path.is_symlink() || source.is_symlink() || !source.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut bytes = vec![];
        std::fs::File::open(source)?
            .take((8 << 20) + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 8 << 20 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
}

impl TokenFeeds for Recording<'_> {
    fn summaries(&mut self) -> io::Result<Option<Vec<u8>>> {
        match self.load("gemini", "summaries.json") {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Unsupported | io::ErrorKind::NotFound
                ) =>
            {
                Ok(None)
            }
            result => result.map(Some),
        }
    }
    fn generations(&mut self, id: &str) -> io::Result<Vec<u8>> {
        self.load("gemini", &format!("{id}.json"))
    }
    fn usage(&mut self, req: &UsageRequest) -> io::Result<Vec<u8>> {
        match self.load("cursor", &format!("{}.json", req.page)) {
            Err(e) if req.page == 1 && e.kind() == io::ErrorKind::NotFound => {
                Err(io::ErrorKind::Unsupported.into())
            }
            result => result,
        }
    }
}

fn counts(t: Tokens) -> serde_json::Value {
    serde_json::json!({"new":t.new,"cached":t.cached})
}

fn replay(root: &Path, now: Time, base: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let (roots, mut stats, mut feeds) = if let Some(base) = base {
        let store = Store::resolve(&base, Platform::NATIVE)?;
        if !store.settings()?.counts_tokens {
            println!("{{}}");
            return Ok(());
        }
        (
            LogRoots::profile(root, &store)?,
            store.history()?,
            Recording(None),
        )
    } else {
        (
            LogRoots::replay(root),
            Stats::default(),
            Recording(Some(root)),
        )
    };
    let mut engine = TokenEngine::new(Platform::NATIVE, now);
    let start = Instant::now();
    let result = engine.refresh(now, &roots, &mut stats, &mut feeds, || false, |_| Ok(()))?;
    if let Some(error) = result.gemini_error.or(result.official_error) {
        return Err(io::Error::from(error).into());
    }
    eprintln!("{} files, {:.2?}", stats.file_count(), start.elapsed());
    let oldest = now.with_timezone(&Local).date_naive() - Days::new(29);
    let days: BTreeSet<_> = stats
        .days
        .keys()
        .chain(stats.official.keys())
        .filter(|d| **d >= oldest)
        .collect();
    let mut totals = BTreeMap::new();
    for day in days {
        let mut values = stats.daily(*day);
        // Keep the original two output keys even on days with only one source.
        values.entry(Provider::Claude).or_default();
        values.entry(Provider::Codex).or_default();
        let data = values
            .into_iter()
            .map(|(p, t)| (p.id(Platform::Mac), counts(t)))
            .collect::<BTreeMap<_, _>>();
        totals.insert(day, data);
    }
    println!("{}", serde_json::to_string_pretty(&totals)?);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or("Usage: qk-replay ROOT [--at RFC3339] [--data-root DIR]")?,
    );
    if !root.is_dir() {
        return Err("Missing replay directory".into());
    }
    let mut now = Utc::now();
    let mut base = None;
    while let Some(arg) = args.next() {
        if arg == "--bench" {
            return bench(root, args.next().is_some_and(|a| a == "--mixed"));
        }
        if arg == "--at" {
            now = args
                .next()
                .ok_or("Missing timestamp")?
                .to_string_lossy()
                .parse()?;
        } else if arg == "--data-root" {
            base = Some(PathBuf::from(args.next().ok_or("Missing data root")?));
        } else {
            return Err("Unknown option".into());
        }
    }
    replay(&root, now, base)
}

fn bench(root: PathBuf, mixed: bool) -> Result<(), Box<dyn std::error::Error>> {
    let providers = &[
        Provider::Claude,
        Provider::Codex,
        Provider::Kimi,
        Provider::WorkBuddy,
        Provider::Cursor,
    ][..if mixed { 5 } else { 2 }];
    // Only the benchmark protocol uses a fixed date and disposable checkpoints.
    let mut scanner = Scanner::new(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
    let roots = LogRoots::replay(&root);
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
            "one" => {
                scanner.scan_changed(
                    &roots,
                    &root.join("claude/0/0.jsonl"),
                    &mut profile.history,
                    &mut || false,
                )?;
            }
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
                    .map(|(day, values)| {
                        let data = providers
                            .iter()
                            .map(|p| counts(values.get(p).copied().unwrap_or_default()))
                            .collect::<Vec<_>>();
                        (day, data)
                    })
                    .collect::<BTreeMap<_, _>>()
            )?
        );
        io::stdout().flush()?;
    }
    Ok(())
}

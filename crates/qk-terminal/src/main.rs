mod probe;
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|s| s == "--quota-hook") {
        let _ = qk_terminal::live::hook(args.get(1).and_then(|s| s.to_str()));
        return;
    }
    if matches!(args.as_slice(),[arg] if arg=="--fixture" || std::path::Path::new(arg).is_dir()) {
        if probe::run().is_err() {
            std::process::exit(1)
        }
        return;
    }
    std::process::exit(qk_terminal::run(&args));
}

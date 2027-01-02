#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod probe;
#[cfg(target_os = "macos")]
mod render;

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    app::run()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("qk-macos requires macOS");
    std::process::exit(1);
}

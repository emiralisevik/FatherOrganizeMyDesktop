//! FOMD entry point. GUI by default; a few read-only command-line switches for
//! diagnostics and benchmarking:
//!
//!   fomd.exe --scan      classify the current desktop, write a report, change nothing
//!   fomd.exe --bench     benchmark model loading and inference
//!   fomd.exe --recover   run crash recovery and exit
//!   fomd.exe --version

#[cfg(windows)]
fn main() {
    std::process::exit(fomd::ui::app_main(std::env::args().collect()));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("FOMD is a Windows application.");
    std::process::exit(1);
}

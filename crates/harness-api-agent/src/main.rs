//! `harness-api-agent` binary (dev, gates and benchmarks); the product runs the same code as
//! `harness-slint --api-agent` (§9.9).

fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("run") => harness_api_agent::run_task(args),
        Some("--version") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            std::process::ExitCode::SUCCESS
        }
        _ => harness_api_agent::run(),
    }
}

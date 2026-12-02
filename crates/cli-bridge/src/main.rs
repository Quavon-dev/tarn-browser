#![forbid(unsafe_code)]

mod bridge;
#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod platform;

fn main() -> std::process::ExitCode {
    bridge::main()
}

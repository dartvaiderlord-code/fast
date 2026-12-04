#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod adblock;
#[cfg(any(windows, test))]
mod browser;
#[cfg(any(windows, test))]
mod storage;

#[cfg(windows)]
mod desktop;

#[cfg(windows)]
fn main() {
    if let Err(error) = desktop::run() {
        desktop::show_fatal_error(&error.to_string());
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Rusty Desktop is available on Windows.");
}

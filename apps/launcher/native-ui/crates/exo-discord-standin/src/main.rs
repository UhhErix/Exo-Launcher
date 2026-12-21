#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod standin;

#[cfg(windows)]
fn main() {
    standin::run();
}

#[cfg(not(windows))]
fn main() {}

pub mod fetch;
pub mod launcher;
pub mod payload;
#[cfg(windows)]
mod processes;
pub mod sha256;
pub mod shell_reg;
pub mod swap;
pub mod ui_d2d;

use std::fmt;

#[derive(Debug)]
pub enum InstallError {
    Io(std::io::Error),
    Delta(exo_delta::DeltaError),
    Win32(String),
    InvalidArg(String),
    SafetyRefusal(String),
    Network(String),
    Health(String),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for InstallError {}

impl From<std::io::Error> for InstallError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<exo_delta::DeltaError> for InstallError {
    fn from(e: exo_delta::DeltaError) -> Self {
        Self::Delta(e)
    }
}

pub fn version_label(version: &str) -> String {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(rest) = trimmed
        .strip_prefix("Beta ")
        .or_else(|| trimmed.strip_prefix("beta "))
    {
        let clean = rest.trim_start().trim_start_matches(['v', 'V']);
        let core = clean.split_once('+').map_or(clean, |(c, _)| c);
        return format!("Beta {core}");
    }
    let shown = trimmed.trim_start_matches(['v', 'V']);
    let shown = shown.split_once('+').map_or(shown, |(c, _)| c);
    let core = shown.split('-').next().unwrap_or(shown);
    let mut parts = core.split('.').map(|part| part.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(0), Some(minor)) if minor > 0 || parts.next().flatten().unwrap_or(0) > 0 => {
            format!("Beta {shown}")
        }
        _ => shown.to_string(),
    }
}

#[cfg(windows)]
pub use processes::advertise_install_lock_protocol;

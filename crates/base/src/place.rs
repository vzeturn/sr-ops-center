//! Where the data lies, and where the programs write what went wrong when nobody sees their screen.

use crate::Result;
use std::path::{Path, PathBuf};

/// SR_OPS_DATA, or what the installer wrote beside the programs, or "data" in the present folder.
pub fn folder() -> PathBuf {
    let beside = || said(&std::fs::read_to_string(std::env::current_exe().ok()?.with_file_name("data-folder.txt")).ok()?);
    std::env::var_os("SR_OPS_DATA").map(PathBuf::from).or_else(beside).unwrap_or_else(|| "data".into())
}

fn said(text: &str) -> Option<PathBuf> {
    let line = text.trim_start_matches('\u{feff}').lines().next()?.trim();
    (!line.is_empty()).then(|| line.into())
}

/// More than this is put aside when a program starts; one old file is kept.
const LONGEST: u64 = 5 << 20;

/// From now on everything this program prints stands in `log/NAME.log` in the data folder.
pub fn log_to(folder: &Path, name: &str) -> Result<()> {
    turn(log(folder, name)?)
}

fn log(folder: &Path, name: &str) -> Result<std::fs::File> {
    let folder = folder.join("log");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{name}.log"));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LONGEST) {
        std::fs::rename(&path, folder.join(format!("{name}.old.log")))?;
    }
    Ok(std::fs::OpenOptions::new().create(true).append(true).open(path)?)
}

#[cfg(windows)]
fn turn(file: std::fs::File) -> Result<()> {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    // The file stays open as long as the program runs.
    let file = file.into_raw_handle();
    // SAFETY: the handle is open and nobody else closes it.
    if unsafe { SetStdHandle(STD_ERROR_HANDLE, file) == 0 || SetStdHandle(STD_OUTPUT_HANDLE, file) == 0 } {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

/// Other systems turn the output of a service themselves.
#[cfg(not(windows))]
fn turn(_: std::fs::File) -> Result<()> {
    Ok(())
}

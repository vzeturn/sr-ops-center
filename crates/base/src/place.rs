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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_the_first_line_of_the_file() {
        assert_eq!(said("\u{feff}D:\\Dữ liệu\\SR Ops \r\nmore"), Some("D:\\Dữ liệu\\SR Ops".into()));
        assert_eq!((said(""), said(" \r\nD:\\x")), (None, None));
    }

    #[test]
    fn a_log_that_is_too_long_is_put_aside() {
        let folder = std::env::temp_dir().join(format!("sr-ops-log-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("log")).unwrap();
        std::fs::write(folder.join("log/web.log"), vec![b'x'; LONGEST as usize + 1]).unwrap();
        // Without turning the output of this program, which is the one of all other tests too.
        log(&folder, "web").unwrap();
        let long = |n: &str| std::fs::metadata(folder.join("log").join(n)).unwrap().len();
        assert_eq!((long("web.log"), long("web.old.log")), (0, LONGEST + 1));
        std::fs::remove_dir_all(folder).unwrap();
    }
}

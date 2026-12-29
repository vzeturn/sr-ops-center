//! The service as Windows knows it: it says that it runs, and ends when Windows asks.

use base::Result;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use tokio::sync::watch;
use windows_sys::Win32::{
    Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR},
    System::Services::{
        RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN,
        SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_STATUS, SERVICE_STOP_PENDING, SERVICE_STOPPED, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
        SetServiceStatus, StartServiceCtrlDispatcherW,
    },
};

/// The same name as in install.ps1.
const NAME: &str = "SROpsCenter";

pub type Work = fn(watch::Receiver<bool>) -> Result<()>;

static WORK: OnceLock<Work> = OnceLock::new();
static STOP: OnceLock<watch::Sender<bool>> = OnceLock::new();
/// The handle Windows knows the service by; it is never closed.
static HANDLE: OnceLock<usize> = OnceLock::new();

/// Hands this program over to Windows until the work has ended. Only Windows can start it this way.
pub fn serve(work: Work) -> Result<()> {
    let _ = WORK.set(work);
    let mut name = wide(NAME);
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(begin) },
        SERVICE_TABLE_ENTRYW { lpServiceName: null_mut(), lpServiceProc: None },
    ];
    // SAFETY: the table ends with an empty line, and the table and the name outlive the call.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

unsafe extern "system" fn begin(_: u32, _: *mut *mut u16) {
    let name = wide(NAME);
    let (tell, stop) = watch::channel(false);
    let _ = STOP.set(tell);
    // SAFETY: the name ends with a zero; the handler lives as long as the program.
    let handle = unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(asked), null()) };
    if handle.is_null() {
        eprintln!("service: {}", std::io::Error::last_os_error());
        return;
    }
    let _ = HANDLE.set(handle as usize);
    state(SERVICE_RUNNING, 0);
    let ended = WORK.get().map_or(Ok(()), |work| work(stop));
    if let Err(e) = &ended {
        eprintln!("service: {e:#}");
    }
    // Anything but 0 makes Windows start it again.
    state(SERVICE_STOPPED, u32::from(ended.is_err()));
}

unsafe extern "system" fn asked(what: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
    match what {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            state(SERVICE_STOP_PENDING, 0);
            if let Some(tell) = STOP.get() {
                let _ = tell.send(true);
            }
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

fn state(now: u32, code: u32) {
    let Some(handle) = HANDLE.get() else { return };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: now,
        dwControlsAccepted: if now == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
        dwWin32ExitCode: code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: if now == SERVICE_STOP_PENDING { 30_000 } else { 0 },
    };
    // SAFETY: the handle came from Windows for this service.
    if unsafe { SetServiceStatus(*handle as _, &status) } == 0 {
        eprintln!("service: {}", std::io::Error::last_os_error());
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

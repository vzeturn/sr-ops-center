//! Reads a channel of the Windows Event Log: EvtQuery from a bookmark, in small pages. Reading only.
//! https://learn.microsoft.com/en-us/windows/win32/wes/bookmarking-events

use crate::eventlog::{Batch, Fail};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, ERROR_EVT_CHANNEL_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, GetLastError},
    System::EventLog::{
        EVT_HANDLE, EvtClose, EvtCreateBookmark, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryForwardDirection, EvtRender, EvtRenderBookmark,
        EvtRenderEventXml, EvtSeek, EvtSeekRelativeToBookmark, EvtSeekStrict, EvtUpdateBookmark,
    },
};

const PAGE: usize = 50;
/// Milliseconds to wait for a page; longer for the first look, which goes through the whole log to the last hour.
const WAIT: u32 = 2000;
const FIRST_WAIT: u32 = 20_000;

struct Handle(EVT_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from the event log and is closed once.
        unsafe { EvtClose(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn fail() -> Fail {
    // SAFETY: reads the last error of this thread.
    match unsafe { GetLastError() } {
        ERROR_ACCESS_DENIED => Fail::Denied,
        ERROR_EVT_CHANNEL_NOT_FOUND => Fail::Missing,
        code => Fail::Other(code),
    }
}

/// The events that are asked for; `newer` is a span in milliseconds back from now.
fn wanted(newer: Option<i64>) -> String {
    let ids = [4625, 4740, 4720, 4728, 4732, 4756, 1102, 7045].map(|id| format!("EventID={id}")).join(" or ");
    let age = newer.map_or_else(String::new, |ms| format!(" and TimeCreated[timediff(@SystemTime) <= {ms}]"));
    format!("*[System[(({ids}) or (Provider[@Name='Vigil'] and Level=3)){age}]]")
}

pub fn read(channel: &str, bookmark: Option<&str>, since: i64, most: usize) -> Result<Batch, Fail> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    // The age counts only while there is no bookmark to go on from.
    let newer = bookmark.is_none().then(|| (now - since).max(0));
    ask(channel, &wanted(newer), bookmark, most)
}

fn open(channel: &str, query: &str) -> Result<Handle, Fail> {
    let (path, query) = (wide(channel), wide(query));
    // SAFETY: both texts end in zero and live through the call.
    let found = unsafe { EvtQuery(0, path.as_ptr(), query.as_ptr(), EvtQueryChannelPath | EvtQueryForwardDirection) };
    if found == 0 { Err(fail()) } else { Ok(Handle(found)) }
}

fn render(of: EVT_HANDLE, flags: u32) -> Result<String, Fail> {
    let (mut used, mut count) = (0u32, 0u32);
    let mut buffer: Vec<u16> = vec![0; 4096];
    loop {
        let size = (buffer.len() * 2) as u32;
        // SAFETY: the buffer has `size` bytes, and the call writes no more than that.
        let ok = unsafe { EvtRender(0, of, flags, size, buffer.as_mut_ptr().cast(), &mut used, &mut count) };
        if ok != 0 {
            let text = &buffer[..(used as usize / 2).min(buffer.len())];
            return Ok(String::from_utf16_lossy(text).trim_end_matches('\0').to_string());
        }
        // SAFETY: reads the last error of this thread.
        if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || used <= size {
            return Err(fail());
        }
        buffer.resize(used as usize / 2 + 1, 0);
    }
}

/// Up to `most` events of a query after the bookmark. A bookmark whose event is gone (the log was cleared or has rolled
/// over) is forgotten, and reading starts with the oldest.
fn ask(channel: &str, query: &str, bookmark: Option<&str>, most: usize) -> Result<Batch, Fail> {
    let mut found = open(channel, query)?;
    // The bookmarked event itself is sought, as it surely is there, and then passed over.
    let mut skip = 0;
    if let Some(xml) = bookmark {
        let xml = wide(xml);
        // SAFETY: the text ends in zero; the handles are open.
        let at = unsafe { EvtCreateBookmark(xml.as_ptr()) };
        if at != 0 {
            let at = Handle(at);
            // SAFETY: as above.
            if unsafe { EvtSeek(found.0, 0, at.0, 0, EvtSeekRelativeToBookmark | EvtSeekStrict) } != 0 {
                skip = 1;
            } else {
                found = open(channel, query)?;
            }
        }
    }
    // SAFETY: a null text makes an empty bookmark.
    let mark = unsafe { EvtCreateBookmark(null()) };
    if mark == 0 {
        return Err(fail());
    }
    let mark = Handle(mark);
    let wait = if bookmark.is_some() { WAIT } else { FIRST_WAIT };
    let mut events = Vec::new();
    let mut marked = false;
    while events.len() < most {
        let mut page: [EVT_HANDLE; PAGE] = [0; PAGE];
        let ask = (most - events.len() + skip).min(PAGE);
        let mut got = 0u32;
        // SAFETY: the page has room for `ask` handles.
        if unsafe { EvtNext(found.0, ask as u32, page.as_mut_ptr(), wait, 0, &mut got) } == 0 {
            // SAFETY: reads the last error of this thread.
            if unsafe { GetLastError() } == ERROR_NO_MORE_ITEMS || !events.is_empty() {
                break;
            }
            return Err(fail());
        }
        let page: Vec<Handle> = page.iter().take(got as usize).map(|&h| Handle(h)).collect();
        for event in &page {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            // SAFETY: both handles are open.
            marked |= unsafe { EvtUpdateBookmark(mark.0, event.0) } != 0;
            // One event that cannot be rendered is passed over, not asked for again for ever.
            if let Ok(xml) = render(event.0, EvtRenderEventXml) {
                events.push(xml);
            }
        }
        if got == 0 {
            break;
        }
    }
    let bookmark = if marked { Some(render(mark.0, EvtRenderBookmark)?) } else { None };
    Ok(Batch { events, bookmark })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes one event with `eventcreate` (needs rights of an administrator) and reads it back, then nothing more after
    /// its bookmark.
    #[test]
    fn an_event_written_by_eventcreate_is_read_once() {
        let mark = format!("srops-test-{}", std::process::id());
        let written = std::process::Command::new("eventcreate")
            .args(["/L", "APPLICATION", "/SO", "SrOpsTest", "/T", "WARNING", "/ID", "100", "/D", &mark])
            .output()
            .expect("eventcreate");
        assert!(written.status.success(), "eventcreate: {}", String::from_utf8_lossy(&written.stderr));
        let query = "*[System[Provider[@Name='SrOpsTest']]]";
        let (mut bookmark, mut seen) = (None, false);
        loop {
            let batch = ask("Application", query, bookmark.as_deref(), 20).unwrap();
            seen |= batch.events.iter().any(|x| x.contains(&mark) && x.contains("Application"));
            let Some(next) = batch.bookmark else { break };
            bookmark = Some(next);
        }
        assert!(seen);
        assert!(ask("Application", query, bookmark.as_deref(), 20).unwrap().events.is_empty());
        assert_eq!(read("SrOps-No-Such-Channel", None, 0, 1).err(), Some(Fail::Missing));
    }
}

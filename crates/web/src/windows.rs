//! Asks Windows who somebody is and whether a name exists.

use base::{
    Result, bail,
    user::{Account, Directory, Person},
};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_NONE_MAPPED, GetLastError, HANDLE, LocalFree},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, LookupAccountNameW, LookupAccountSidW, PSID, SID_NAME_USE, SidTypeAlias, SidTypeGroup,
        SidTypeUser, SidTypeWellKnownGroup, TOKEN_GROUPS, TOKEN_USER, TokenGroups, TokenUser,
    },
    System::SystemServices::{SE_GROUP_ENABLED, SE_GROUP_USE_FOR_DENY_ONLY},
};

pub struct Windows;

/// IIS has put a handle to the token of the user into this process; this process must close it.
struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to this process and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

impl Token {
    fn take(hex: &str) -> Result<Token> {
        let number = usize::from_str_radix(hex.trim_start_matches("0x"), 16)?;
        if number == 0 {
            bail!("no token");
        }
        Ok(Token(number as HANDLE))
    }
}

impl Directory for Windows {
    fn person(&self, token: &str) -> Result<Person> {
        let token = Token::take(token)?;
        let user = information(&token, TokenUser)?;
        let groups = information(&token, TokenGroups)?;
        // SAFETY: Windows filled the aligned buffers with these structures; the SIDs point into them and live as long as they do.
        unsafe {
            let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let all = groups.as_ptr().cast::<TOKEN_GROUPS>();
            let list =
                std::slice::from_raw_parts((&raw const (*all).Groups).cast::<windows_sys::Win32::Security::SID_AND_ATTRIBUTES>(), (*all).GroupCount as usize);
            // A group that only denies gives no role.
            let counts = |a: u32| a & SE_GROUP_ENABLED as u32 != 0 && a & SE_GROUP_USE_FOR_DENY_ONLY as u32 == 0;
            let groups = list.iter().filter(|g| counts(g.Attributes)).map(|g| text_of(g.Sid)).collect::<Result<_>>()?;
            Ok(Person { name: name_of(sid).unwrap_or(text_of(sid)?), sid: text_of(sid)?, groups })
        }
    }

    fn close(&self, token: &str) -> Result<()> {
        Token::take(token).map(drop)
    }

    fn find(&self, name: &str) -> Result<Option<Account>> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let (mut sid, mut size) = ([0u64; 16], 128u32);
        let (mut domain, mut length, mut kind): ([u16; 256], u32, SID_NAME_USE) = ([0; 256], 256, 0);
        // SAFETY: the buffers are as large as said, and the name ends with a zero.
        let done =
            unsafe { LookupAccountNameW(std::ptr::null(), wide.as_ptr(), sid.as_mut_ptr().cast(), &mut size, domain.as_mut_ptr(), &mut length, &mut kind) };
        if done == 0 {
            // SAFETY: asks only for the error of the call before.
            return if unsafe { GetLastError() } == ERROR_NONE_MAPPED { Ok(None) } else { Err(std::io::Error::last_os_error().into()) };
        }
        #[allow(non_upper_case_globals)]
        let group = match kind {
            SidTypeUser => false,
            SidTypeGroup | SidTypeAlias | SidTypeWellKnownGroup => true,
            _ => return Ok(None),
        };
        let sid: PSID = sid.as_mut_ptr().cast();
        Ok(Some(Account { sid: text_of(sid)?, name: name_of(sid)?, group }))
    }
}

fn information(token: &Token, class: i32) -> Result<Vec<u64>> {
    let mut size = 0;
    // SAFETY: the first call only asks for the size; the second one gets a buffer of that size, aligned for pointers.
    unsafe {
        GetTokenInformation(token.0, class, null_mut(), 0, &mut size);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        if buffer.is_empty() || GetTokenInformation(token.0, class, buffer.as_mut_ptr().cast(), size, &mut size) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(buffer)
    }
}

/// "S-1-5-…"
fn text_of(sid: PSID) -> Result<String> {
    let mut text: *mut u16 = null_mut();
    // SAFETY: Windows allocates the text and ends it with a zero; it is freed here.
    unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let length = (0..).take_while(|i| *text.add(*i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(out)
    }
}

/// "DOMAIN\name"
fn name_of(sid: PSID) -> Result<String> {
    let (mut name, mut domain) = ([0u16; 256], [0u16; 256]);
    let (mut a, mut b, mut kind) = (256u32, 256u32, 0i32);
    // SAFETY: the buffers are as large as said.
    let done = unsafe { LookupAccountSidW(std::ptr::null(), sid, name.as_mut_ptr(), &mut a, domain.as_mut_ptr(), &mut b, &mut kind) };
    if done == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let (name, domain) = (String::from_utf16_lossy(&name[..a as usize]), String::from_utf16_lossy(&domain[..b as usize]));
    Ok(if domain.is_empty() { name } else { format!("{domain}\\{name}") })
}

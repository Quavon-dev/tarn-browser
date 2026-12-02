//! Containment and file trust on Windows for `tarn-cli-bridge` (threat model S17).

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::ptr::{NonNull, null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, GetTokenInformation, INHERIT_ONLY_ACE, OWNER_SECURITY_INFORMATION, PSID,
    TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// A job whose processes, and every process they start, end when it is killed or dropped.
pub struct Job(HANDLE);

impl Job {
    pub fn new() -> io::Result<Job> {
        // SAFETY: null attributes and name create an unnamed job with default security.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Job(handle);
        // SAFETY: all-zero is a valid JOBOBJECT_EXTENDED_LIMIT_INFORMATION (integers only).
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        // SAFETY: `info` is the structure this class names and `size` is its size.
        if unsafe { SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const info).cast(), size) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Processes `child` starts from now on join the job too, and none may leave it.
    pub fn assign(&self, child: &Child) -> io::Result<()> {
        // SAFETY: the job's handle is open until drop and `child` keeps its process handle open.
        if unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn kill(&self) {
        // SAFETY: the job's handle is open until drop.
        unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle is closed once, here; KILL_ON_JOB_CLOSE then ends what is left.
        unsafe { CloseHandle(self.0) };
    }
}

/// SYSTEM, Administrators and TrustedInstaller: they can change any file on the machine anyway.
const MACHINE: &[&str] = &["S-1-5-18", "S-1-5-32-544", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"];

const WRITE_DATA: u32 = 0x2;
const APPEND_DATA: u32 = 0x4;
const DELETE_CHILD: u32 = 0x40;
const DELETE: u32 = 0x1_0000;
const WRITE_DAC: u32 = 0x4_0000;
const WRITE_OWNER: u32 = 0x8_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
/// Rights that let an account replace the program, plant a file (a DLL) beside it or rename a
/// folder above it. Adding entries to a higher folder changes nothing on the program's path.
const PROGRAM: u32 = WRITE_DATA | APPEND_DATA | DELETE | WRITE_DAC | WRITE_OWNER | GENERIC_ALL | GENERIC_WRITE;
const PARENT: u32 = PROGRAM | DELETE_CHILD;
const ANCESTOR: u32 = DELETE_CHILD | DELETE | WRITE_DAC | WRITE_OWNER | GENERIC_ALL;

/// The first of `program` (a canonical path) and the folders above it that an account other than
/// the user and the machine's administrators may change, or own; `None` when there is none.
pub fn changeable_by_others(program: &Path) -> io::Result<Option<PathBuf>> {
    let me = current_user()?;
    for (depth, path) in program.ancestors().enumerate() {
        let rights = match depth {
            0 => PROGRAM,
            1 => PARENT,
            _ => ANCESTOR,
        };
        if others_may(path, &me, rights)? {
            return Ok(Some(path.to_path_buf()));
        }
    }
    Ok(None)
}

fn trusted(sid: &str, me: &str) -> bool {
    sid == me || MACHINE.contains(&sid)
}

/// Frees memory the system allocated with `LocalAlloc`.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from the system's LocalAlloc and is freed once, here.
            unsafe { LocalFree(self.0) };
        }
    }
}

fn others_may(path: &Path, me: &str, rights: u32) -> io::Result<bool> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut owner, mut dacl, mut descriptor): (PSID, *mut ACL, *mut c_void) = (null_mut(), null_mut(), null_mut());
    // SAFETY: `wide` is a NUL-terminated path; owner and DACL point into `descriptor`, freed by `_held`.
    let err = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &raw mut owner,
            null_mut(),
            &raw mut dacl,
            null_mut(),
            &raw mut descriptor,
        )
    };
    if err != 0 {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    let _held = Local(descriptor);
    let Some(dacl) = NonNull::new(dacl) else { return Ok(true) };
    if owner.is_null() || !trusted(&sid_string(owner)?, me) {
        return Ok(true);
    }
    // SAFETY: a non-null DACL returned above is a valid ACL inside `descriptor`.
    let count = unsafe { dacl.as_ref().AceCount };
    for index in 0..u32::from(count) {
        let mut ace: *mut c_void = null_mut();
        // SAFETY: `index` is below the ACL's entry count.
        if unsafe { GetAce(dacl.as_ptr(), index, &raw mut ace) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let Some(ace) = NonNull::new(ace) else { return Err(io::Error::other("empty access entry")) };
        // SAFETY: every entry starts with an ACE_HEADER.
        let header = unsafe { *ace.cast::<ACE_HEADER>().as_ptr() };
        if u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0 {
            continue;
        }
        match header.AceType {
            // Deny entries only take rights away.
            1 | 6 | 10 | 12 => continue,
            0 | 9 => {}
            _ => return Ok(true),
        }
        // SAFETY: allowed (0) and allowed-callback (9) entries have the ACCESS_ALLOWED_ACE layout:
        // the mask, then the SID at `SidStart`, within the entry's size.
        let mask = unsafe { ace.cast::<ACCESS_ALLOWED_ACE>().as_ref().Mask };
        // SAFETY: as above; the offset stays inside the entry.
        let sid = unsafe { ace.cast::<u8>().as_ptr().add(std::mem::offset_of!(ACCESS_ALLOWED_ACE, SidStart)) };
        if mask & rights != 0 && !trusted(&sid_string(sid.cast())?, me) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn sid_string(sid: PSID) -> io::Result<String> {
    let mut text = null_mut();
    // SAFETY: `sid` points to a valid SID; the string the system allocates is freed by `_held`.
    if unsafe { ConvertSidToStringSidW(sid, &raw mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _held = Local(text.cast());
    // SAFETY: the string is NUL-terminated.
    let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
    // SAFETY: `len` UTF-16 units before the NUL are readable.
    Ok(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) }))
}

fn current_user() -> io::Result<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: the pseudo-handle of this process needs no closing; the token is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut len = 0u32;
    // SAFETY: a null buffer of size 0 only asks for the size needed.
    unsafe { GetTokenInformation(token, TokenUser, null_mut(), 0, &raw mut len) };
    let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buffer` holds at least `len` bytes, aligned for TOKEN_USER.
    let ok = unsafe { GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), len, &raw mut len) };
    // SAFETY: the token was opened above and is closed once.
    unsafe { CloseHandle(token) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetTokenInformation wrote a TOKEN_USER at the start of `buffer`.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    sid_string(user.User.Sid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_file_only_the_user_can_change_passes_and_one_others_can_change_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("cli.exe");
        std::fs::write(&program, b"x").unwrap();
        let program = program.canonicalize().unwrap();
        assert_eq!(changeable_by_others(&program).unwrap(), None);
        let granted = Command::new("icacls").arg(&program).args(["/grant", "*S-1-5-32-545:(M)"]).output().unwrap();
        assert!(granted.status.success(), "{granted:?}");
        assert_eq!(changeable_by_others(&program).unwrap(), Some(program.clone()));
    }

    #[test]
    fn a_job_ends_the_processes_it_holds() {
        let job = Job::new().unwrap();
        let mut child = Command::new("ping").args(["-n", "30", "127.0.0.1"]).spawn().unwrap();
        job.assign(&child).unwrap();
        job.kill();
        let status = child.wait().unwrap();
        assert!(!status.success());
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Containment and file trust on Windows for `tarn-cli-bridge` (threat model S17).

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr::{NonNull, null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, GetTokenInformation, INHERIT_ONLY_ACE, OWNER_SECURITY_INFORMATION, PSID,
    TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{CREATE_SUSPENDED, GetCurrentProcess, OpenProcessToken, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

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
    fn assign(&self, child: &Child) -> io::Result<()> {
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

/// Starts `command` suspended (with `flags`), puts it in a new job and only then lets it run, so
/// every process it starts is in the job too.
pub fn spawn_in_job(command: &mut Command, flags: u32) -> io::Result<(Child, Job)> {
    let job = Job::new()?;
    let mut child = command.creation_flags(flags | CREATE_SUSPENDED).spawn()?;
    if let Err(e) = job.assign(&child).and_then(|()| resume(&child)) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok((child, job))
}

/// Resumes the one thread a process created suspended has.
fn resume(child: &Child) -> io::Result<()> {
    // SAFETY: a thread snapshot of the system; the handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: all-zero is a valid THREADENTRY32 (integers only); its size is set before use.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    let mut result = Err(io::Error::other("the started process has no thread"));
    // SAFETY: `snapshot` is open and `entry` has its size set.
    let mut more = unsafe { Thread32First(snapshot, &raw mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == child.id() {
            // SAFETY: opens the thread just listed; a null handle is checked before use.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            result = if thread.is_null() {
                Err(io::Error::last_os_error())
            } else {
                // SAFETY: `thread` was opened above with the right to resume it and is closed once.
                let resumed = unsafe { ResumeThread(thread) };
                // SAFETY: as above.
                unsafe { CloseHandle(thread) };
                if resumed == u32::MAX { Err(io::Error::last_os_error()) } else { Ok(()) }
            };
            break;
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snapshot, &raw mut entry) } != 0;
    }
    // SAFETY: the snapshot was opened above and is closed once.
    unsafe { CloseHandle(snapshot) };
    result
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
        use std::io::{BufRead, Read};
        // `cmd` starts `ping`, which writes to the same pipe; the pipe closes only once both exit.
        let mut command = Command::new("cmd");
        command.args(["/c", "ping -n 30 127.0.0.1"]).stdout(std::process::Stdio::piped());
        let (mut child, job) = spawn_in_job(&mut command, 0).unwrap();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut line = Vec::new();
        while !line.windows(9).any(|w| w == b"127.0.0.1") {
            line.clear();
            assert!(out.read_until(b'\n', &mut line).unwrap() > 0, "ping did not start");
        }
        let killed = std::time::Instant::now();
        job.kill();
        assert!(!child.wait().unwrap().success());
        out.read_to_end(&mut Vec::new()).unwrap();
        assert!(killed.elapsed() < std::time::Duration::from_secs(10), "ping, started by the child, outlived the job");
    }
}

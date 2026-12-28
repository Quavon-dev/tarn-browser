// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! WebKit parses a rule list on the main thread, which stands still for as long. Tarn's filter
//! lists are therefore compiled in a short process of its own, which leaves them in WebKit's
//! store, where the browser looks them up.

use std::cell::Cell;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSRunLoop};

use crate::FilterLists;

const FLAG: &str = "--compile-rule-lists";
const LIMIT: Duration = Duration::from_secs(90);

/// Compiles `chunks` for `FilterLists::look_up`; false where that failed. Blocks until it is done.
pub fn compile_apart(group: &str, key: &str, chunks: &[String]) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    feed(Command::new(exe).args([FLAG, group, key]), chunks.join("\0"), LIMIT)
}

/// Runs `command` with `lists` as its input; whether it read them all and succeeded within `limit`.
fn feed(command: &mut Command, lists: String, limit: Duration) -> bool {
    let child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return false };
    let since = Instant::now();
    let stdin = child.stdin.take();
    let sent = std::thread::spawn(move || stdin.is_some_and(|mut stdin| stdin.write_all(lists.as_bytes()).is_ok()));
    while since.elapsed() < limit {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            ended => return ended.is_ok_and(|status| status.is_some_and(|s| s.success())) && sent.join().unwrap_or(false),
        }
    }
    child.kill().ok();
    child.wait().ok();
    false
}

/// In the process `compile_apart` starts, compiles and returns its exit code; `None` in every
/// other. Call before anything else on the main thread.
pub fn compiler_process() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [flag, group, key] = args.as_slice() else { return None };
    if flag != FLAG {
        return None;
    }
    let mut chunks = String::new();
    if std::io::stdin().read_to_string(&mut chunks).is_err() {
        return Some(1);
    }
    let done = Rc::new(Cell::new(None));
    let tell = done.clone();
    let chunks: Vec<String> = chunks.split('\0').map(str::to_owned).collect();
    let (own, k) = (group.clone(), key.clone());
    FilterLists::look_up(group, key, chunks.len(), move |found| match found {
        Ok(_) => tell.set(Some(true)),
        Err(_) => FilterLists::compile_beside(&own, &k, chunks, move |lists| tell.set(Some(lists.is_ok()))),
    });
    let since = Instant::now();
    while done.get().is_none() && since.elapsed() < LIMIT {
        // SAFETY: Foundation's own constant, which never changes.
        let mode = unsafe { NSDefaultRunLoopMode };
        NSRunLoop::currentRunLoop().runMode_beforeDate(mode, &NSDate::dateWithTimeIntervalSinceNow(0.1));
    }
    Some(i32::from(done.get() != Some(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_that_never_reads_its_lists_is_ended_at_the_limit() {
        let lists = || "x".repeat(1 << 20);
        let since = Instant::now();
        assert!(!feed(Command::new("/bin/sleep").arg("20"), lists(), Duration::from_millis(200)));
        assert!(since.elapsed() < Duration::from_secs(10));
        assert!(feed(Command::new("/bin/sh").args(["-c", "cat >/dev/null"]), lists(), LIMIT), "one that reads them is waited for");
    }

    #[test]
    fn a_process_that_compiles_nothing_counts_as_failed() {
        assert_eq!(super::compiler_process(), None);
        assert!(!super::compile_apart("ads", "key", &["[]".into()]), "the test runner knows no such flag");
    }
}

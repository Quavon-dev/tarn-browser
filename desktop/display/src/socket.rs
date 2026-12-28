// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;

/// The variable libwayland reads its connection from, and removes once it has it.
const SOCKET: &str = "WAYLAND_SOCKET";

/// Tarn's end of the socket pair whose other end GTK opens as its display. Call it first in `main`:
/// it starts the program again, as the same process, with GTK's end in the environment, since a
/// running program cannot hand GTK a connection. Nothing in the file system names the socket.
pub fn private_socket() -> io::Result<UnixStream> {
    let stdin = io::stdin();
    if std::env::var_os(SOCKET).is_some() && ours(&stdin) {
        let end = stdin.as_fd().try_clone_to_owned()?;
        rustix::stdio::dup2_stdin(std::fs::File::open("/dev/null")?)?;
        return Ok(end.into());
    }
    let (own, theirs) = UnixStream::pair()?;
    rustix::io::fcntl_setfd(&theirs, rustix::io::FdFlags::empty())?;
    let mut args = std::env::args_os();
    let mut again = std::process::Command::new(std::env::current_exe()?);
    if let Some(name) = args.next() {
        again.arg0(name);
    }
    Err(again.args(args).env(SOCKET, theirs.as_raw_fd().to_string()).stdin(OwnedFd::from(own)).exec())
}

/// Whether this very process made the socket, before it started again.
fn ours(end: impl AsFd) -> bool {
    rustix::net::sockopt::socket_peercred(end).is_ok_and(|peer| u32::try_from(peer.pid.as_raw_nonzero().get()) == Ok(std::process::id()))
}

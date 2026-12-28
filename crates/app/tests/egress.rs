// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell process opens no listening socket and, with filter-list updates off, no connection
//! of its own (PLAN rules 4 and 5). Pages load in WebKit's own processes, so even a loaded page
//! leaves the shell without sockets. Sockets are sampled every 500 ms.
//! It opens a window, so it runs only when asked: `cargo test -p app --test egress -- --ignored`.

mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

/// The app under test: today's, or the Rune shell, whose `desktop/Cargo.toml` runs these tests too.
const APP: &str = match (option_env!("CARGO_BIN_EXE_tarn"), option_env!("CARGO_BIN_EXE_tarn-desktop")) {
    (Some(app), _) | (_, Some(app)) => app,
    _ => panic!("no app to test"),
};

/// The process's internet sockets, one per line: as `lsof` lists them or, on Linux, as the kernel does.
#[cfg(target_os = "linux")]
fn shell_sockets(pid: u32) -> String {
    let open: Vec<String> = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .filter_map(|fd| Some(std::fs::read_link(fd.ok()?.path()).ok()?.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.to_owned()))
        .collect();
    assert!(!open.is_empty(), "the shell has no socket at all, not even to its window system");
    let mut found = String::new();
    for table in ["tcp", "tcp6", "udp", "udp6", "udplite", "udplite6", "raw", "raw6", "icmp", "icmp6"] {
        let Ok(rows) = std::fs::read_to_string(format!("/proc/{pid}/net/{table}")) else {
            assert!(!matches!(table, "tcp" | "udp"), "cannot read the {table} sockets");
            continue;
        };
        for row in rows.lines().skip(1).filter(|r| r.split_whitespace().nth(9).is_some_and(|inode| open.iter().any(|o| o == inode))) {
            found += &format!("{table} {row}\n");
        }
    }
    found
}

#[cfg(windows)]
fn shell_sockets(pid: u32) -> String {
    let own = ["127.0.0.1:0", "[::1]:0"].map(|at| (TcpListener::bind(at).unwrap(), std::net::UdpSocket::bind(at).unwrap()));
    let out = Command::new("netstat").arg("-ano").output().expect("netstat");
    assert!(out.status.success(), "netstat failed: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    let rows: Vec<Vec<&str>> =
        text.lines().map(|l| l.split_whitespace().collect()).filter(|r: &Vec<&str>| r.first().is_some_and(|p| ["TCP", "UDP"].contains(p))).collect();
    let of = |pid: u32| rows.iter().filter(move |r| r.last() == Some(&pid.to_string().as_str()));
    for (tcp, udp) in &own {
        for (kind, at) in [("TCP", tcp.local_addr().unwrap()), ("UDP", udp.local_addr().unwrap())] {
            assert!(of(std::process::id()).any(|r| r[..2] == [kind, at.to_string().as_str()]), "netstat does not list this test's own {kind} socket {at}");
        }
    }
    of(pid).map(|r| r.join(" ") + "\n").collect()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn shell_sockets(pid: u32) -> String {
    let out = Command::new("lsof").args(["-a", "-n", "-P", "-i", "-p", &pid.to_string()]).output().expect("lsof");
    assert!(out.stderr.is_empty(), "lsof failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
#[ignore = "opens a window"]
fn shell_has_no_sockets_while_a_page_loads() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/", server.local_addr().unwrap().port());
    let served = thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request);
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 13\r\n\r\n<p>egress</p>").unwrap();
    });
    let data = common::data_dir();
    store::Store::open(data.path()).unwrap().set_setting("filter_updates", "off").unwrap();
    let mut app = Command::new(APP).arg(&url).env("TARN_DATA_DIR", data.path()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let mut seen = String::new();
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(500));
        seen.push_str(&shell_sockets(app.id()));
        if served.is_finished() {
            break;
        }
    }
    thread::sleep(Duration::from_secs(2));
    seen.push_str(&shell_sockets(app.id()));
    let page_loaded = served.is_finished();
    let running = matches!(app.try_wait(), Ok(None));
    app.kill().ok();
    app.wait().ok();
    assert!(page_loaded, "WebKit never requested the test page");
    assert!(running, "the shell exited during the test");
    assert!(seen.is_empty(), "shell process opened sockets:\n{seen}");
}

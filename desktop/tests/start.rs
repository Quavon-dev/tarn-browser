use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn an_empty_data_dir_stops_the_start_and_writes_nothing() {
    let here = tempfile::tempdir().unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_tarn-desktop")).current_dir(here.path()).env("TARN_DATA_DIR", "").stderr(Stdio::piped()).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match app.try_wait().unwrap() {
            Some(status) => break Some(status),
            None if Instant::now() > until => break None,
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    app.kill().ok();
    let said = String::from_utf8(app.wait_with_output().unwrap().stderr).unwrap();
    assert_eq!(status.and_then(|s| s.code()), Some(2), "{said}");
    assert!(said.lines().count() == 1 && said.contains("TARN_DATA_DIR"), "{said}");
    assert_eq!(std::fs::read_dir(here.path()).unwrap().count(), 0);
}

//! A release on disk, packed as the real ones are, installed over a program that is running.

use platen::update::{self, VERSION};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn run(program: &str, args: &[&dyn AsRef<std::ffi::OsStr>]) -> String {
    let out = Command::new(program).args(args.iter().map(|a| a.as_ref())).output().unwrap();
    assert!(out.status.success(), "{program}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// Where the program is within what gets installed.
fn inside(place: &Path) -> PathBuf {
    if cfg!(target_os = "macos") { place.join("Contents/MacOS/platen") } else { place.into() }
}

#[test]
fn a_newer_release_takes_the_place_of_a_running_program() {
    let root = std::env::temp_dir().join(format!("platen-update-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (app, pack) = (root.join("Programs"), root.join("pack"));
    std::fs::create_dir_all(&app).unwrap();

    // Something to replace: any program that takes a while.
    let place = app.join(if cfg!(target_os = "macos") { "Platen.app" } else { "platen" });
    let place = if cfg!(windows) { place.with_extension("exe") } else { place };
    std::fs::create_dir_all(inside(&place).parent().unwrap()).unwrap();
    let slow = if cfg!(windows) { r"C:\Windows\System32\PING.EXE" } else { "/bin/bash" };
    std::fs::copy(slow, inside(&place)).unwrap();
    if cfg!(target_os = "macos") {
        run("codesign", &[&"--force", &"--sign", &"-", &inside(&place)]); // a copy of a system program does not run as is
    }
    let before = std::fs::read(inside(&place)).unwrap();
    let wait: &[&str] = if cfg!(windows) { &["-n", "120", "127.0.0.1"] } else { &["-c", "read line"] };
    let mut running =
        Command::new(inside(&place)).args(wait).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(running.try_wait().unwrap().is_none(), "the old program runs");

    // The release.
    let folder = |v: &str| format!("platen-{v}-{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let file = match std::env::consts::OS {
        "macos" => format!("Platen-{VERSION}.dmg"),
        "windows" => folder(VERSION) + ".zip",
        _ => folder(VERSION) + ".tar.gz",
    };
    let fresh = pack.join(if cfg!(target_os = "macos") { "Platen.app".into() } else { folder(VERSION) });
    let program = if cfg!(target_os = "macos") {
        inside(&fresh)
    } else {
        fresh.join(format!("platen{}", std::env::consts::EXE_SUFFIX))
    };
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_platen"), &program).unwrap();
    let (latest, files) = (root.join("latest/download"), root.join(format!("download/v{VERSION}")));
    std::fs::create_dir_all(&latest).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    let archive = files.join(&file);
    let sum = if cfg!(target_os = "macos") {
        run("hdiutil", &[&"create", &"-quiet", &"-srcfolder", &pack, &"-format", &"UDZO", &archive]);
        run("shasum", &[&"-a", &"256", &archive])
    } else if cfg!(windows) {
        run(r"C:\Windows\System32\tar.exe", &[&"-a", &"-cf", &archive, &"-C", &pack, &folder(VERSION)]);
        let said = run("certutil", &[&"-hashfile", &archive, &"SHA256"]);
        said.lines().nth(1).unwrap().to_string()
    } else {
        run("tar", &[&"-czf", &archive, &"-C", &pack, &folder(VERSION)]);
        run("sha256sum", &[&archive])
    };
    let list = |sum: &str| {
        let others = "0".repeat(64);
        let text = format!("{others}  platen-9.9.9-plan9-mips.tar.gz\n{sum}  {file}\n");
        std::fs::write(latest.join("SHA256SUMS"), text).unwrap();
    };
    let from = format!("file://{}{}", if cfg!(windows) { "/" } else { "" }, root.display()).replace('\\', "/");
    let untouched = || {
        assert!(std::fs::read(inside(&place)).unwrap() == before, "the old program is as it was");
        assert_eq!(std::fs::read_dir(&app).unwrap().count(), 1, "nothing is left behind");
    };

    // What it gives back, and the version it spoke of before getting it.
    let update_from = |from: &str, have: &str, place: &Path| {
        let mut found = None;
        let done = update::update_from(from, have, place, |v| found = Some(v.to_string()));
        (done, found)
    };
    let new = Some(VERSION.to_string());
    let nothing = (Ok(None), None);

    assert_eq!(update_from(&from, "0.0.1", &place), nothing, "no list, as without a connection");
    untouched();
    list(&"a".repeat(64));
    let (done, found) = update_from(&from, "0.0.1", &place);
    assert!(done.unwrap_err().contains("damaged") && found == new);
    untouched();
    list(&sum[..64]);
    assert_eq!(update_from(&from, VERSION, &place), nothing, "nothing newer");
    assert_eq!(update_from(&from, "999.0.0", &place), nothing, "never back to an older one");
    untouched();

    assert_eq!(update_from(&from, "0.0.1", &place), (Ok(new.clone()), new));
    assert_eq!(run(&inside(&place).to_string_lossy(), &[&"--version"]).trim(), format!("platen {VERSION}"));
    assert!(running.try_wait().unwrap().is_none(), "what was running still is");
    running.kill().unwrap();
    running.wait().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

//! Keeping an installed Platen up to date by itself.
//!
//! Every merge to the main branch is published as a release. Platen looks for a newer one, puts it in place of itself,
//! and the next start is the new version. Downloading and unpacking are left to programs every system already has.
//! What vouches for a release is GitHub: it comes over HTTPS, from this one address.

use crate::link::{finish, quiet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The version this copy was released as. A copy somebody built themselves has none, and is left alone.
pub const RELEASED: Option<&str> = option_env!("PLATEN_VERSION");
pub const VERSION: &str = match RELEASED {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

pub const SITE: &str = "https://github.com/RatnaAnimesh/platen";
/// Set PLATEN_RELEASES while building to try updates from somewhere else.
const RELEASES: &str = match option_env!("PLATEN_RELEASES") {
    Some(from) => from,
    None => "https://github.com/RatnaAnimesh/platen/releases",
};

const SUMS: &str = "SHA256SUMS";
const STAGE: &str = ".platen-update";

/// What gets replaced: the program, or on a Mac the app around it.
pub fn place() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    if cfg!(target_os = "macos") {
        exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
    } else {
        Some(exe)
    }
}

/// Install the newest release over `place` if it is newer than `have`, and say which it is. What is running keeps
/// running. `found` hears of it before the download. No connection is not worth a word: there is always a next time.
pub fn update(have: &str, place: &Path, found: impl FnOnce(&str)) -> Result<Option<String>, String> {
    update_from(RELEASES, have, place, found)
}

/// The same from another address, laid out like GitHub’s releases.
pub fn update_from(
    releases: &str,
    have: &str,
    place: &Path,
    found: impl FnOnce(&str),
) -> Result<Option<String>, String> {
    // Next to the program, because only within one disk can things be swapped in a single step.
    let stage = place.with_file_name(STAGE);
    clear(&stage);
    let sums = std::env::temp_dir().join(format!("platen-sums-{}", std::process::id()));
    let list = fetch(&format!("{releases}/latest/download/{SUMS}"), &sums).then(|| std::fs::read_to_string(&sums));
    let _ = std::fs::remove_file(&sums);
    let Some((sum, file, new)) = list.and_then(Result::ok).and_then(|l| newest(&l)) else { return Ok(None) };
    if number(&new) <= number(have) {
        return Ok(None);
    }
    match std::fs::create_dir(&stage) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None), // another window is at it
        made => made.map_err(|_| {
            let folder = place.parent().unwrap_or(place).display();
            format!("Platen {new} is out, but this copy cannot replace itself in {folder}. Get it from {SITE}/releases")
        })?,
    }
    found(&new);
    let archive = stage.join(&file);
    let done = if fetch(&format!("{releases}/download/v{new}/{file}"), &archive) {
        install(&archive, &sum, &new, &stage, place).map(|()| Some(new)).map_err(|e| format!("Could not update: {e}"))
    } else {
        Ok(None)
    };
    // Should even putting the old program back have failed, it is still in there. Windows keeps it until it is closed.
    if place.exists() {
        let _ = std::fs::remove_dir_all(&stage);
    }
    done
}

/// Whether a download is, to the last bit, the file that was meant.
pub(crate) fn intact(archive: &Path, sum: &str) -> Result<(), String> {
    let mut c = if cfg!(target_os = "macos") {
        quiet("/usr/bin/shasum".as_ref())
    } else if cfg!(windows) {
        quiet(&system32("certutil.exe"))
    } else {
        quiet("sha256sum".as_ref())
    };
    if cfg!(target_os = "macos") {
        c.args(["-a", "256"]).arg(archive);
    } else if cfg!(windows) {
        c.arg("-hashfile").arg(archive).arg("SHA256");
    } else {
        c.arg(archive);
    }
    if !finish(c, "The checksum program")?.to_lowercase().contains(sum) {
        return Err("the download is damaged".into());
    }
    Ok(())
}

pub(crate) fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let tar = if cfg!(windows) { system32("tar.exe") } else { "tar".into() };
    let mut c = quiet(&tar);
    c.arg("-xf").arg(archive).arg("-C").arg(into);
    finish(c, "tar").map(|_| ())
}

fn install(archive: &Path, sum: &str, new: &str, stage: &Path, place: &Path) -> Result<(), String> {
    intact(archive, sum)?;
    let (fresh, program);
    if cfg!(target_os = "macos") {
        let disk = stage.join("disk");
        std::fs::create_dir(&disk).map_err(|e| e.to_string())?;
        let mut c = quiet("/usr/bin/hdiutil".as_ref());
        c.args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"]).arg(&disk).arg(archive);
        finish(c, "hdiutil")?;
        fresh = stage.join("Platen.app");
        program = fresh.join("Contents/MacOS/platen");
        let mut c = quiet("/usr/bin/ditto".as_ref());
        c.arg(disk.join("Platen.app")).arg(&fresh);
        let copied = finish(c, "ditto");
        detach(stage);
        copied?;
    } else {
        unpack(archive, stage)?;
        let folder = archive.file_name().unwrap_or_default().to_string_lossy();
        let folder = folder.trim_end_matches(".zip").trim_end_matches(".tar.gz");
        fresh = stage.join(folder).join(format!("platen{}", std::env::consts::EXE_SUFFIX));
        program = fresh.clone();
    }
    // Never swap in something that does not start here.
    let mut c = quiet(&program);
    c.arg("--version");
    if finish(c, "The new version")?.trim() != format!("platen {new}") {
        return Err("the new version does not start here".into());
    }

    let old = stage.join("old");
    std::fs::rename(place, &old).map_err(|e| format!("{}: {e}", place.display()))?;
    std::fs::rename(&fresh, place).map_err(|e| {
        let _ = std::fs::rename(&old, place);
        format!("{}: {e}", place.display())
    })
}

/// Remove what an earlier update left: one that was cut short, or on Windows the program it replaced.
fn clear(stage: &Path) {
    let age = std::fs::metadata(stage).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a > Duration::from_secs(3000)) {
        detach(stage);
        let _ = std::fs::remove_dir_all(stage);
    }
}

fn detach(stage: &Path) {
    if cfg!(target_os = "macos") && stage.join("disk/Platen.app").exists() {
        let mut c = quiet("/usr/bin/hdiutil".as_ref());
        c.args(["detach", "-quiet", "-force"]).arg(stage.join("disk"));
        let _ = finish(c, "hdiutil");
    }
}

fn system32(program: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(program)
}

/// Download `url`. Some Linux systems have only one of these two.
pub(crate) fn fetch(url: &str, to: &Path) -> bool {
    let curl = match () {
        () if cfg!(target_os = "macos") => "/usr/bin/curl".into(),
        () if cfg!(windows) => system32("curl.exe"),
        () => "curl".into(),
    };
    let mut c = quiet(&curl);
    c.args(["-fsSL", "--proto", "=https,file", "--proto-redir", "=https", "--connect-timeout", "15"]);
    c.args(["--speed-limit", "500", "--speed-time", "60", "-o"]).arg(to).arg(url);
    if finish(c, "curl").is_ok() {
        return true;
    }
    let mut c = quiet("wget".as_ref());
    c.args(["-q", "--https-only", "--timeout=15", "--tries=1", "-O"]).arg(to).arg(url);
    cfg!(target_os = "linux") && finish(c, "wget").is_ok()
}

/// This system's download in a list of checksums: its checksum, its name, its version.
fn newest(list: &str) -> Option<(String, String, String)> {
    let end = match std::env::consts::OS {
        "macos" => ".dmg".into(),
        "windows" => format!("-windows-{}.zip", std::env::consts::ARCH),
        os => format!("-{os}-{}.tar.gz", std::env::consts::ARCH),
    };
    list.lines().find_map(|l| {
        let (sum, file) = l.split_once(char::is_whitespace)?;
        let file = file.trim_start_matches([' ', '*']);
        let version = file.strip_suffix(&end)?.split_once('-')?.1;
        number(version)?; // also keeps anything but digits and dots out of paths
        (sum.len() == 64).then(|| (sum.to_lowercase(), file.into(), version.into()))
    })
}

fn number(version: &str) -> Option<[u32; 3]> {
    let parts: Result<Vec<u32>, _> = version.split('.').map(str::parse).collect();
    parts.ok()?.try_into().ok()
}

//! PhotoCraft and VectorCraft inside Platen's own window.
//!
//! ArtCraft publishes a web build of each. Platen fetches the one it was tried with when somebody first opens it, and
//! the web view every Mac and Windows computer already has runs it, offline: the page is served from disk by `serve`
//! and may reach nothing else. `assets/craft.js` is the page's side of it. Linux has no web view one can count on,
//! so there the editors open in windows of their own, as `link` does everywhere.

use crate::art::extension;
use crate::link::{self, Editor, PHOTO, VECTOR};
use crate::print::DPI;
use crate::products::INCH;
use crate::update::{fetch, intact, unpack};
use glam::Vec2;
use std::path::{Component, Path, PathBuf};

/// Whether the editors can open inside the window here.
pub const HERE: bool = cfg!(any(target_os = "macos", target_os = "windows"));

pub struct Build {
    pub editor: &'static Editor,
    name: &'static str,
    /// How much there is to download, in MB.
    pub size: u32,
    sum: &'static str,
    from: &'static str,
}

/// The builds these lines were tried with. Anything else is not installed.
pub static BUILDS: [Build; 2] = [
    Build {
        editor: &VECTOR,
        name: "vectorcraft-web-0.26.0",
        size: 88,
        sum: "e02b4f871be322cf8b634d0313b03250b70da66842007a679680e0968c0fbadd",
        from: "https://github.com/storytold/vectorcraft/releases/download/v0.26.0",
    },
    Build {
        editor: &PHOTO,
        name: "photocraft-web-0.24.6",
        size: 35,
        sum: "70021a1f6c209a2aed6f408faa65baafe6c84981c2ad9200513ebeefaa9348d8",
        from: "https://github.com/storytold/photocraft/releases/download/v0.24.6",
    },
];

/// What the page may do: run itself and read what Platen gives it. No word of anybody's work leaves the computer.
pub const POLICY: &str = "default-src 'self' blob: data: 'unsafe-inline' 'wasm-unsafe-eval'; form-action 'none'";

/// Runs in the page before its own scripts.
pub const SCRIPT: &str = include_str!("../assets/craft.js");

pub fn build(editor: &Editor) -> Option<&'static Build> {
    BUILDS.iter().find(|b| std::ptr::eq(b.editor, editor))
}

impl Build {
    /// The copy fetched into `tools` before.
    pub fn find(&self, tools: &Path) -> Option<PathBuf> {
        Some(tools.join(self.name)).filter(|d| d.join("index.html").is_file())
    }

    /// Fetch it from its makers.
    pub fn get(&self, tools: &Path) -> Result<PathBuf, String> {
        let name = self.editor.name;
        let io = |e: std::io::Error| format!("Could not save {name} in {}: {e}", tools.display());
        // Next to where it goes, because only within one disk can a folder be moved in a single step.
        let part = tools.join(format!("{}-{}.part", self.name, std::process::id()));
        std::fs::create_dir_all(&part).map_err(io)?;
        let work = || {
            let archive = part.join("build.zip");
            if !fetch(&format!("{}/{}.zip", self.from, self.name), &archive) {
                return Err(format!("Could not get {name} from GitHub. Check your connection and try again"));
            }
            intact(&archive, self.sum)
                .and_then(|()| unpack(&archive, &part))
                .map_err(|e| format!("Could not get {name}: {e}"))?;
            let home = tools.join(self.name);
            let _ = std::fs::remove_dir_all(&home); // half of one, or `find` would have found it
            std::fs::rename(part.join(self.name), &home).map_err(io)
        };
        let done = work();
        let _ = std::fs::remove_dir_all(&part);
        done?;
        self.find(tools).ok_or_else(|| format!("Could not get {name}: the download is not what it was"))
    }
}

/// A file inside `folder`, whatever somebody writes to get out of it.
fn inside(folder: &Path, path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
    Some(folder.join(path)).filter(|p| plain && p.is_file())
}

/// Undo the %20 and so on of an address.
fn plain(path: &str) -> Option<String> {
    let mut parts = path.split('%');
    let mut out = parts.next()?.as_bytes().to_vec();
    for p in parts {
        out.push(u8::from_str_radix(p.get(..2)?, 16).ok()?);
        out.extend_from_slice(&p.as_bytes()[2..]);
    }
    String::from_utf8(out).ok()
}

/// Answer the page: a file of its own build, or below `art/` one of the project's, with its type.
pub fn serve(home: &Path, art: &Path, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let path = plain(path.trim_start_matches('/'))?;
    let file = match path.strip_prefix("art/") {
        Some(name) => inside(art, name)?,
        None if path.is_empty() => inside(home, "index.html")?,
        // PhotoCraft 0.24.6 asks for these one folder further down than its makers packed them.
        None => inside(home, &path).or_else(|| inside(home, path.strip_prefix("app/")?))?,
    };
    let kind = match extension(&file).as_str() {
        "html" => "text/html",
        "js" => "text/javascript",
        "wasm" => "application/wasm", // anything else and it is not compiled
        "css" => "text/css",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    Some((std::fs::read(file).ok()?, kind))
}

/// What a file the page wants to save is called in the art folder. Only artwork: nothing that could be started.
pub fn name(said: &str) -> Option<String> {
    let name: String = said.chars().filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c)).collect();
    let name = name.trim().trim_start_matches('.');
    let whole = Path::new(name).file_stem().is_some() && name.len() < 200;
    (whole && link::readable(Path::new(name))).then(|| name.to_string())
}

/// The kind of document an editor starts with here: one that Platen can read by itself.
pub fn kind(editor: &Editor) -> &'static str {
    if std::ptr::eq(editor, &VECTOR) { "svg" } else { "psd" }
}

/// An empty, transparent document of that size.
pub fn blank(editor: &Editor, cm: Vec2) -> Vec<u8> {
    if std::ptr::eq(editor, &VECTOR) {
        // 72 to the inch, as VectorCraft counts, so a line of 1 is a point.
        let (w, h) = (cm.x / INCH * 72.0, cm.y / INCH * 72.0);
        let size = format!(r#"width="{}cm" height="{}cm" viewBox="0 0 {w:.3} {h:.3}""#, cm.x, cm.y);
        return format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}></svg>"#).into_bytes();
    }
    let px = (cm / INCH * DPI).round().as_uvec2();
    blank_psd(px.x, px.y)
}

/// A Photoshop file with one empty layer, after Adobe's published description of the format.
fn blank_psd(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"8BPS\0\x01\0\0\0\0\0\0\0\x04".to_vec(); // version 1, four channels: red, green, blue, clear
    let long = |b: &mut Vec<u8>, n: u32| b.extend(n.to_be_bytes());
    long(&mut b, h);
    long(&mut b, w);
    b.extend([0, 8, 0, 3]); // 8 bits each, RGB
    long(&mut b, 0);
    // How fine it is: dots per inch, in 16.16 fixed point.
    long(&mut b, 28);
    b.extend(b"8BIM\x03\xed\0\0\0\0\0\x10");
    for _ in 0..2 {
        long(&mut b, (DPI as u32) << 16);
        b.extend([0, 1, 0, 1]);
    }
    let mut layer = b"\xff\xff".to_vec(); // minus one layer: its fourth channel is how clear the picture is
    layer.extend([0; 16]);
    layer.extend([0, 4]);
    for channel in [-1i16, 0, 1, 2] {
        layer.extend(channel.to_be_bytes());
        layer.extend([0, 0, 0, 2]);
    }
    layer.extend(b"8BIMnorm\xff\0\0\0\0\0\0\x10\0\0\0\0\0\0\0\0\x07Layer 1");
    layer.extend([0; 8]); // its four empty channels
    long(&mut b, layer.len() as u32 + 8);
    long(&mut b, layer.len() as u32);
    b.extend(layer);
    long(&mut b, 0);
    // The flat picture, packed: each row is zeros, at most 128 to a run.
    let mut row = vec![];
    let mut left = w as usize;
    while left > 0 {
        let n = left.min(128);
        row.extend(if n == 1 { [0, 0] } else { [(257 - n) as u8, 0] });
        left -= n;
    }
    b.extend([0, 1]);
    b.extend((row.len() as u16).to_be_bytes().repeat(h as usize * 4));
    b.extend(row.repeat(h as usize * 4));
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::tests::folder;

    #[test]
    fn the_page_gets_its_own_files_and_the_projects_art_and_nothing_else() {
        let dir = folder("craft");
        let (home, art) = (dir.join("home"), dir.join("art"));
        for (f, text) in [
            ("home/index.html", "page"),
            ("home/snippets/a/b.js", "script"),
            ("art/Front é.svg", "art"),
            ("project.json", "secret"),
        ] {
            std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            std::fs::write(dir.join(f), text).unwrap();
        }
        let get = |p: &str| serve(&home, &art, p).map(|(b, kind)| (String::from_utf8(b).unwrap(), kind));
        assert_eq!(get("/"), Some(("page".into(), "text/html")));
        assert_eq!(get("/app/snippets/a/b.js"), Some(("script".into(), "text/javascript")));
        assert_eq!(get("/art/Front%20%C3%A9.svg"), Some(("art".into(), "image/svg+xml")));
        for p in
            ["/../project.json", "/art/../project.json", "/art/%2e%2e/project.json", "/art//etc/hosts", "/%zz", "/no"]
        {
            assert_eq!(get(p), None, "{p}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_artwork_is_saved_and_only_in_the_art_folder() {
        assert_eq!(name("Tour front.svg").as_deref(), Some("Tour front.svg"));
        assert_eq!(name("../../.zshrc/../a.psd").as_deref(), Some("zshrc..a.psd"));
        for bad in ["", ".svg", "run.command", "project.json", "a.svg.exe", "..", "a\0"] {
            assert_eq!(name(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_blank_page_is_clear_and_as_large_as_the_print() {
        let cm = glam::vec2(30.48, 40.64); // 12 × 16 inches
        let img = crate::psd::read(&blank(&PHOTO, cm)).unwrap();
        assert_eq!(img.dimensions(), (3600, 4800));
        assert!(img.pixels().all(|p| p.0[3] == 0));
        let dir = folder("blank");
        let path = dir.join("a.svg");
        std::fs::write(&path, blank(&VECTOR, cm)).unwrap();
        let img = crate::art::read_native(&path, 300).unwrap();
        assert!(img.dimensions() == (300, 400) && img.pixels().all(|p| p.0[3] == 0), "{:?}", img.dimensions());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `cargo test craft -- --ignored` fetches the real ones. GitHub does so for every pull request.
    #[test]
    #[ignore = "downloads the editors"]
    fn the_real_builds_are_still_what_they_were() {
        let dir = folder("builds");
        for b in &BUILDS {
            assert!(b.find(&dir).is_none());
            let home = b.get(&dir).unwrap();
            assert!(serve(&home, &dir, "/").is_some_and(|f| f.0.starts_with(b"<!DOCTYPE html>")));
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing is left lying about");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

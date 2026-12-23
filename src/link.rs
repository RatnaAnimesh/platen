//! Working with PhotoCraft and VectorCraft, ArtCraft's free editors, and with Adobe's.
//!
//! They stay separate programs. ArtCraft's command-line tools read the formats Platen cannot, and when
//! Platen opens the app itself it also opens a private line to it: a loopback connection with a
//! one-time token, confined to the project's art folder. Through it, unsaved changes show up on the
//! garment while you make them. An app that was already running is left alone; saves still show.
//! Photoshop and Illustrator have no such line, so `adobe` makes one that speaks the same way.

use crate::art::{self, NATIVE, TRIED, extension};
use base64::Engine as _;
use image::RgbaImage;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{RwLock, mpsc};
use std::time::{Duration, Instant};

pub struct Editor {
    pub name: &'static str,
    pub(crate) bin: &'static str,
    /// The format its documents keep their layers in.
    pub native: &'static str,
    reads: &'static [&'static str],
    /// Where its settings go, if the person has moved them.
    config: &'static str,
    pub adobe: bool,
    pub(crate) home: RwLock<Option<PathBuf>>,
}

pub const SITE: &str = "https://getartcraft.com/apps";

pub static PHOTO: Editor = Editor {
    name: "PhotoCraft",
    bin: "photocraft",
    native: "pcraft",
    reads: &[
        "pcraft", "psd", "psb", "xcf", "kra", "exr", "hdr", "heic", "heif", "avif", "jxl", "jp2", "tga", "bmp", "gif",
        "dds", "dng", "nef", "cr2", "cr3", "arw", "raf",
    ],
    config: "PHOTOCRAFT_CONFIG_DIR",
    adobe: false,
    home: RwLock::new(None),
};

pub static VECTOR: Editor = Editor {
    name: "VectorCraft",
    bin: "vectorcraft",
    native: "vectorcraft",
    reads: &["vectorcraft", "ai", "ait", "pdf", "eps", "ps", "svgz", "afdesign", "af", "cdr", "dxf", "emf", "wmf"],
    config: "VECTORCRAFT_CONFIG_DIR",
    adobe: false,
    home: RwLock::new(None),
};

pub static PHOTOSHOP: Editor = Editor {
    name: "Photoshop",
    bin: "Photoshop",
    native: "psd",
    reads: &[
        "psd", "psb", "png", "jpg", "jpeg", "webp", "tif", "tiff", "heic", "heif", "exr", "hdr", "tga", "bmp", "gif",
        "dng", "nef", "cr2", "cr3", "arw", "raf",
    ],
    config: "",
    adobe: true,
    home: RwLock::new(None),
};

pub static ILLUSTRATOR: Editor = Editor {
    name: "Illustrator",
    bin: "Illustrator",
    native: "ai",
    reads: &["ai", "ait", "pdf", "eps", "ps", "svg", "svgz", "cdr", "dxf", "emf", "wmf"],
    config: "",
    adobe: true,
    home: RwLock::new(None),
};

pub static EDITORS: [&Editor; 4] = [&VECTOR, &PHOTO, &ILLUSTRATOR, &PHOTOSHOP];

pub fn is_vector(path: &Path) -> bool {
    let e = extension(path);
    e == "svg" || VECTOR.reads.contains(&e.as_str())
}

/// The free editor whose job this file is.
pub fn editor_for(path: &Path) -> &'static Editor {
    if is_vector(path) { &VECTOR } else { &PHOTO }
}

/// Every editor that can work on this file.
pub fn editors_for(path: &Path) -> impl Iterator<Item = &'static Editor> {
    let (free, e) = (editor_for(path), extension(path));
    EDITORS.into_iter().filter(move |x| std::ptr::eq(*x, free) || x.adobe && x.reads.contains(&e.as_str()))
}

pub fn readable(path: &Path) -> bool {
    let e = extension(path);
    [NATIVE, PHOTO.reads, VECTOR.reads].iter().any(|l| l.contains(&e.as_str()))
}

/// Every extension that can be opened, for file dialogs.
pub fn extensions() -> Vec<&'static str> {
    [NATIVE, PHOTO.reads, VECTOR.reads].concat()
}

/// A new empty folder only this user can look into.
fn private_dir(name: &str) -> std::io::Result<PathBuf> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "platen-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    #[allow(unused_mut)]
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    // Failing when it exists is the point: nobody else can have prepared it.
    make.create(&dir)?;
    Ok(dir)
}

pub(crate) struct Temp(pub PathBuf);

impl Temp {
    pub fn new(name: &str) -> Result<Self, String> {
        private_dir(name).map(Self).map_err(|e| format!("Could not make a temporary folder: {e}"))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The path with nothing left to resolve, so that two ways to the same file are equal.
pub(crate) fn real(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(plain)
}

/// Windows puts `\\?\` before a resolved path. Adobe's scripts, and Windows' own, do not know what that is.
fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_str().unwrap_or_default();
    if let Some(shared) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{shared}").into();
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.get(1..3) == Some(r":\") => rest.into(),
        _ => path,
    }
}

/// The app a Mac knows, given that or the program inside it.
fn bundle(app: &Path) -> &Path {
    app.ancestors().find(|p| extension(p) == "app").unwrap_or(app)
}

pub(crate) fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c
}

impl Editor {
    /// Whether it can work on this file.
    pub fn can(&self, path: &Path) -> bool {
        editors_for(path).any(|e| std::ptr::eq(e, self))
    }

    /// Use the copy at this path from now on.
    pub fn set_home(&self, app: &Path) {
        let inside = app.join("Contents/MacOS");
        let dir = if self.adobe {
            app.to_path_buf()
        } else if inside.is_dir() {
            inside
        } else {
            app.parent().unwrap_or(app).to_path_buf()
        };
        *self.home.write().unwrap() = Some(dir);
    }

    fn places(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.home.read().unwrap().iter().cloned().collect();
        let var = |v: &str| std::env::var_os(v).map(PathBuf::from);
        if cfg!(target_os = "macos") {
            let inside = format!("{}.app/Contents/MacOS", self.name);
            out.push(Path::new("/Applications").join(&inside));
            out.extend(var("HOME").map(|h| h.join("Applications").join(&inside)));
        } else if cfg!(windows) {
            for base in ["LOCALAPPDATA", "PROGRAMFILES"].iter().filter_map(|v| var(v)) {
                for sub in ["", "Programs", "ArtCraft", "Programs/ArtCraft"] {
                    out.push(base.join(sub).join(self.name));
                }
            }
        } else {
            out.extend(var("HOME").map(|h| h.join(".local/bin")));
            out.push(Path::new("/opt").join(self.bin));
        }
        out.extend(var("PATH").iter().flat_map(std::env::split_paths));
        out
    }

    fn program(&self, names: &[String]) -> Option<PathBuf> {
        self.places().into_iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
    }

    pub fn app(&self) -> Option<PathBuf> {
        if self.adobe {
            return crate::adobe::app(self);
        }
        let exe = std::env::consts::EXE_SUFFIX;
        self.program(&[format!("{}{exe}", self.name), format!("{}{exe}", self.bin)])
    }

    fn cli(&self) -> Option<PathBuf> {
        self.program(&[format!("{}-cli{}", self.bin, std::env::consts::EXE_SUFFIX)])
    }

    fn tool(&self) -> Result<Command, String> {
        self.cli().map(|c| quiet(&c)).ok_or_else(|| match self.app() {
            None => format!("This needs {}, which is free: {SITE}", self.name),
            Some(_) => format!("{} is here without its {}-cli. The full install has both: {SITE}", self.name, self.bin),
        })
    }

    /// Make an empty, transparent document exactly the size of a print area.
    pub fn create(&self, path: &Path, cm: glam::Vec2) -> Result<(), String> {
        let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if self.adobe {
            return crate::adobe::create(self, path, cm, &title);
        }
        let mut c = self.tool()?;
        if self.bin == PHOTO.bin {
            let px = cm / crate::products::INCH * crate::print::DPI;
            let new = json!({"width": px.x.round(), "height": px.y.round(), "resolution": crate::print::DPI, "background": "transparent", "name": title});
            c.args(["run", "--new", &new.to_string(), "--out"]).arg(path);
        } else {
            let new = json!({"width": format!("{} cm", cm.x), "height": format!("{} cm", cm.y), "units": "Centimeters", "name": title});
            c.args(["run", "--cmd", "file.new", "--params", &new.to_string(), "--export"]).arg(path);
        }
        finish(c, self.name)?;
        if path.is_file() { Ok(()) } else { Err(format!("{} did not write {}", self.name, path.display())) }
    }

    /// Whether the person already has it open. Elsewhere than on a Mac the app sorts that out itself.
    fn running(&self) -> bool {
        cfg!(target_os = "macos")
            && Command::new("/usr/bin/pgrep")
                .args(["-x", self.name])
                .stdout(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
    }

    /// Open a file the ordinary way, in the copy that is already running if there is one.
    pub(crate) fn hand_over(&self, app: &Path, file: &Path) -> Result<(), String> {
        let mut c = if cfg!(target_os = "macos") {
            let mut c = Command::new("/usr/bin/open");
            c.arg("-a").arg(bundle(app)).arg(file);
            c
        } else {
            let mut c = quiet(app);
            c.arg(file);
            c
        };
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c.spawn().map(|_| ()).map_err(|e| format!("Could not open {}: {e}", self.name))
    }
}

pub(crate) fn finish(mut c: Command, name: &str) -> Result<String, String> {
    let out = c.stdin(Stdio::null()).output().map_err(|e| format!("Could not run {name}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(format!(
        "{name}: {}",
        err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("stopped without saying why").trim()
    ))
}

/// Read any artwork. Vector art is drawn `width` pixels across; pictures come at their own size.
pub fn read(path: &Path, width: u32) -> Result<RgbaImage, String> {
    let ext = extension(path);
    if NATIVE.contains(&ext.as_str()) {
        return art::read_native(path, width);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !readable(path) {
        return Err(format!("{name}: not a kind of artwork Platen knows"));
    }
    if !path.is_file() {
        return Err(format!("{name}: the file is missing"));
    }
    let editor = editor_for(path);
    if TRIED.contains(&ext.as_str()) {
        let own = art::read_native(path, width);
        if own.is_ok() || editor.cli().is_none() {
            return own;
        }
    }
    let temp = Temp::new("read")?;
    let png = temp.0.join("art.png");
    let mut c = editor.tool().map_err(|e| format!("{name}: {e}"))?;
    c.arg("convert").arg(std::path::absolute(path).unwrap_or(path.into())).arg(&png);
    if is_vector(path) {
        c.args(["--width", &width.to_string(), "--background", "transparent"]);
    }
    finish(c, editor.name)?;
    art::read_native(&png, width)
}

/// Put a design into a PSD mockup's smart object and render the result.
/// `layer` is the smart object's name; without one the first in the file is used.
pub fn fill_psd(psd: &Path, layer: Option<&str>, design: &RgbaImage, out: &Path) -> Result<(), String> {
    if PHOTO.cli().is_none()
        && let Some(app) = PHOTOSHOP.app()
    {
        return crate::adobe::fill_psd(&app, psd, layer, design, out);
    }
    let temp = Temp::new("psd")?;
    let within = |e: std::io::Error| format!("{}: {e}", psd.display());
    let copy = format!("mockup.{}", extension(psd));
    std::fs::copy(psd, temp.0.join(&copy)).map_err(within)?;
    crate::print::write_png(&temp.0.join("design.png"), design, crate::print::DPI)?;
    let mut child = PHOTO
        .tool()?
        .arg("serve")
        .arg("--automation-read-root")
        .arg(&temp.0)
        .arg("--automation-write-root")
        .arg(&temp.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not run {}: {e}", PHOTO.name))?;
    let mut line = Line { to: child.stdin.take().unwrap(), from: BufReader::new(child.stdout.take().unwrap()), id: 0 };
    let mut work = || -> Result<(), String> {
        line.ask("doc.open", json!({"path": copy}))?;
        let seen = line.ask("doc.inspect", json!({}))?;
        let target = find_smart(&seen["layers"], layer)
            .ok_or_else(|| format!("{} has no smart object to put a design in", psd.display()))?;
        line.ask("doc.replaceSmartObject", json!({"path": "design.png", "layer": target, "fit": "contain"}))?;
        line.ask("doc.render", json!({"maxSide": 0, "path": "out.png"}))?;
        Ok(())
    };
    let done = work();
    drop(line);
    let _ = child.kill();
    let _ = child.wait();
    done?;
    std::fs::copy(temp.0.join("out.png"), out).map(|_| ()).map_err(|e| format!("{}: {e}", out.display()))
}

fn find_smart(layers: &Value, name: Option<&str>) -> Option<Value> {
    layers.as_array()?.iter().find_map(|l| {
        let smart = l["kind"].as_str().is_some_and(|k| k.to_lowercase().replace(' ', "").contains("smartobject"));
        let named = name.is_none_or(|n| l["name"].as_str().is_some_and(|m| m.eq_ignore_ascii_case(n)));
        if smart && named { Some(l["id"].clone()) } else { find_smart(&l["children"], name) }
    })
}

/// A conversation in JSON lines.
pub(crate) struct Line<R, W> {
    pub from: R,
    pub to: W,
    pub id: u64,
}

impl<R: BufRead, W: Write> Line<R, W> {
    pub fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        let gone = |e: std::io::Error| format!("the editor stopped answering ({e})");
        let mut text = String::new();
        for c in json!({"id": self.id, "method": method, "params": params}).to_string().encode_utf16() {
            match char::from_u32(c.into()).filter(char::is_ascii) {
                Some(c) => text.push(c),
                None => text += &format!("\\u{c:04x}"), // Windows scripts read in the code page of the country
            }
        }
        text.push('\n');
        self.to.write_all(text.as_bytes()).and_then(|()| self.to.flush()).map_err(gone)?;
        loop {
            let mut reply = String::new();
            if self.from.read_line(&mut reply).map_err(gone)? == 0 {
                return Err("the editor closed".into());
            }
            let Ok(mut v) = serde_json::from_str::<Value>(&reply) else {
                continue;
            };
            if v["id"] != json!(self.id) {
                continue;
            }
            if v["ok"] == json!(true) {
                return Ok(v["result"].take());
            }
            let e = &v["error"];
            return Err(e["message"].as_str().or(e.as_str()).unwrap_or("the editor refused").to_string());
        }
    }
}

pub enum Event {
    /// Unsaved changes will show as they happen.
    Linked,
    /// Unsaved changes cannot be seen, as when the app was already running: changes show when saved.
    OnSave,
    /// An unsaved state of a file in the art folder.
    Draft {
        file: String,
        image: RgbaImage,
    },
    /// The file on disk is the truth again.
    Settled {
        file: String,
    },
    Closed,
    Failed(String),
}

/// An editor opened by Platen. Dropping this ends the connection, never the editor.
pub struct Live {
    pub editor: &'static Editor,
    open: mpsc::Sender<PathBuf>,
}

impl Live {
    /// Connected to nothing: for an editor that is followed in another way, as `desk` does.
    pub fn idle(editor: &'static Editor) -> Self {
        Self { editor, open: mpsc::channel().0 }
    }

    /// Open `file` (relative to the project folder `dir`) and report what happens to it.
    pub fn start(
        editor: &'static Editor,
        dir: &Path,
        file: &Path,
        tell: impl Fn(Event) + Send + 'static,
    ) -> Result<Self, String> {
        let app = editor.app().ok_or_else(|| format!("{} is not installed. It is free: {SITE}", editor.name))?;
        // The editors report real paths, so compare with real paths.
        let dir = real(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (open, requests) = mpsc::channel();
        let first = real(&dir.join(file)).unwrap_or_else(|_| dir.join(file));
        std::thread::spawn(move || {
            if editor.adobe {
                if let Err(e) = crate::adobe::follow(editor, &app, &dir, &first, &requests, &tell) {
                    tell(Event::Failed(e));
                }
                return tell(Event::Closed);
            }
            if editor.running() {
                match editor.hand_over(&app, &first) {
                    Ok(()) => tell(Event::OnSave),
                    Err(e) => tell(Event::Failed(e)),
                }
                return tell(Event::Closed);
            }
            if let Err(e) = follow(editor, &app, &dir, &first, &requests, &tell) {
                tell(Event::Failed(e));
            }
            tell(Event::Closed);
        });
        Ok(Self { editor, open })
    }

    /// Open another file in the same window. False when the editor has gone.
    pub fn open(&self, path: PathBuf) -> bool {
        self.open.send(real(&path).unwrap_or(path)).is_ok()
    }
}

const POLL: Duration = Duration::from_millis(200);
/// What an app says in the middle of something, such as a menu or a transformation.
pub(crate) const BUSY: &str = "it is in the middle of something. Finish that there, then try again";

fn follow(
    editor: &'static Editor,
    app: &Path,
    dir: &Path,
    first: &Path,
    requests: &mpsc::Receiver<PathBuf>,
    tell: &dyn Fn(Event),
) -> Result<(), String> {
    let temp = Temp::new("link")?;
    let token = temp.0.join("token");
    let art_dir = dir.join("art");
    // shortcut: the port could be taken between here and the editor's start; then only saves show.
    let port =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();

    let mut c = if cfg!(target_os = "macos") {
        // Through Launch Services, so macOS asks for permissions in the editor's name, not ours.
        let mut c = Command::new("/usr/bin/open");
        c.arg("-a").arg(bundle(app));
        if let Some(v) = std::env::var_os(editor.config) {
            let mut pair = std::ffi::OsString::from(editor.config);
            pair.push("=");
            pair.push(v);
            c.arg("--env").arg(pair);
        }
        c.arg("--args");
        c
    } else {
        quiet(app)
    };
    c.arg("--control").arg(port.to_string()).arg("--control-token-file").arg(&token);
    c.arg("--automation-read-root").arg(&art_dir).arg("--automation-write-root").arg(&temp.0).arg(first);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = c.spawn().map_err(|e| format!("Could not open {}: {e}", editor.name))?;

    let start = Instant::now();
    let stream = loop {
        if token.exists()
            && let Ok(s) = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        {
            break s;
        }
        // On Windows and Linux a second start hands its file to the first copy and ends at once.
        let handed = !cfg!(target_os = "macos") && child.try_wait().is_ok_and(|s| s.is_some());
        if handed || start.elapsed() > Duration::from_secs(30) {
            tell(Event::OnSave);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_nodelay(true);
    let copy = stream.try_clone().map_err(|e| e.to_string())?;
    let mut line = Line { from: BufReader::new(copy), to: stream, id: 0 };
    let key = std::fs::read_to_string(&token).map_err(|e| e.to_string())?;
    line.ask("auth", json!({"token": key.trim()}))?;
    let _ = std::fs::remove_file(&token);
    tell(Event::Linked);
    watch(&mut line, editor, &art_dir, &temp.0, requests, tell)
}

/// Report unsaved work until either side goes away.
pub(crate) fn watch<R: BufRead, W: Write>(
    line: &mut Line<R, W>,
    editor: &Editor,
    art_dir: &Path,
    temp: &Path,
    requests: &mpsc::Receiver<PathBuf>,
    tell: &dyn Fn(Event),
) -> Result<(), String> {
    let mut shown: Option<(String, u64)> = None;
    let mut last: Option<(String, u64)> = None;
    // Every question to Adobe's apps is a script they stop for, if only for a moment.
    let poll = if editor.adobe { POLL * 5 } else { POLL };
    loop {
        match requests.recv_timeout(poll) {
            Ok(path) => {
                let params = json!({"path": path.to_string_lossy()});
                if let Err(e) = line.ask("app.open", params) {
                    tell(Event::Failed(format!("{}: {e}", editor.name)));
                }
                let _ = line.ask("ui.focus", json!({}));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        let doc = match active(line, editor, art_dir) {
            Ok(doc) => doc,
            Err(e) if e == BUSY => continue,
            Err(_) => break, // its window closing is an ordinary end, not an error
        };
        let now = doc.as_ref().map(|d| (d.file.clone(), d.revision));
        if let Some((file, _)) = &shown
            && doc.as_ref().is_none_or(|d| d.file != *file || !d.dirty)
        {
            tell(Event::Settled { file: file.clone() });
            shown = None;
        }
        // Wait for a pause, so as not to slow down someone in the middle of a brush stroke.
        if let Some(d) = doc
            && d.dirty
            && last == now
            && shown != now
        {
            match draft(line, editor, temp, &d) {
                Ok(image) => tell(Event::Draft { file: d.file, image }),
                Err(_) => tell(Event::OnSave), // saving goes its own way and still shows
            }
            shown = now.clone();
        }
        last = now;
    }
    if let Some((file, _)) = shown {
        tell(Event::Settled { file });
    }
    Ok(())
}

struct Doc {
    /// As the project names it: `art/…`.
    file: String,
    revision: u64,
    dirty: bool,
}

/// The document in front, if it is one of this project's.
fn active<R: BufRead, W: Write>(line: &mut Line<R, W>, editor: &Editor, art_dir: &Path) -> Result<Option<Doc>, String> {
    let d = if editor.bin == PHOTO.bin {
        let mut s = line.ask("ui.inspect", json!({}))?["session"].take();
        let n = s["active"].as_u64();
        s["documents"]
            .as_array_mut()
            .and_then(|a| a.iter_mut().find(|d| d["index"].as_u64() == n).map(Value::take))
            .unwrap_or_default()
    } else {
        match line.ask("document.inspect", json!({"depth": 0})) {
            Err(e) if e.contains("document") => Value::Null,
            other => other?,
        }
    };
    Ok(d["path"].as_str().and_then(|p| {
        let path = art_dir.join(p);
        let rel = real(&path).unwrap_or(path).strip_prefix(art_dir).ok()?.to_string_lossy().replace('\\', "/");
        Some(Doc { file: format!("art/{rel}"), revision: d["revision"].as_u64()?, dirty: d["dirty"].as_bool()? })
    }))
}

/// A picture of unsaved work. The document keeps its name, its history and its unsaved mark.
fn draft<R: BufRead, W: Write>(
    line: &mut Line<R, W>,
    editor: &Editor,
    temp: &Path,
    d: &Doc,
) -> Result<RgbaImage, String> {
    if editor.adobe || editor.bin == PHOTO.bin {
        let name = format!("draft-{}.png", d.revision);
        let path = if editor.adobe { temp.join(&name) } else { PathBuf::from(&name) };
        line.ask("app.save", json!({"path": path.to_string_lossy(), "width": art::PREVIEW_MAX}))?;
        let img = art::read_native(&temp.join(&name), 0);
        let _ = std::fs::remove_file(temp.join(name));
        return img;
    }
    let r = line.ask("app.export", json!({"format": "png", "background": "transparent", "width": 2400}))?;
    let png = base64::prelude::BASE64_STANDARD
        .decode(r["dataBase64"].as_str().ok_or("no picture came back")?)
        .map_err(|e| e.to_string())?;
    Ok(image::load_from_memory_with_format(&png, image::ImageFormat::Png).map_err(|e| e.to_string())?.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use image::Rgba;

    #[test]
    fn every_format_has_one_home() {
        for e in extensions() {
            let p = PathBuf::from(format!("x.{e}"));
            assert!(readable(&p));
            assert_eq!(extensions().iter().filter(|x| **x == e).count(), 1, "{e}");
        }
        assert!(!readable(Path::new("x.exe")));
        assert!(std::ptr::eq(editor_for(Path::new("a.AI")), &VECTOR));
        assert!(std::ptr::eq(editor_for(Path::new("a.png")), &PHOTO));
    }

    #[test]
    fn real_paths_are_ones_every_program_knows() {
        for (from, to) in [
            (r"\\?\C:\Mé\art", r"C:\Mé\art"),
            (r"\\?\UNC\nas\merch\art", r"\\nas\merch\art"),
            (r"\\?\Volume{1}\art", r"\\?\Volume{1}\art"),
            ("/Users/me/art", "/Users/me/art"),
        ] {
            assert_eq!(plain(from.into()), Path::new(to));
        }
    }

    #[test]
    fn a_conversation_skips_chatter_and_reports_errors() {
        let replies = "hello\n{\"id\":9,\"ok\":true}\n{\"id\":1,\"ok\":true,\"result\":{\"a\":1}}\n{\"id\":2,\"ok\":false,\"error\":\"no\"}\n";
        let mut line = Line { from: replies.as_bytes(), to: vec![], id: 0 };
        assert_eq!(line.ask("x", json!({})).unwrap()["a"], 1);
        assert_eq!(line.ask("y", json!({})).unwrap_err(), "no");
        assert!(line.ask("z", json!({})).is_err(), "a closed line is an error, not a hang");
    }

    /// A stand-in PhotoCraft: one document, edited, then saved, then the window closes.
    #[test]
    fn unsaved_work_is_reported_once_per_change_and_settles_on_save() {
        let temp = Temp::new("test-watch").unwrap();
        let root = real(&temp.0).unwrap();
        std::fs::create_dir_all(root.join("art")).unwrap();
        std::fs::write(root.join("art/a.pcraft"), "x").unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let out = root.clone();
        std::thread::spawn(move || {
            let (mut to, _) = listener.accept().unwrap();
            let from = BufReader::new(to.try_clone().unwrap());
            let (mut polls, mut saves) = (0, 0);
            for text in from.lines() {
                let ask: Value = serde_json::from_str(&text.unwrap()).unwrap();
                let result = match ask["method"].as_str().unwrap() {
                    "ui.inspect" => {
                        polls += 1;
                        // Clean, then two strokes in quick succession, then two more, then saved.
                        let (rev, dirty) = [
                            (1, false),
                            (2, true),
                            (3, true),
                            (3, true),
                            (3, true),
                            (4, true),
                            (4, true),
                            (5, true),
                            (5, true),
                            (5, false),
                        ][(polls - 1).min(9)];
                        if polls == 12 {
                            return;
                        }
                        json!({"session": {"active": 1, "documents": [
                            {"index": 0, "path": "other.psd", "revision": 9, "dirty": true},
                            {"index": 1, "path": "a.pcraft", "revision": rev, "dirty": dirty}]}})
                    }
                    "app.save" => {
                        saves += 1;
                        if saves == 2 {
                            writeln!(to, "{}", json!({"id": ask["id"], "ok": false, "error": "no"})).unwrap();
                            continue;
                        }
                        RgbaImage::from_pixel(2, 2, Rgba([7, 8, 9, 255]))
                            .save(out.join(ask["params"]["path"].as_str().unwrap()))
                            .unwrap();
                        json!({})
                    }
                    m => panic!("unexpected {m}"),
                };
                writeln!(to, "{}", json!({"id": ask["id"], "ok": true, "result": result})).unwrap();
            }
        });
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let mut line = Line { from: BufReader::new(stream.try_clone().unwrap()), to: stream, id: 0 };
        let seen = std::sync::Mutex::new(vec![]);
        let (_keep, requests) = mpsc::channel();
        watch(&mut line, &PHOTO, &root.join("art"), &root, &requests, &|e| {
            seen.lock().unwrap().push(match e {
                Event::Draft { file, image } => {
                    format!("draft {file} {}", image.get_pixel(0, 0)[0])
                }
                Event::Settled { file } => format!("settled {file}"),
                Event::OnSave => "no picture".into(),
                _ => "other".into(),
            });
        })
        .unwrap();
        let draft = "draft art/a.pcraft 7";
        assert_eq!(*seen.lock().unwrap(), [draft, "no picture", draft, "settled art/a.pcraft"]);
        assert!(!root.join("draft-3.png").exists(), "drafts are cleaned up");
    }

    // The rest talk to the real programs and pass quietly where those are not installed.

    #[test]
    fn new_documents_are_the_size_of_the_print_area() {
        let temp = Temp::new("test-new").unwrap();
        for e in [&PHOTO, &VECTOR] {
            if e.cli().is_none() {
                eprintln!("{} is not installed, skipped", e.name);
                continue;
            }
            let path = temp.0.join(format!("new.{}", e.native));
            e.create(&path, vec2(30.48, 40.64)).unwrap();
            let img = read(&path, 3600).unwrap();
            assert!(img.width() == 3600 && img.height().abs_diff(4800) <= 1, "{}: {:?}", e.name, img.dimensions());
            assert!(img.pixels().all(|p| p[3] == 0), "{} documents start clear", e.name);
        }
    }

    #[test]
    fn a_psd_mockup_takes_the_design() {
        if PHOTO.cli().is_none() {
            eprintln!("{} is not installed, skipped", PHOTO.name);
            return;
        }
        let temp = Temp::new("test-psd").unwrap();
        let psd = temp.0.join("shirt.psd");
        let mut c = PHOTO.tool().unwrap();
        c.args(["run", "--new", r##"{"width":400,"height":400,"background":"white"}"##]);
        c.args(["--cmd", "layer.new.layer", "--params", r#"{"name":"Design"}"#]);
        c.args(["--cmd", "edit.fill", "--params", r##"{"contents":"color","color":"#808080"}"##]);
        c.args(["--cmd", "layer.smartObjects.convertToSmartObject", "--out"]).arg(&psd);
        finish(c, "PhotoCraft").unwrap();
        let out = temp.0.join("out.png");
        fill_psd(&psd, None, &RgbaImage::from_pixel(400, 400, Rgba([200, 20, 30, 255])), &out).unwrap();
        let img = art::read_native(&out, 0).unwrap();
        assert_eq!(img.dimensions(), (400, 400));
        assert_eq!(img.get_pixel(200, 200), &Rgba([200, 20, 30, 255]));
        assert!(fill_psd(&psd, Some("Sleeve"), &RgbaImage::new(4, 4), &out).unwrap_err().contains("no smart object"));
    }
}

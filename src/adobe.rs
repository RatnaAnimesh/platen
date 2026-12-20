//! Photoshop and Illustrator.
//!
//! Both run scripts sent from outside: through Apple events on a Mac, through COM on Windows. A small
//! helper that comes with the system, `osascript` or `cscript`, carries each question in and its answer
//! out, and the script in `adobe/inside.jsx` answers the way the ArtCraft editors do. So everything in
//! `link` works the same from there on, even when the app was already open.

use crate::link::{BUSY, Editor, Event, Line, PHOTOSHOP, Temp, quiet, watch};
use crate::{art, print, products};
use image::{RgbaImage, imageops};
use serde_json::{Value, json};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const INSIDE: &str = include_str!("adobe/inside.jsx");
const MAC: &str = include_str!("adobe/mac.applescript");
const WINDOWS: &str = include_str!("adobe/windows.js");
const DENIED: &str = "macOS does not let Platen work with it. Allow that in System Settings, Privacy & Security, \
                      Automation";

/// Adobe gives every year's version a folder of its own. The newest is used, and a beta only if it is alone.
pub fn app(editor: &Editor) -> Option<PathBuf> {
    let chosen = editor.home.read().unwrap().clone();
    let root = if cfg!(target_os = "macos") {
        PathBuf::from("/Applications")
    } else {
        PathBuf::from(std::env::var_os("PROGRAMFILES")?).join("Adobe")
    };
    let named = |p: &PathBuf| p.exists() && p.file_name().is_some_and(|n| n.to_string_lossy().contains(editor.name));
    chosen.filter(named).or_else(|| newest(&root, editor))
}

fn newest(root: &Path, editor: &Editor) -> Option<PathBuf> {
    let names = |dir: &Path| -> Vec<String> {
        let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
        all.map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    };
    let start = format!("Adobe {}", editor.name);
    let mut found: Vec<(u32, PathBuf)> = vec![];
    for dir in names(root) {
        // "2026", "CC 2019" or "(Beta)", but not the "Elements" or "Lightroom" that others are called.
        let Some(rest) = dir.strip_prefix(&start).map(str::trim) else { continue };
        if !rest.is_empty() && !rest.starts_with(|c: char| c == 'C' || c == '(' || c.is_ascii_digit()) {
            continue;
        }
        let year = rest.rsplit(' ').next().and_then(|y| y.parse().ok()).unwrap_or(0);
        let dir = root.join(&dir);
        let app = if cfg!(windows) {
            [format!("{}.exe", editor.bin), format!("Support Files/Contents/Windows/{}.exe", editor.bin)]
                .iter()
                .map(|p| dir.join(p))
                .find(|p| p.is_file())
        } else {
            names(&dir).iter().find(|n| n.starts_with(&start) && n.ends_with(".app")).map(|n| dir.join(n))
        };
        found.extend(app.map(|a| (year, a)));
    }
    found.into_iter().max().map(|(_, app)| app)
}

/// An app that answers questions. Dropping this ends the helper, never the app.
struct Script {
    helper: Child,
    line: Line<BufReader<ChildStdout>, ChildStdin>,
}

impl Drop for Script {
    fn drop(&mut self) {
        let _ = self.helper.kill();
        let _ = self.helper.wait();
    }
}

/// The AppleScript half that names the app, which is started if it is not running.
fn talk(app: &Path) -> String {
    let app = app.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "on evaluate(code)\ntell application \"{app}\" to return do javascript code\nend evaluate\n\
         on come_forward()\ntell application \"{app}\" to activate\nend come_forward\n\
         on alive()\nreturn application \"{app}\" is running\nend alive\n"
    )
}

/// `who` is the AppleScript half on a Mac, and the name of the COM class on Windows.
fn command(who: &str, inside: &str, temp: &Path) -> Result<Command, String> {
    let fill = |s: &str| s.replace("BUSY", BUSY).replace("DENIED", DENIED);
    if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/osascript");
        c.arg("-e").arg(fill(MAC) + who).arg(inside);
        return Ok(c);
    }
    let files = [("inside.jsx", inside.to_string()), ("carry.js", fill(WINDOWS))].map(|(name, text)| {
        let path = temp.join(name);
        std::fs::write(&path, text).map(|()| path).map_err(|e| e.to_string())
    });
    let [inside, carry] = files;
    let windows = PathBuf::from(std::env::var_os("SYSTEMROOT").unwrap_or("C:\\Windows".into()));
    let mut c = quiet(&windows.join("System32/cscript.exe"));
    c.args(["//nologo", "//E:JScript"]).arg(carry?).arg(who).arg(inside?);
    Ok(c)
}

impl Script {
    fn start(editor: &Editor, app: &Path, temp: &Path) -> Result<Self, String> {
        let who = if cfg!(windows) { format!("{}.Application", editor.bin) } else { talk(app) };
        Self::run(command(&who, INSIDE, temp)?)
    }

    fn run(mut c: Command) -> Result<Self, String> {
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut helper = c.spawn().map_err(|e| format!("could not start {}: {e}", c.get_program().display()))?;
        let (to, from) = (helper.stdin.take().unwrap(), BufReader::new(helper.stdout.take().unwrap()));
        Ok(Self { helper, line: Line { from, to, id: 0 } })
    }

    /// Ask for something that matters, so give an app that is still starting a minute to get ready.
    fn insist(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        let start = Instant::now();
        loop {
            match self.line.ask(method, params.clone()) {
                Err(e) if e == BUSY && start.elapsed() < Duration::from_secs(60) => {
                    std::thread::sleep(Duration::from_secs(1));
                }
                other => return other,
            }
        }
    }
}

pub fn create(editor: &Editor, path: &Path, cm: glam::Vec2, title: &str) -> Result<(), String> {
    let app = editor.app().ok_or_else(|| format!("{} is not installed", editor.name))?;
    let temp = Temp::new("new")?;
    let script = Script::start(editor, &app, &temp.0)?;
    page(script, path, cm, title).map_err(|e| format!("{}: {e}", editor.name))
}

fn page(mut script: Script, path: &Path, cm: glam::Vec2, title: &str) -> Result<(), String> {
    let path = std::path::absolute(path).unwrap_or(path.into());
    let (px, points) = ((cm / products::INCH * print::DPI).round(), cm / products::INCH * 72.0);
    let params = json!({"path": path.to_string_lossy(), "name": title, "dpi": print::DPI, "px": px.to_array(), "points": points.to_array()});
    script.insist("document.new", &params)?;
    if path.is_file() { Ok(()) } else { Err(format!("it did not write {}", path.display())) }
}

pub fn follow(
    editor: &'static Editor,
    app: &Path,
    dir: &Path,
    first: &Path,
    requests: &mpsc::Receiver<PathBuf>,
    tell: &dyn Fn(Event),
) -> Result<(), String> {
    let temp = Temp::new("link")?;
    let open = json!({"path": first.to_string_lossy()});
    let script = Script::start(editor, app, &temp.0).and_then(|mut s| s.insist("app.open", &open).map(|_| s));
    match script {
        Ok(mut s) => {
            tell(Event::Linked);
            watch(&mut s.line, editor, &dir.join("art"), &temp.0, requests, tell)
        }
        // Opening it as a double click would needs nobody's permission, and then saving still shows.
        Err(e) => {
            editor.hand_over(app, first)?;
            tell(Event::OnSave);
            Err(format!("{}: {e}. Until then, changes show here when you save", editor.name))
        }
    }
}

/// Put a design into a mockup's smart object, in Photoshop itself.
pub fn fill_psd(app: &Path, psd: &Path, layer: Option<&str>, design: &RgbaImage, out: &Path) -> Result<(), String> {
    let temp = Temp::new("psd")?;
    let script = Script::start(&PHOTOSHOP, app, &temp.0)?;
    fill(script, &temp.0, psd, layer, design, out).map_err(|e| format!("{}: {e}", psd.display()))
}

fn fill(
    mut script: Script,
    temp: &Path,
    psd: &Path,
    layer: Option<&str>,
    design: &RgbaImage,
    out: &Path,
) -> Result<(), String> {
    let name = format!("{}.{}", temp.file_name().unwrap_or_default().to_string_lossy(), art::extension(psd));
    let (copy, png, done) = (temp.join(&name), temp.join("design.png"), temp.join("out.png"));
    std::fs::copy(psd, &copy).map_err(|e| e.to_string())?;
    let size = script.insist("mockup.open", &json!({"path": copy.to_string_lossy(), "layer": layer}))?;
    let [w, h, dpi] = [0, 1, 2].map(|i| size[i].as_f64().unwrap_or_default() as f32);
    if !(1.0..=30_000.0).contains(&w) || !(1.0..=30_000.0).contains(&h) {
        return Err("Photoshop did not say how large its smart object is".into());
    }
    // As large as it fits, in the middle, on a sheet the size of what it replaces: then nothing moves.
    let k = (w / design.width() as f32).min(h / design.height() as f32);
    let [dw, dh] = [design.width(), design.height()].map(|v| ((v as f32 * k).round() as u32).max(1));
    let mut sheet = RgbaImage::new(w as u32, h as u32);
    let at = |room: u32, size: u32| (i64::from(room) - i64::from(size)) / 2;
    let (x, y) = (at(sheet.width(), dw), at(sheet.height(), dh));
    imageops::replace(&mut sheet, &art::resize(design, dw, dh), x, y);
    print::write_png(&png, &sheet, dpi)?;
    let params = json!({"name": name, "design": png.to_string_lossy(), "out": done.to_string_lossy()});
    script.insist("mockup.fill", &params)?;
    std::fs::copy(done, out).map(|_| ()).map_err(|e| format!("{}: {e}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::ILLUSTRATOR;

    #[test]
    fn the_newest_finished_version_is_found() {
        let temp = Temp::new("test-apps").unwrap();
        let make = |folder: &str, app: &str| {
            let dir = temp.0.join(folder);
            std::fs::create_dir_all(dir.join("Support Files/Contents/Windows")).unwrap();
            std::fs::create_dir_all(dir.join(format!("{app}.app"))).unwrap();
            std::fs::write(dir.join("Photoshop.exe"), "").unwrap();
            std::fs::write(dir.join("Support Files/Contents/Windows/Illustrator.exe"), "").unwrap();
        };
        let found = |e: &Editor| newest(&temp.0, e).map(|p| p.strip_prefix(&temp.0).unwrap().to_owned());
        make("Adobe Photoshop Elements 2027", "Adobe Photoshop Elements Editor");
        make("Adobe Photoshop Lightroom 9", "Adobe Photoshop Lightroom");
        assert_eq!(found(&PHOTOSHOP), None);
        make("Adobe Photoshop (Beta)", "Adobe Photoshop (Beta)");
        assert!(found(&PHOTOSHOP).unwrap().starts_with("Adobe Photoshop (Beta)"));
        make("Adobe Photoshop CC 2019", "Adobe Photoshop CC 2019");
        make("Adobe Photoshop 2026", "Adobe Photoshop 2026");
        make("Adobe Photoshop 2025", "Adobe Photoshop 2025");
        make("Adobe Illustrator 2026", "Adobe Illustrator");
        let (photoshop, illustrator) = if cfg!(windows) {
            ("Photoshop.exe", "Support Files/Contents/Windows/Illustrator.exe")
        } else {
            ("Adobe Photoshop 2026.app", "Adobe Illustrator.app")
        };
        assert_eq!(found(&PHOTOSHOP).unwrap(), Path::new("Adobe Photoshop 2026").join(photoshop));
        assert_eq!(found(&ILLUSTRATOR).unwrap(), Path::new("Adobe Illustrator 2026").join(illustrator));
    }

    // The rest run inside.jsx for real, through the system's own helper, against the app in fake.js. Only the
    // last step, from the helper into Adobe's program, is not covered.

    #[cfg(any(target_os = "macos", windows))]
    use fake::*;

    #[cfg(any(target_os = "macos", windows))]
    mod fake {
        use super::*;

        pub struct Fake(pub Temp, pub &'static Editor);

        impl Fake {
            pub fn new(editor: &'static Editor) -> Self {
                let mut temp = Temp::new("test-fake").unwrap();
                // As `Live::start` does: the apps report real paths.
                temp.0 = crate::link::real(&temp.0).unwrap();
                std::fs::create_dir(temp.0.join("art")).unwrap();
                std::fs::write(temp.0.join("art/a é.psd"), "").unwrap();
                RgbaImage::from_pixel(2, 2, image::Rgba([7, 8, 9, 255])).save(temp.0.join("page.png")).unwrap();
                let f = Self(temp, editor);
                f.state("none: true");
                f
            }

            pub fn state(&self, more: &str) {
                let path = json!(self.0.0.join("art/a é.psd")).to_string().replace('é', "\\u00e9");
                let text = format!("{{app: \"{}\", path: {path}, shown: true, {more}}}", self.1.name);
                // In one go, as the fake may be reading it. Windows then refuses for a moment.
                let (next, state) = (self.0.0.join("next"), self.0.0.join("state.js"));
                std::fs::write(&next, text).unwrap();
                let moved = (0..100).any(|_| {
                    std::fs::rename(&next, &state).is_ok() || {
                        std::thread::sleep(Duration::from_millis(20));
                        false
                    }
                });
                assert!(moved, "{} cannot be replaced", state.display());
            }

            pub fn script(&self) -> Script {
                let inside = format!("var FAKE = {};\n{}\n{INSIDE}", json!(self.0.0), include_str!("adobe/fake.js"));
                assert!(inside.is_ascii(), "Windows would read anything else in some other code page");
                let who = if cfg!(windows) {
                    "Platen.Fake"
                } else {
                    "on evaluate(code)\nreturn run script code in \"JavaScript\"\nend evaluate\n\
                     on come_forward()\nend come_forward\n\
                     on alive()\nreturn true\nend alive\n"
                };
                Script::run(command(who, &inside, &self.0.0).unwrap()).unwrap()
            }

            /// What was done to the app since the last time this was asked.
            pub fn log(&self) -> String {
                let path = self.0.0.join("log.txt");
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let _ = std::fs::remove_file(path);
                text.replace("\r\n", "\n")
            }
        }

        /// On Windows the fake has to be a COM class, and making one takes an administrator: so only where the
        /// checks run on GitHub.
        pub fn ready() -> bool {
            if !cfg!(windows) {
                return true;
            }
            static DONE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
                if std::env::var_os("CI").is_none() {
                    return false;
                }
                let path = std::env::temp_dir().join("platen-fake.wsc");
                let text = r#"<component><registration progid="Platen.Fake" classid="{6b0b2f0e-3c55-4a1e-9d0a-5d8f1f6f7a11}" version="1"/><public><method name="DoJavaScript"><parameter name="code"/></method></public><script language="JScript">function DoJavaScript(code) { return eval(code); }</script></component>"#;
                std::fs::write(&path, text).unwrap();
                let done = Command::new("regsvr32").arg("/s").arg(&path).status().unwrap();
                assert!(done.success(), "could not register the fake: {done}");
                true
            });
            *DONE
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn unsaved_work_shows_once_per_change() {
        if !ready() {
            return;
        }
        std::thread::scope(|threads| {
            for editor in [&PHOTOSHOP, &ILLUSTRATOR] {
                threads.spawn(move || {
                    let fake = Fake::new(editor);
                    let dir = fake.0.0.clone();
                    let mut script = fake.script();
                    let (open, requests) = mpsc::channel::<PathBuf>();
                    let (tell, events) = mpsc::channel();
                    let watcher = std::thread::spawn(move || {
                        watch(&mut script.line, editor, &dir.join("art"), &dir, &requests, &|e| {
                            let _ = tell.send(match e {
                                Event::Draft { file, image } => format!("draft {file} {}", image.get_pixel(0, 0)[0]),
                                Event::Settled { file } => format!("settled {file}"),
                                Event::OnSave => "no picture".into(),
                                Event::Failed(e) => e,
                                _ => "other".into(),
                            });
                        })
                    });
                    let next = || events.recv_timeout(Duration::from_secs(20)).expect("something happens");
                    let calm = || events.recv_timeout(Duration::from_secs(4)).is_err();
                    let draft = "draft art/a é.psd 7";
                    fake.state("saved: true, step: 1");
                    assert!(calm(), "nothing is unsaved");
                    assert_eq!(fake.log(), "");
                    fake.state("saved: false, step: 2");
                    assert_eq!(next(), draft);
                    let png = if editor.name == "Photoshop" { "save png copy\n" } else { "save png24 copy 776%\n" };
                    assert_eq!(fake.log(), png);
                    fake.state("busy: true");
                    assert!(calm(), "someone in the middle of a menu keeps their picture");
                    fake.state("saved: false, step: 2");
                    assert!(calm(), "and the same state is not drawn twice");
                    fake.state("saved: false, step: 3");
                    assert_eq!(next(), draft);
                    fake.state("saved: false, step: 3, shown: false");
                    assert_eq!(next(), draft, "hiding a layer is a change too");
                    fake.state("saved: true, step: 3");
                    assert_eq!(next(), "settled art/a é.psd");
                    fake.log();
                    open.send("/some/where é.psd".into()).unwrap();
                    assert!(calm());
                    assert_eq!(fake.log(), "open /some/where <e9>.psd\nfront fake\n");
                    fake.state("saved: false, step: 4");
                    assert_eq!(next(), draft);
                    drop(open);
                    assert_eq!(next(), "settled art/a é.psd", "without the app, the file is the truth again");
                    watcher.join().unwrap().unwrap();
                });
            }
        });
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_new_page_is_the_size_of_the_print_area() {
        if !ready() {
            return;
        }
        for (editor, made) in [
            (&PHOTOSHOP, "new 3600px 4800px 300 Front rgb clear 1 8 sRGB IEC61966-2.1\nsave psd always\n"),
            (&ILLUSTRATOR, "new rgb 864 1152\nsave ai pdf\n"),
        ] {
            let fake = Fake::new(editor);
            let path = fake.0.0.join("new");
            page(fake.script(), &path, glam::vec2(30.48, 40.64), "Front").unwrap();
            assert_eq!(fake.log(), made);
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_design_takes_the_exact_place_of_the_smart_object() {
        if !ready() {
            return;
        }
        let fake = Fake::new(&PHOTOSHOP);
        let (psd, out) = (fake.0.0.join("mock.psd"), fake.0.0.join("filled.png"));
        std::fs::write(&psd, "").unwrap();
        let red = RgbaImage::from_pixel(10, 10, image::Rgba([255, 0, 0, 255]));
        let go = |layer| fill(fake.script(), &fake.0.0, &psd, layer, &red, &out);
        assert!(go(Some("Sleeve")).unwrap_err().contains("no smart object"));
        assert!(fake.log().ends_with("close a <e9>.psd unsaved\n"));
        go(Some("front")).unwrap();
        let name = format!("{}.psd", fake.0.0.file_name().unwrap().to_string_lossy());
        let log = fake.log();
        let want = format!("placedLayerReplaceContents in {name}\nsave png copy\nclose {name} unsaved\n");
        assert!(log.ends_with(&want), "{log}");
        assert_eq!(art::read_native(&out, 0).unwrap().get_pixel(0, 0).0, [7, 8, 9, 255]);
        let placed = art::read_native(&fake.0.0.join("placed.png"), 0).unwrap();
        assert_eq!(placed.dimensions(), (300, 200));
        assert_eq!([49, 50, 249, 250].map(|x| placed.get_pixel(x, 100)[3]), [0, 255, 255, 0]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn being_refused_by_macos_says_where_to_allow_it() {
        let who = "on evaluate(code)\nerror number -1743\nend evaluate\non come_forward()\nend come_forward\non alive()\nreturn true\nend alive\n";
        let temp = Temp::new("test-denied").unwrap();
        let mut script = Script::run(command(who, INSIDE, &temp.0).unwrap()).unwrap();
        assert_eq!(script.insist("app.open", &json!({})).unwrap_err(), DENIED);
        let gone = who.replace("-1743", "-600").replace("true", "false");
        let mut script = Script::run(command(&gone, INSIDE, &temp.0).unwrap()).unwrap();
        assert!(script.insist("app.open", &json!({})).unwrap_err().contains("closed"));
    }
}

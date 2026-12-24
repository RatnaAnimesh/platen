//! The window. Anything slower than a frame happens on another thread and reports back as a `Msg`.

mod album;
mod bars;
mod desk;
pub mod home;
mod lettering;
mod look;
mod own;
mod pattern;
mod sketch;
mod stage;
mod tag;
#[cfg(test)]
mod tests;
mod trims;
mod wheel;

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, TextureHandle};
use eframe::egui_wgpu::RenderState;
use home::Settings;
use look::Look;
use notify::Watcher;
use platen::art::PREVIEW_MAX;
use platen::export::{self, Want};
use platen::link::{self, Editor, Event, Live};
use platen::products::{Area, Product};
use platen::project::{Dye, History, Item, Layer, Project, art_path, free_name, scene};
use platen::render::{Camera, Canvas, Renderer, Scene, Texture};
use platen::shelf::{self, Art, Shelf};
use platen::update;
use platen::{craft, cutout, designer};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

pub struct Start {
    dir: PathBuf,
    project: Project,
    /// An artwork to put on the project right away.
    art: Option<PathBuf>,
    settings: Settings,
    /// Print the time from launch to a finished frame, then quit.
    bench: Option<Instant>,
    early: Vec<String>,
    post: Post,
    rx: mpsc::Receiver<Msg>,
}

/// How other threads tell the window something. Sending always wakes it, or the news would sit there until
/// the pointer next moves.
#[derive(Clone)]
struct Post {
    tx: mpsc::Sender<Msg>,
    /// Empty until the window opens. Its first frame looks for news anyway.
    window: Arc<OnceLock<egui::Context>>,
}

impl Post {
    fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        if let Some(w) = self.window.get() {
            w.request_repaint();
        }
    }

    /// Have the pool do some work and send the answer.
    fn later(&self, work: impl FnOnce() -> Msg + Send + 'static) {
        let post = self.clone();
        rayon::spawn(move || post.send(work()));
    }
}

impl Start {
    pub fn bench(mut self, since: Option<Instant>) -> Self {
        self.bench = since;
        self
    }

    pub fn art(mut self, file: Option<PathBuf>) -> Self {
        self.art = file;
        self
    }

    /// Opening a window takes the system a while. Meanwhile, read what it is going to show.
    pub fn new(dir: PathBuf, project: Project, settings: Settings) -> Self {
        let (tx, rx) = mpsc::channel();
        let post = Post { tx, window: Arc::default() };
        let product = project.item().product();
        rayon::spawn(move || _ = product.mesh());
        let mut early: Vec<String> =
            project.item().layers.iter().filter(|l| !l.hidden).map(|l| l.file.clone()).collect();
        early.sort();
        early.dedup();
        for file in early.clone() {
            let path = art_path(&dir, &file);
            post.later(move || Msg::Art { file, draft: None, art: read(path.as_deref()) });
        }
        Self { dir, project, art: None, settings, bench: None, early, post, rx }
    }
}

fn read(path: Option<&Path>) -> Result<Art, String> {
    match path {
        None => Err("This file is outside the project folder".into()),
        Some(p) if !p.is_file() => Err("The file is missing from the project folder".into()),
        Some(p) => Art::open(p),
    }
}

enum Msg {
    Art {
        file: String,
        /// The number of a picture of unsaved work; none for what the file says.
        draft: Option<u64>,
        art: Result<Art, String>,
    },
    Texture {
        key: u64,
        texture: Texture,
    },
    Cut {
        key: u64,
        texture: Texture,
    },
    /// New artwork, already copied into the project.
    Added {
        file: String,
        art: Art,
        spot: Spot,
    },
    /// A picture without its background, and the file it was made from.
    CutOut {
        project: PathBuf,
        from: String,
        file: String,
        art: Art,
        inside: bool,
    },
    Made {
        editor: &'static Editor,
        file: String,
        art: Art,
        spot: Spot,
    },
    /// A product built from a recipe, and the one it is the new shape of, if any.
    Built {
        own: Result<platen::own::Own, String>,
        project: PathBuf,
        old: Option<String>,
    },
    GotSculta(Result<(), String>),
    /// How a garment hangs while its pattern is changed, with the number of who sews it.
    Worn(u32, platen::sew::live::Look),
    /// A garment sewn for good, and the product it was till now.
    Sewn(String, Result<(String, platen::own::Own), String>),
    Changed(String),
    Picked {
        paths: Vec<PathBuf>,
        spot: Spot,
    },
    /// A picture to draw a pattern after.
    Under(egui::ColorImage),
    /// A 3D model, made into a product and already in the project's folder.
    Brought {
        own: Result<platen::own::Own, String>,
        project: PathBuf,
    },
    /// The fonts that have every letter of a text.
    Fonts(String, Vec<platen::words::Font>),
    /// A font's name written in it.
    Sample(String, egui::ColorImage),
    /// What the designer thought of, and which time it was asked.
    Sketched(u32, sketch::Sketch, Vec<Texture>),
    /// Pictures and folders of them that somebody likes.
    Liked(Vec<PathBuf>),
    /// How many files there are to look at, and what was seen in some of them.
    Seen(usize, platen::taste::Seen),
    Looked(Result<(), String>),
    OpenProject(PathBuf),
    Located(&'static Editor, PathBuf),
    Link(&'static str, Event),
    /// From an editor inside the window.
    Desk(&'static Editor, platen::desk::Said),
    GotEditor(&'static Editor, Result<(), String>),
    Progress(f32, String),
    Exported(Result<(PathBuf, usize), String>),
    Saved(PathBuf),
    /// Platen has just been opened, and there is a newer version. It is being fetched.
    Found(String),
    Updated(String, PathBuf),
    /// There is nothing newer, or it could not be had.
    NotUpdated(Option<String>),
    Failed(String),
}

/// Where new artwork should go.
#[derive(Clone)]
struct Spot {
    project: PathBuf,
    product: &'static str,
    area: &'static str,
    /// cm from the top middle of the area, where it was dropped.
    at: Option<glam::Vec2>,
    /// Take the place of this layer instead.
    replace: Option<usize>,
}

#[derive(Default)]
struct Slot {
    art: Option<Arc<Art>>,
    thumb: Option<TextureHandle>,
    error: Option<String>,
    /// Unsaved work from an editor, which outranks the file: the number of the picture showing, 0 while the first is on
    /// its way. Pictures are made on other threads, so one can arrive after its work was saved, dropped or overtaken.
    draft: Option<u64>,
    loading: bool,
    again: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Worn,
    Flat,
    Colours,
    Sizes,
    Vector,
    Photo,
    /// The flat pattern of a garment, and the garment being sewn from it.
    Pattern,
    /// Hoodies the designer has thought of.
    Designer,
}

struct Surface {
    canvas: Canvas,
    id: egui::TextureId,
    drawn: Option<Scene>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Turn,
    Pan,
    Move { grab: glam::Vec2, from: glam::Vec2 },
    Size { centre: egui::Pos2, reach: f32, width: f32 },
    Rotate { centre: egui::Pos2, from: f32, angle: f32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkState {
    Opening,
    Live,
    OnSave,
}

struct Toast {
    text: String,
    bad: bool,
    show: Option<PathBuf>,
    at: Instant,
}

pub struct App {
    settings: Settings,
    dir: PathBuf,
    project: Project,
    history: History,
    saved: Project,
    changed: Option<Instant>,
    r: Renderer,
    gpu: RenderState,
    stage: Option<Surface>,
    tiles: Vec<Surface>,
    art: HashMap<String, Slot>,
    /// The picture last shown for a layer, kept up until its next one is ready.
    looks: HashMap<(usize, usize, [u8; 3]), u64>,
    busy: HashSet<u64>,
    cut: (u64, Option<u64>),
    inks: HashMap<(u64, u8), Vec<[u8; 3]>>,
    post: Post,
    rx: mpsc::Receiver<Msg>,
    ctx: egui::Context,
    watcher: Option<notify::RecommendedWatcher>,
    selected: Option<usize>,
    area: &'static str,
    camera: Camera,
    goal: Option<Camera>,
    unfold: f32,
    view: View,
    drag: Drag,
    /// Whether the tag shows how a product of one's own is set up, and a press on it marks where the print goes.
    setup: bool,
    /// Models being made into products.
    bringing: usize,
    recipes: own::Recipes,
    table: pattern::Table,
    book: sketch::Book,
    shelf: album::Shelf,
    case: lettering::Case,
    links: HashMap<&'static str, (Live, LinkState)>,
    /// The editors open inside the window.
    rooms: HashMap<&'static str, desk::Room>,
    /// The editors that turned out not to run in this window, and what they said.
    cannot: HashMap<&'static str, String>,
    /// Those being fetched.
    getting: HashSet<&'static str>,
    /// Asked to close while an editor has unsaved work: whether the person has been told, and said to close anyway.
    closing: Option<bool>,
    /// The editors found on this computer. Looked for again whenever the window is returned to.
    installed: Vec<&'static str>,
    want: Want,
    /// The card with keys and gestures is up.
    help: bool,
    export: Option<(f32, String, Arc<AtomicBool>)>,
    toast: Option<Toast>,
    /// A newer version that is already installed, and where: it starts next time.
    newer: Option<(String, PathBuf)>,
    /// The version the box on opening is about, and whether the person has asked for it.
    offer: Option<(String, bool)>,
    feedback: String,
    look: Look,
    painted: [u8; 3],
    bench: Option<Instant>,
    saw: Option<f32>,
    frames: u32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, start: Start) -> Self {
        let _ = start.post.window.set(cc.egui_ctx.clone());
        cc.egui_ctx.set_fonts(look::fonts());
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let gpu = cc.wgpu_render_state.clone().expect("the window is drawn with wgpu");
        let look = Look::new(start.project.backdrop);
        look.apply(&cc.egui_ctx);
        let mut app = Self {
            r: Renderer::new(&gpu.device, &gpu.queue),
            gpu,
            settings: start.settings,
            history: History::new(&start.project),
            saved: start.project.clone(),
            painted: start.project.backdrop,
            dir: PathBuf::new(),
            project: start.project,
            changed: None,
            stage: None,
            tiles: vec![],
            art: HashMap::new(),
            looks: HashMap::new(),
            busy: HashSet::new(),
            cut: (0, None),
            inks: HashMap::new(),
            post: start.post,
            rx: start.rx,
            ctx: cc.egui_ctx.clone(),
            watcher: None,
            selected: None,
            area: "",
            camera: Camera::default(),
            goal: None,
            unfold: 0.0,
            view: View::Worn,
            drag: Drag::None,
            setup: false,
            bringing: 0,
            recipes: own::Recipes::default(),
            table: pattern::Table::default(),
            book: sketch::Book::default(),
            shelf: album::Shelf::default(),
            case: lettering::Case::default(),
            links: HashMap::new(),
            rooms: HashMap::new(),
            cannot: HashMap::new(),
            getting: HashSet::new(),
            closing: None,
            installed: vec![],
            want: Want::default(),
            help: false,
            export: None,
            toast: None,
            newer: None,
            offer: None,
            feedback: String::new(),
            look,
            bench: start.bench,
            saw: None,
            frames: 0,
        };
        app.look_for_editors();
        if app.bench.is_none() {
            app.stay_up_to_date();
        }
        app.enter(start.dir);
        for file in start.early {
            app.art.entry(file).or_default().loading = true;
        }
        if let Some(path) = start.art {
            let spot = app.spot();
            app.add(vec![path], spot);
        }
        app
    }

    /// Look for a new release now and every ten minutes: a laptop is often opened before its Wi-Fi is back.
    /// A copy that is not a released one stays as it is.
    fn stay_up_to_date(&self) {
        let (Some(have), Some(place)) = (update::RELEASED, update::place()) else { return };
        let (post, mut have) = (self.post.clone(), have.to_string());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500)); // the window comes first
            let mut opening = true;
            loop {
                // Later on, a box would get in the way of work: then there is only the word at the top.
                let found = |new: &str| {
                    if opening {
                        post.send(Msg::Found(new.into()))
                    }
                };
                match update::update(&have, &place, found) {
                    Ok(Some(new)) => {
                        have.clone_from(&new);
                        post.send(Msg::Updated(new, place.clone()));
                    }
                    Ok(None) => post.send(Msg::NotUpdated(None)),
                    Err(e) => return post.send(Msg::NotUpdated(Some(e))),
                }
                opening = false;
                std::thread::sleep(Duration::from_secs(600));
            }
        });
    }

    fn restart(&mut self, place: &Path) {
        if !self.may_leave() {
            return;
        }
        self.save();
        self.offer = None;
        let mac = cfg!(target_os = "macos");
        let mut c = std::process::Command::new(if mac { "/bin/sh".as_ref() } else { place });
        if mac {
            // Two copies open at once leave a second icon in the Dock, so the new one waits until this one is gone.
            // Without -n, macOS may still take this one for running and open nothing.
            c.args(["-c", r#"while kill -0 "$1" 2>/dev/null; do sleep 0.1; done; exec /usr/bin/open -n "$0""#]);
            c.arg(place).arg(std::process::id().to_string());
        }
        match c.spawn() {
            Ok(_) => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => self.fail(format!("Could not start Platen again: {e}. Quit it and open it yourself.")),
        }
    }

    // --- Projects ------------------------------------------------------------------------------

    /// Start working in a project folder; `self.project` is already its content.
    fn enter(&mut self, dir: PathBuf) {
        self.dir = std::path::absolute(&dir).unwrap_or(dir);
        self.history = History::new(&self.project);
        self.saved = self.project.clone();
        self.changed = None;
        self.art.clear();
        self.looks.clear();
        self.links.clear();
        self.rooms.clear();
        self.table.clear();
        self.table.export = false;
        self.open_case();
        self.selected = None;
        self.setup = false;
        self.view = View::Worn;
        self.face(self.item().product().areas[0].name);
        (self.camera, self.goal) = (self.goal.unwrap_or_default(), None);
        self.settings.last = Some(self.dir.clone());
        self.settings.save();
        let (post, art) = (self.post.clone(), self.dir.join("art"));
        let _ = std::fs::create_dir_all(&art);
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            for p in e.into_iter().filter(|e| !e.kind.is_access()).flat_map(|e| e.paths) {
                if let Some(n) = p.file_name() {
                    post.send(Msg::Changed(format!("art/{}", n.to_string_lossy())));
                }
            }
        });
        self.watcher = watcher.and_then(|mut w| w.watch(&art, notify::RecursiveMode::NonRecursive).map(|()| w)).ok();
        if self.watcher.is_none() {
            self.fail(
                "Changes to artwork files will not show by themselves here. Reopen the project to see them.".into(),
            );
        }
    }

    fn open_project(&mut self, opened: Result<(PathBuf, Project), String>) {
        self.save();
        match opened {
            Ok((dir, p)) => {
                self.project = p;
                self.enter(dir);
            }
            Err(e) => self.fail(e),
        }
    }

    fn save(&mut self) {
        if self.project != self.saved {
            match self.project.save(&self.dir) {
                Ok(()) => self.saved = self.project.clone(),
                Err(e) => self.fail(e),
            }
        }
        self.changed = None;
    }

    fn item(&self) -> &Item {
        self.project.item()
    }

    fn product(&self) -> &'static Product {
        self.item().product()
    }

    fn area(&self) -> &'static Area {
        self.product().area(self.area).unwrap_or(&self.product().areas[0])
    }

    /// Turn the product so that an area faces the person, and make it the one new art goes to.
    fn face(&mut self, area: &'static str) {
        self.area = area;
        let a = self.area();
        let mut goal = Camera { yaw: a.yaw, pitch: a.pitch, ..Default::default() };
        // The short way round.
        let turns = ((self.camera.yaw - goal.yaw) / std::f32::consts::TAU).round();
        goal.yaw += turns * std::f32::consts::TAU;
        self.goal = Some(goal);
    }

    fn show_product(&mut self, p: &'static Product) {
        let art = &self.art;
        let seen = |f: &str| art.get(f).and_then(|s| s.art.as_ref()).map_or([0.0, 0.0, 1.0, 1.0], |a| a.study.visible);
        self.project.show(p, seen);
        (self.selected, self.setup) = (None, false);
        let area = p.areas.iter().find(|a| a.name == self.area).unwrap_or(&p.areas[0]);
        self.face(area.name);
    }

    fn select(&mut self, layer: Option<usize>) {
        self.selected = layer.filter(|i| *i < self.item().layers.len());
        if let Some(a) = self.selected.and_then(|i| self.product().area(&self.item().layers[i].area)) {
            self.area = a.name;
        }
    }

    // --- Artwork -------------------------------------------------------------------------------

    fn spot(&self) -> Spot {
        Spot { project: self.dir.clone(), product: self.product().id, area: self.area().name, at: None, replace: None }
    }

    /// Copy files into the project and place them.
    fn add(&mut self, paths: Vec<PathBuf>, spot: Spot) {
        for (n, path) in paths.into_iter().enumerate() {
            let mut spot = spot.clone();
            if n > 0 {
                (spot.at, spot.replace) = (None, None);
            }
            if platen::model::readable(&path) || platen::sculta::readable(&path) {
                self.bring(path, spot.project);
                continue;
            }
            if platen::dxf::readable(&path) {
                self.tailor(pattern::Start::File(path));
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if !link::readable(&path) {
                self.fail(format!("{name} is not a kind of artwork Platen can open"));
                continue;
            }
            self.post.later(move || {
                let art_dir = spot.project.join("art");
                let inside = path.parent().and_then(|p| p.canonicalize().ok()) == art_dir.canonicalize().ok();
                let to = if inside {
                    path.clone()
                } else {
                    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    free_name(&art_dir, &stem, &platen::art::extension(&path))
                };
                // Read before copying, so that a file nobody can open leaves nothing behind.
                let opened = Art::open(&path).and_then(|_| {
                    if !inside {
                        std::fs::copy(&path, &to).map_err(|e| format!("Could not copy {name}: {e}"))?;
                    }
                    Art::open(&to)
                });
                let file = format!("art/{}", to.file_name().unwrap_or_default().to_string_lossy());
                match opened {
                    Ok(art) => Msg::Added { file, art, spot },
                    Err(e) => Msg::Failed(e),
                }
            });
        }
    }

    fn paste(&mut self, image: &egui::ColorImage) {
        let (spot, [w, h]) = (self.spot(), image.resolution());
        let data: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
        self.post.later(move || {
            let path = free_name(&spot.project.join("art"), "Pasted artwork", "png");
            let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, data) else {
                return Msg::Failed("The clipboard picture is damaged".into());
            };
            match platen::print::write_png(&path, &img, 300.0).and_then(|()| Art::open(&path)) {
                Ok(art) => Msg::Added {
                    file: format!("art/{}", path.file_name().unwrap_or_default().to_string_lossy()),
                    art,
                    spot,
                },
                Err(e) => Msg::Failed(e),
            }
        });
    }

    /// Take the plain background off a picture, in a file of its own: the original stays as it is.
    fn cut_out(&mut self, from: &str, inside: bool) {
        let Some(path) = art_path(&self.dir, from) else { return };
        self.say("Removing the background…".into(), None);
        let (project, from) = (self.dir.clone(), from.to_string());
        self.post.later(move || {
            let cut = || {
                let img = link::read(&path, PREVIEW_MAX)?;
                let ground = cutout::ground(&img).ok_or("There is no plain background to remove")?;
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                let to = free_name(&project.join("art"), &format!("{stem} cut out"), "png");
                platen::print::write_png(&to, &cutout::cut(img, ground, inside), 300.0)?;
                let file = format!("art/{}", to.file_name().unwrap_or_default().to_string_lossy());
                Ok::<_, String>((file, Art::open(&to)?))
            };
            match cut() {
                Ok((file, art)) => Msg::CutOut { project: project.clone(), from: from.clone(), file, art, inside },
                Err(e) => Msg::Failed(e),
            }
        });
    }

    /// Put another of a piece of artwork on this product, on the same side or on another.
    fn again(&mut self, n: usize, to: &'static Area) {
        let mut l = self.item().layers[n].clone();
        let seen = self.seen(&l);
        // Words that are typed twice are changed one at a time.
        if let Some(w) = self.project.words.get(&l.file).cloned() {
            l.file = self.free_words();
            self.project.words.insert(l.file.clone(), w);
        }
        if l.area == to.name {
            (l.x, l.y) = (l.x + 2.0, l.y + 2.0);
        } else {
            let (room, size) = (to.size(self.item().large), l.drawn(seen));
            let top = -l.outline(seen, glam::Vec2::ZERO).0.y - size.y / 2.0;
            let k = (room.x / size.x).min(room.y / size.y).min(1.0);
            l.width *= k;
            l.align(seen, glam::vec2(0.0, top.clamp(0.0, (room.y - size.y * k).max(0.0))));
            l.area = to.name.into();
        }
        let item = self.project.item_mut();
        item.layers.push(l);
        let last = item.layers.len() - 1;
        self.select(Some(last));
        if self.view == View::Worn {
            self.face(to.name);
        }
    }

    fn place(&mut self, file: String, art: Art, spot: &Spot, whole: bool) {
        if spot.project != self.dir {
            return; // the person has moved on to another project
        }
        // A garment of one's own goes by another name once it has been sewn for good.
        let here = || self.item().own.is_some().then_some(self.project.current);
        let Some(i) = self.project.items.iter().position(|i| i.product == spot.product).or_else(here) else {
            return;
        };
        let item = &mut self.project.items[i];
        let Some(area) = item.product().area(spot.area) else {
            return;
        };
        let aspect = art.study.height as f32 / art.study.width as f32;
        let seen = art.study.visible;
        match spot.replace.and_then(|n| item.layers.get_mut(n)) {
            Some(l) => {
                // Same place, same printed height.
                let (middle, tall) = (glam::vec2(l.x, l.y), l.height());
                l.width = if aspect > 0.0 { tall / aspect } else { l.width };
                (l.file, l.aspect, l.x, l.y) = (file.clone(), aspect, middle.x, middle.y);
                l.prep.swaps.clear();
            }
            None => {
                let mut l = item.place(&file, aspect, seen, area);
                if whole {
                    // Drawn for this print area, so it covers it exactly.
                    let room = area.size(item.large);
                    (l.width, l.x, l.y) = (room.x, 0.0, room.y / 2.0);
                } else if let Some(at) = spot.at {
                    let half = l.drawn(seen).y / 2.0;
                    l.align(seen, at - glam::vec2(0.0, half));
                }
                item.layers.push(l);
            }
        }
        let last = item.layers.len() - 1;
        self.took(file, art, None);
        if i == self.project.current {
            self.select(Some(spot.replace.unwrap_or(last)));
            if self.view == View::Worn && spot.at.is_none() {
                self.face(area.name);
            }
        }
    }

    /// Artwork has been read: keep it, with a small picture for the tag.
    fn took(&mut self, file: String, art: Art, draft: Option<u64>) {
        let small = platen::art::fit(&art.image, 420);
        let size = [small.width() as usize, small.height() as usize];
        let picture = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
        let thumb = self.ctx.load_texture(&file, picture, Default::default());
        let slot = self.art.entry(file).or_default();
        (slot.thumb, slot.error, slot.draft) = (Some(thumb), None, draft);
        slot.art = Some(Arc::new(art));
    }

    /// Read a layer's file again, or for the first time.
    fn load(&mut self, file: &str) {
        let path = art_path(&self.dir, file);
        let slot = self.art.entry(file.into()).or_default();
        if slot.loading {
            slot.again = true;
            return;
        }
        // A change to a file that is already open arrives while it is still being written.
        let wait = if slot.art.is_some() && !self.project.words.contains_key(file) { 60 } else { 0 };
        (slot.loading, slot.again) = (true, false);
        let file = file.to_string();
        self.post.later(move || {
            std::thread::sleep(Duration::from_millis(wait));
            Msg::Art { file, draft: None, art: read(path.as_deref()) }
        });
    }

    fn known(&self, file: &str) -> Option<&Arc<Art>> {
        self.art.get(file)?.art.as_ref()
    }

    fn seen(&self, l: &Layer) -> [f32; 4] {
        self.known(&l.file).map_or([0.0, 0.0, 1.0, 1.0], |a| a.study.visible)
    }

    /// The scene for an item in one colour. Whatever is not ready yet is asked for and follows soon.
    fn scene(&mut self, item: &Item, dye: &Dye, camera: Camera) -> Scene {
        let which = self.project.current;
        let ground = item.ground(dye);
        let mut keys: Vec<Option<u64>> = vec![];
        for (n, l) in item.layers.iter().enumerate() {
            if l.hidden {
                keys.push(None);
                continue;
            }
            if !self.art.contains_key(&l.file) {
                self.load(&l.file);
            }
            let spot = (which, n, dye.rgb);
            if let Some(art) = self.known(&l.file).cloned() {
                let key = art.key(l, ground);
                if self.r.has_art(key) {
                    self.looks.insert(spot, key);
                } else if self.busy.len() < 3 && self.busy.insert(key) {
                    let l = l.clone();
                    self.post.later(move || Msg::Texture { key, texture: art.texture(&l, ground) });
                }
            }
            keys.push(self.looks.get(&spot).copied());
        }
        let ready = |l: &Layer| keys[item.layers.iter().position(|o| std::ptr::eq(o, l))?];
        let mut s = scene(item, camera, ready);
        (s.color, s.heather) = (dye.rgb, dye.heather);
        if item.product().id == "sticker" {
            s.cut = self.sticker(item);
        }
        s
    }

    fn sticker(&mut self, item: &Item) -> Option<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        for l in item.layers.iter().filter(|l| !l.hidden) {
            (self.known(&l.file)?.stamp, (l.x * 50.0) as i32, (l.y * 50.0) as i32).hash(&mut h);
            ((l.width * 50.0) as i32, (l.angle * 10.0) as i32).hash(&mut h);
        }
        let key = h.finish();
        if item.layers.is_empty() {
            return None;
        }
        if self.cut.1 != Some(key) && self.cut.0 == 0 {
            self.cut.0 = key;
            let art: HashMap<String, Arc<Art>> =
                item.layers.iter().filter_map(|l| Some((l.file.clone(), self.known(&l.file)?.clone()))).collect();
            let item = item.clone();
            self.post.later(move || {
                let cut = export::sticker_cut(&item, |l| art.get(&l.file).cloned());
                Msg::Cut { key, texture: platen::art::texture(&cut) }
            });
        }
        self.cut.1
    }

    /// A layer's inks before any are swapped. Finding them takes a moment, so they are remembered.
    fn inks(&mut self, l: &Layer) -> Vec<[u8; 3]> {
        let Some(art) = self.known(&l.file).cloned() else {
            return vec![];
        };
        let n = l.prep_for(&art.study).inks;
        self.inks.entry((art.stamp, n)).or_insert_with(|| art.palette(l)).clone()
    }

    // --- Editors -------------------------------------------------------------------------------

    fn look_for_editors(&mut self) {
        self.installed = link::EDITORS.iter().filter(|e| e.app().is_some()).map(|e| e.name).collect();
    }

    fn has(&self, e: &Editor) -> bool {
        self.installed.contains(&e.name)
    }

    /// Whether it can be opened here, inside the window or out of it.
    fn offers(&self, e: &Editor) -> bool {
        self.inside(e).is_some() || self.has(e)
    }

    fn edit(&mut self, editor: &'static Editor, file: &str) {
        match self.inside(editor) {
            Some(_) => self.open_inside(editor, file),
            None => self.edit_outside(editor, file),
        }
    }

    /// In the editor's own window.
    fn edit_outside(&mut self, editor: &'static Editor, file: &str) {
        let Some(path) = art_path(&self.dir, file) else {
            return;
        };
        if let Some((live, _)) = self.links.get(editor.name)
            && live.open(path)
        {
            return;
        }
        let post = self.post.clone();
        let tell = move |e| {
            post.send(Msg::Link(editor.name, e));
        };
        match Live::start(editor, &self.dir, Path::new(file), tell) {
            Ok(live) => {
                self.links.insert(editor.name, (live, LinkState::Opening));
            }
            Err(e) => self.fail(e),
        }
    }

    /// A blank document the size of the print area, opened in its editor and already on the garment.
    fn create(&mut self, editor: &'static Editor) {
        let spot = self.spot();
        let room = self.area().size(self.item().large);
        let name = format!("{} {}", self.project.name, spot.area.to_lowercase());
        if editor.adobe {
            self.say(format!("Opening {}…", editor.name), None); // it can take half a minute to start
        }
        let inside = self.inside(editor).is_some();
        self.post.later(move || {
            let kind = if inside { craft::kind(editor) } else { editor.native };
            let path = free_name(&spot.project.join("art"), &name, kind);
            let made = if inside {
                std::fs::write(&path, craft::blank(editor, room)).map_err(|e| format!("{}: {e}", path.display()))
            } else {
                editor.create(&path, room)
            };
            match made.and_then(|()| Art::open(&path)) {
                Ok(art) => Msg::Made {
                    editor,
                    file: format!("art/{}", path.file_name().unwrap_or_default().to_string_lossy()),
                    art,
                    spot,
                },
                Err(e) => Msg::Failed(e),
            }
        });
    }

    fn linked(&mut self, name: &'static str, e: Event) {
        match e {
            Event::Linked => {
                if let Some(l) = self.links.get_mut(name) {
                    l.1 = LinkState::Live;
                }
            }
            Event::OnSave => {
                let Some(l) = self.links.get_mut(name) else { return };
                match std::mem::replace(&mut l.1, LinkState::OnSave) {
                    LinkState::Opening => {
                        self.say(format!("{name} was already open, so changes show here each time you save."), None);
                    }
                    LinkState::Live => self.say(format!("Changes from {name} now show here when you save."), None),
                    LinkState::OnSave => {}
                }
            }
            Event::Draft { file, image } => {
                let Some(l) = self.links.get_mut(name) else { return };
                l.1 = LinkState::Live;
                self.art.entry(file.clone()).or_default().draft.get_or_insert(0);
                static DRAFTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                let stamp = DRAFTS.fetch_add(1, Ordering::Relaxed);
                let vector = link::is_vector(Path::new(&file));
                self.post.later(move || Msg::Art { file, draft: Some(stamp), art: Ok(Art::new(image, vector, stamp)) });
            }
            Event::Settled { file } => self.settle(&file),
            Event::Closed => {
                self.links.remove(name);
            }
            Event::Failed(e) => self.fail(e),
        }
    }

    fn settle(&mut self, file: &str) {
        if let Some(s) = self.art.get_mut(file) {
            s.draft = None;
        }
        self.load(file);
    }

    // --- Leaving -------------------------------------------------------------------------------

    fn start_export(&mut self) {
        if self.wait_for_tailor() {
            return;
        }
        self.save();
        let stop = Arc::new(AtomicBool::new(false));
        self.export = Some((0.0, "Starting".into(), stop.clone()));
        let (post, gpu) = (self.post.clone(), self.gpu.clone());
        let (project, dir, want) = (self.project.clone(), self.dir.clone(), self.want);
        std::thread::spawn(move || {
            let out = free_name(&dir.join("Exports"), &project.name, "");
            let mut r = Renderer::new(&gpu.device, &gpu.queue);
            let mut step = |done: f32, what: &str| {
                post.send(Msg::Progress(done, what.into()));
                !stop.load(Ordering::Relaxed)
            };
            let files = export::run(&project, &mut Shelf::new(&dir), &mut r, want, &out, &mut step);
            if files.is_err() {
                let _ = std::fs::remove_dir_all(&out); // half an export is worse than none
            }
            post.send(Msg::Exported(files.map(|f| (out, f.len()))));
        });
    }

    fn fill_psd(&mut self) {
        let (dir, item, area, name) = (self.dir.clone(), self.item().clone(), self.area(), self.project.name.clone());
        let post = self.post.clone();
        // Not on the pool: the dialog stays up as long as the person likes.
        std::thread::spawn(move || {
            let Some(psd) = rfd::FileDialog::new()
                .set_title("Choose a PSD mockup")
                .add_filter("Photoshop", &["psd", "psb"])
                .pick_file()
            else {
                return;
            };
            let filled = || -> Result<PathBuf, String> {
                let design = platen::print::compose(&item, area, &item.color, &mut Shelf::new(&dir), 200.0)?;
                let out_dir = dir.join("Exports");
                std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
                let stem = psd.file_stem().unwrap_or_default().to_string_lossy();
                let out = free_name(&out_dir, &format!("{name} - {stem}"), "png");
                link::fill_psd(&psd, None, &design, &out)?;
                Ok(out)
            };
            post.send(filled().map_or_else(Msg::Failed, Msg::Saved));
        });
        self.say("Filling the mockup. It is saved with your exports.".into(), None);
    }

    /// Ask for files without holding up the window.
    fn pick(&self, title: &str, spot: Spot) {
        let (post, title) = (self.post.clone(), title.to_string());
        std::thread::spawn(move || {
            let many = spot.replace.is_none();
            let d = rfd::FileDialog::new().set_title(title).add_filter("Artwork", &link::extensions());
            let paths = if many { d.pick_files() } else { d.pick_file().map(|f| vec![f]) };
            if let Some(paths) = paths {
                post.send(Msg::Picked { paths, spot });
            }
        });
    }

    fn pick_project(&self) {
        let post = self.post.clone();
        std::thread::spawn(move || {
            if let Some(d) = rfd::FileDialog::new()
                .set_title("Choose a Platen project folder")
                .set_directory(home::root())
                .pick_folder()
            {
                post.send(Msg::OpenProject(d));
            }
        });
    }

    fn pick_editor(&self, editor: &'static Editor) {
        let post = self.post.clone();
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new().set_title(format!("Where is {}?", editor.name)).pick_file() {
                post.send(Msg::Located(editor, p));
            }
        });
    }

    fn say(&mut self, text: String, show: Option<PathBuf>) {
        self.toast = Some(Toast { text, bad: false, show, at: Instant::now() });
    }

    fn fail(&mut self, text: String) {
        self.toast = Some(Toast { text, bad: true, show: None, at: Instant::now() });
    }

    // --- Every frame ---------------------------------------------------------------------------

    fn listen(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Art { file, draft, art } => {
                    let slot = self.art.entry(file.clone()).or_default();
                    let again = draft.is_none() && std::mem::take(&mut slot.again);
                    if draft.is_none() {
                        slot.loading = false;
                    }
                    let wanted = match (draft, slot.draft) {
                        (Some(new), Some(showing)) => new > showing,
                        (new, showing) => new == showing, // the file, and no unsaved work to outrank it
                    };
                    if wanted {
                        match art {
                            Ok(a) => self.took(file.clone(), a, draft),
                            Err(e) => slot.error = Some(e),
                        }
                    }
                    if again {
                        self.load(&file);
                    }
                }
                Msg::Texture { key, texture } => {
                    self.busy.remove(&key);
                    self.r.set_art(key, &texture);
                }
                Msg::Cut { key, texture } => {
                    self.r.set_art(key, &texture);
                    self.cut = (0, Some(key));
                }
                Msg::Added { file, art, spot } => self.place(file, art, &spot, false),
                Msg::CutOut { project, from, file, art, inside } => {
                    if project == self.dir {
                        self.took(file.clone(), art, None);
                        let all = self.project.items.iter_mut().flat_map(|i| &mut i.layers);
                        all.filter(|l| l.file == from).for_each(|l| l.file.clone_from(&file));
                        let more = if inside {
                            "Undo brings it back."
                        } else {
                            "Is some left in the letters? Undo, then “Holes too”."
                        };
                        self.say(format!("Background removed. {more}"), None);
                    }
                }
                Msg::Made { editor, file, art, spot } => {
                    let here = spot.project == self.dir;
                    self.place(file.clone(), art, &spot, true);
                    if here {
                        self.edit(editor, &file);
                    }
                }
                Msg::Changed(file) => {
                    let stale = self.art.get(&file).is_some_and(|s| {
                        let now = art_path(&self.dir, &file).map(|p| shelf::stamp(&p));
                        s.draft.is_none() && s.art.as_ref().map(|a| a.stamp) != now
                    });
                    if stale && self.redrawn(&file) {
                        self.load(&file);
                    }
                }
                Msg::Picked { paths, spot } => self.add(paths, spot),
                Msg::Under(picture) => self.put_under(picture),
                Msg::Brought { own, project } => self.brought(own, &project),
                Msg::Built { own, project, old } => self.built(own, &project, old),
                Msg::GotSculta(done) => self.got_sculta(done),
                Msg::Worn(n, look) => self.worn(n, look),
                Msg::Sewn(old, done) => self.sewn(old, done),
                Msg::Fonts(text, fonts) => self.got_fonts(text, fonts),
                Msg::Sample(name, picture) => self.got_sample(name, picture),
                Msg::Sketched(round, sketch, seen) => self.sketched(round, sketch, &seen),
                Msg::Liked(paths) => self.show_pictures(paths),
                Msg::Seen(of, seen) => self.saw_some(of, seen),
                Msg::Looked(done) => self.looked(done),
                Msg::OpenProject(dir) if self.may_leave() => self.open_project(home::open(&dir)),
                Msg::OpenProject(_) => {}
                Msg::Located(editor, path) => {
                    editor.set_home(&path);
                    *self.settings.place(editor) = Some(path);
                    self.settings.save();
                    self.look_for_editors();
                    if !self.has(editor) {
                        self.fail(format!("That does not look like {}", editor.name));
                    }
                }
                Msg::Link(name, e) => self.linked(name, e),
                Msg::Desk(editor, said) => self.said(editor, said),
                Msg::GotEditor(editor, done) => self.got_editor(editor, done),
                Msg::Progress(done, what) => {
                    if let Some(e) = &mut self.export {
                        (e.0, e.1) = (done, what);
                    }
                }
                Msg::Exported(result) => {
                    let stopped = self.export.take().is_some_and(|e| e.2.load(Ordering::Relaxed));
                    match result {
                        Ok((dir, n)) => self.say(format!("Exported {n} files"), Some(dir)),
                        Err(_) if stopped => self.say("Export stopped".into(), None),
                        Err(e) => self.fail(e),
                    }
                }
                Msg::Saved(path) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.say(format!("Saved {name}"), Some(path));
                }
                Msg::Found(version) => self.offer = Some((version, false)),
                Msg::Updated(version, place) => {
                    if self.offer.as_ref().is_some_and(|o| o.1) {
                        self.restart(&place);
                    }
                    self.newer = Some((version, place));
                }
                Msg::NotUpdated(why) => {
                    let wanted = self.offer.take().is_some_and(|o| o.1);
                    let offline =
                        || "The new version could not be downloaded. Platen tries again in ten minutes".into();
                    if let Some(e) = why.or_else(|| wanted.then(offline)) {
                        self.fail(e);
                    }
                }
                Msg::Failed(e) => self.fail(e),
            }
        }
    }

    fn keys(&mut self, ui: &egui::Ui) {
        let (cmd, shift) = (Modifiers::COMMAND, Modifiers::SHIFT);
        let hit = |m, k| ui.ctx().input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if hit(cmd | shift, Key::Z) || hit(cmd, Key::Y) {
            self.history.redo(&mut self.project);
            self.select(self.selected);
        }
        if hit(cmd, Key::Z) {
            self.history.undo(&mut self.project);
            self.select(self.selected);
        }
        if hit(cmd, Key::O) {
            self.pick("Add artwork", self.spot());
        }
        if hit(cmd, Key::E) && self.export.is_none() {
            self.start_export();
        }
        for (k, v) in
            [(Key::Num1, View::Worn), (Key::Num2, View::Flat), (Key::Num3, View::Colours), (Key::Num4, View::Sizes)]
        {
            if hit(cmd, k) {
                self.view = v;
            }
        }
        let pasted = ui.input(|i| {
            i.events.iter().find_map(|e| if let egui::Event::PasteImage(p) = e { Some(p.clone()) } else { None })
        });
        if let Some(p) = pasted {
            self.paste(&p);
        }
        self.paste_recipe(ui);
        if hit(cmd, Key::Num5) && self.design().is_some() {
            self.open_pattern();
        }
        if hit(cmd, Key::Num6) && designer::suits(self.item()) {
            self.open_designer();
        }
        if ui.ctx().memory(|m| m.focused().is_some()) {
            return; // the keys below belong to whatever has the focus
        }
        if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(t) if t == "?"))) {
            self.help = !self.help;
        }
        if self.view == View::Pattern {
            return self.table_keys(ui);
        }
        if self.view == View::Designer && hit(Modifiers::NONE, Key::Escape) {
            self.view = View::Worn;
        }
        let Some(n) = self.selected else { return };
        if hit(cmd, Key::D) {
            return self.again(n, self.area());
        }
        if hit(Modifiers::NONE, Key::Escape) {
            self.selected = None;
        } else if hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
            self.remove(n);
        } else if let Some(l) = self.project.item_mut().layers.get_mut(n) {
            for (k, x, y) in [
                (Key::ArrowLeft, -1.0, 0.0),
                (Key::ArrowRight, 1.0, 0.0),
                (Key::ArrowUp, 0.0, -1.0),
                (Key::ArrowDown, 0.0, 1.0),
            ] {
                for (m, step) in [(Modifiers::NONE, 0.1), (shift, 1.0)] {
                    if hit(m, k) {
                        (l.x, l.y) = (l.x + x * step, l.y + y * step);
                    }
                }
            }
        }
    }

    fn remove(&mut self, n: usize) {
        let which = self.project.current;
        self.project.item_mut().layers.remove(n);
        self.looks.retain(|k, _| k.0 != which);
        self.selected = None;
    }

    /// Note changes for undo, and save shortly after the last one.
    fn rest(&mut self, ctx: &egui::Context) {
        let quiet = ctx.input(|i| !i.pointer.any_down()) && !ctx.egui_wants_keyboard_input();
        if quiet {
            self.catch_up();
            self.history.note(&self.project);
            self.finish();
        }
        if self.project != self.saved {
            const WAIT: Duration = Duration::from_millis(400);
            let since = self.changed.get_or_insert_with(Instant::now).elapsed();
            if since > WAIT && quiet {
                self.save();
            } else {
                ctx.request_repaint_after(WAIT);
            }
        }
        // Textures of looks long gone.
        if self.frames.is_multiple_of(240) {
            let used: HashSet<u64> = self.looks.values().copied().chain(self.cut.1).chain(self.book.films()).collect();
            self.r.keep_art(|k| used.contains(&k));
        }
    }
}

impl eframe::App for App {
    /// Also runs while another window covers this one, when nothing is drawn: an editor's news and
    /// unsaved changes do not wait.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.listen();
        self.letter();
        self.rest(ctx);
        if let Some(t) = self.bench {
            self.measure(t);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.frames += 1;
        if self.painted != self.project.backdrop {
            self.painted = self.project.backdrop;
            self.look = Look::new(self.painted);
            self.look.apply(ui.ctx());
        }
        if ui.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.look_for_editors();
        }
        self.keys(ui);
        let full = ui.max_rect();
        let room = bars::room(full);
        if self.view == View::Pattern && self.design().is_none() {
            self.view = View::Worn; // undo may have taken the garment away
        }
        if self.view != View::Designer {
            self.book.close();
        } else if !designer::suits(self.item()) {
            self.view = View::Worn;
        }
        if self.view == View::Pattern {
            self.pattern(ui, full);
            self.header(ui, full, room);
            self.tag(ui, full);
        } else if self.view.editor().is_some() {
            self.stage(ui, full, Self::beside(full));
            self.desks(ui, full, frame);
            self.header(ui, full, room);
        } else {
            self.stage(ui, full, room);
            self.bars(ui, full, room);
            self.tag(ui, full);
            self.desks(ui, full, frame);
        }
        self.toast(ui, full);
        self.offer_update(ui);
        self.show_help(ui);
        self.ask_to_close(ui);
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        self.look.paper.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        self.save();
        if self.shelf.open {
            self.keep_album();
        }
    }
}

impl App {
    /// Called before each frame, so the one it speaks of is already on its way to the screen.
    fn measure(&mut self, started: Instant) {
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        if self.frames == 1 && self.saw.is_none() {
            self.saw = Some(ms);
        }
        let empty = self.item().layers.iter().all(|l| l.hidden);
        let drawn = self.stage.as_ref().and_then(|s| s.drawn.as_ref());
        let ready = drawn.is_some_and(|s| empty || !s.decals.is_empty());
        if ready || ms > 5000.0 {
            let first = self.saw.unwrap_or(f32::NAN);
            println!(
                "window {first:.0} ms, product {}",
                if ready { format!("{ms:.0} ms") } else { "never: is the window covered?".into() }
            );
            self.bench = None;
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.ctx.request_repaint();
    }
}

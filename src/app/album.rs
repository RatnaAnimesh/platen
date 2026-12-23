//! Pictures somebody likes, shown to the Designer: giving them to it, seeing them again, and taking them back.

use super::look::{choose, ring, small, solid, strong};
use super::{App, Msg, View, home};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use egui::accesskit::Role;
use platen::eye::Eye;
use platen::taste::{self, Album, Say, Seen, Taste};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct Shelf {
    /// Read when the Designer is first opened.
    album: Option<Album>,
    /// What the pictures come to, unless they are put aside.
    pub taste: Option<Arc<Taste>>,
    leanings: Vec<&'static str>,
    looking: Option<Looking>,
    /// Shown while it was looking at others.
    waiting: Vec<PathBuf>,
    /// The pictures are up instead of hoodies.
    pub open: bool,
    /// Asked to forget them all, once.
    sure: bool,
    small: HashMap<usize, egui::TextureHandle>,
}

struct Looking {
    done: usize,
    of: usize,
    missed: usize,
    /// How many pictures there were before.
    had: usize,
    /// What it looks with has to be fetched first.
    fetch: bool,
    stop: Arc<AtomicBool>,
}

impl Shelf {
    #[cfg(test)]
    pub fn album(&self) -> &Album {
        self.album.as_ref().unwrap()
    }

    #[cfg(test)]
    pub fn looking(&self) -> bool {
        self.looking.is_some()
    }
}

/// `n` of something, in words.
fn count(n: usize) -> String {
    if n == 1 { "1 picture".into() } else { format!("{n} pictures") }
}

/// "a", "a and b", "a, b and c".
fn listed(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_lowercase(),
        [more @ .., last] => format!("{} and {}", more.join(", "), last).to_lowercase(),
    }
}

impl App {
    pub fn open_album(&mut self) {
        if self.shelf.album.is_none() {
            self.shelf.album = Some(Album::open(&home::root().join("taste.json")));
            self.reconsider();
        }
    }

    pub fn keep_album(&mut self) {
        if let Some(Err(e)) = self.shelf.album.as_ref().map(|a| a.save(&home::root().join("taste.json"))) {
            self.fail(e);
        }
    }

    /// Something about the pictures has changed.
    fn reconsider(&mut self) {
        let Some(a) = &self.shelf.album else { return };
        self.shelf.taste = Taste::of(&a.pictures).map(Arc::new);
        self.shelf.leanings = self.shelf.taste.as_ref().map(|t| t.leanings()).unwrap_or_default();
        if a.aside {
            self.shelf.taste = None;
        }
    }

    /// Look at pictures, and at what is in folders, without keeping anybody waiting.
    pub fn show_pictures(&mut self, paths: Vec<PathBuf>) {
        self.open_album();
        self.shelf.open = true;
        if self.shelf.looking.is_some() {
            return self.shelf.waiting.extend(paths);
        }
        let Some(album) = &self.shelf.album else { return };
        let (stop, had, known) = (Arc::new(AtomicBool::new(false)), album.pictures.len(), album.files.clone());
        let (tools, post, stopped) = (home::tools(), self.post.clone(), stop.clone());
        let eye = Eye::find(&tools);
        self.shelf.looking = Some(Looking { done: 0, of: 0, missed: 0, had, fetch: eye.is_none(), stop });
        std::thread::spawn(move || {
            let look = || -> Result<(), String> {
                let all = taste::find(&paths);
                if all.is_empty() {
                    return Err(
                        "There are no pictures in there. Platen can look at PNG, JPEG, WebP, TIFF and GIF".into()
                    );
                }
                let files: Vec<_> = all.into_iter().filter(|f| !known.contains(&platen::shelf::stamp(&f.0))).collect();
                if files.is_empty() {
                    return Ok(());
                }
                let eye = Eye::open(&eye.map_or_else(|| Eye::get(&tools), Ok)?)?;
                post.send(Msg::Seen(files.len(), Seen::default()));
                taste::go_through(&files, &eye, |seen| {
                    post.send(Msg::Seen(files.len(), seen));
                    !stopped.load(Ordering::Relaxed)
                });
                Ok(())
            };
            post.send(Msg::Looked(look()));
        });
    }

    pub fn saw_some(&mut self, of: usize, seen: Seen) {
        let (Some(l), Some(a)) = (&mut self.shelf.looking, &mut self.shelf.album) else { return };
        (l.done, l.of, l.missed, l.fetch) = (l.done + seen.files.len(), of, l.missed + seen.missed, false);
        a.add(seen);
    }

    pub fn looked(&mut self, done: Result<(), String>) {
        let Some(l) = self.shelf.looking.take() else { return };
        self.keep_album();
        self.reconsider();
        let new = self.shelf.album.as_ref().map_or(0, |a| a.pictures.len()) - l.had;
        match done {
            Err(e) => self.fail(e),
            Ok(()) => {
                let missed =
                    if l.missed > 0 { format!(" {} could not be opened.", count(l.missed)) } else { String::new() };
                let lean = listed(&self.shelf.leanings[..self.shelf.leanings.len().min(3)]);
                let said = match (new, lean.as_str()) {
                    (0, _) => format!("Nothing new in there.{missed}"),
                    (n, "") => format!("Looked at {}.{missed}", count(n)),
                    (n, lean) => format!("Looked at {}. You lean to {lean}.{missed}", count(n)),
                };
                self.say(said, None);
            }
        }
        let waiting = std::mem::take(&mut self.shelf.waiting);
        if !waiting.is_empty() {
            self.show_pictures(waiting);
        } else if new > 0 {
            self.back_to_hoodies();
        }
    }

    fn back_to_hoodies(&mut self) {
        (self.shelf.open, self.shelf.sure) = (false, false);
        self.shelf.small.clear();
        if self.view == View::Designer {
            self.others();
        }
    }

    fn close_album(&mut self) {
        self.keep_album();
        self.reconsider();
        self.back_to_hoodies();
    }

    fn pick_pictures(&self, folder: bool) {
        let post = self.post.clone();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new();
            let paths = if folder {
                d.set_title("Choose a folder of pictures you like").pick_folder().map(|f| vec![f])
            } else {
                d.set_title("Choose pictures you like").add_filter("Pictures", &taste::KINDS).pick_files()
            };
            if let Some(paths) = paths {
                post.send(Msg::Liked(paths));
            }
        });
    }

    fn ask_for_pictures(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (name, folder) in [("Choose a folder…", true), ("Choose pictures…", false)] {
                if ui.button(name).clicked() {
                    self.pick_pictures(folder);
                }
            }
        });
    }

    fn progress(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        let Some(l) = &self.shelf.looking else { return };
        let what = match l {
            Looking { fetch: true, .. } => "Getting what it looks with: 50 MB, only this once…".into(),
            Looking { of: 0, .. } => "Opening…".into(),
            Looking { done, of, .. } => format!("Looking at {} of {of}…", (done + 1).min(*of)),
        };
        ui.label(small(&look, what));
        ui.add(egui::ProgressBar::new(l.done as f32 / l.of.max(1) as f32).desired_height(6.0).fill(look.ink));
        if ui.button("Stop").clicked() {
            l.stop.store(true, Ordering::Relaxed);
        }
    }

    /// In the Designer's tag: whose taste it goes by.
    pub fn taste_tag(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        ui.label(RichText::new("Your taste").font(strong(15.0)));
        if self.shelf.looking.is_some() {
            return self.progress(ui);
        }
        let Some(album) = &mut self.shelf.album else { return };
        let liked = album.liked();
        if album.pictures.is_empty() {
            ui.label(small(
                &look,
                "Drop pictures you like on the window, or a whole folder: hoodies, art, screenshots of a page full of \
                 them. It works out what you go for. They stay on this computer.",
            ));
            return self.ask_for_pictures(ui);
        }
        let mut aside = album.aside;
        choose(ui, &look, &mut aside, &[(false, "Mine"), (true, "Anybody's")]);
        let lean = listed(&self.shelf.leanings);
        let from = format!("From {} you like", count(liked));
        ui.label(small(&look, if lean.is_empty() { format!("{from}.") } else { format!("{from}: {lean}.") }));
        if aside != album.aside {
            album.aside = aside;
            self.keep_album();
            self.reconsider();
            self.others();
        }
        if ui.button("See or add pictures…").clicked() {
            self.shelf.open = true;
        }
    }

    /// The tag while the pictures are up.
    pub fn album_tag(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        ui.label(RichText::new("Your taste").font(strong(22.0)));
        if self.shelf.looking.is_some() {
            return self.progress(ui);
        }
        let Some(album) = &self.shelf.album else { return };
        let (all, liked) = (album.pictures.len(), album.liked());
        ui.label(small(
            &look,
            format!(
                "You like {liked} of these {}. Press one if you would never wear it, and again to leave it out.",
                count(all)
            ),
        ));
        ui.add_space(6.0);
        if solid(ui, &look, "Design from these").clicked() {
            return self.close_album();
        }
        ui.add_space(6.0);
        ui.label(small(&look, "Drop more on the window, or a whole folder. Only what is new is looked at."));
        self.ask_for_pictures(ui);
        ui.add_space(6.0);
        let text = if self.shelf.sure { "Yes, forget them all" } else { "Forget them all…" };
        if ui.button(text).clicked() {
            if self.shelf.sure {
                self.shelf.album = Some(Album::default());
                return self.close_album();
            }
            self.shelf.sure = true;
        }
        if self.shelf.sure {
            ui.label(small(&look, "Your own files stay where they are."));
        }
    }

    /// The pictures, side by side.
    pub fn album(&mut self, ui: &mut Ui, room: Rect) {
        const SIDE: f32 = 118.0;
        const GAP: f32 = 12.0;
        let look = self.look;
        let shelf = &mut self.shelf;
        let Some(album) = &mut shelf.album else { return };
        let n = album.pictures.len();
        if n == 0 {
            let font = FontId::proportional(15.0);
            let text = if shelf.looking.is_some() { "Looking…" } else { "Drop pictures you like here" };
            ui.painter().text(room.center(), Align2::CENTER_CENTER, text, font, look.soft);
            return;
        }
        let across = ((room.width() + GAP) / (SIDE + GAP)).floor().max(1.0) as usize;
        let left = room.min.x + (room.width() - across as f32 * (SIDE + GAP) + GAP) / 2.0;
        // As pictures come in, one takes the very place of another. egui would take that for a mistake.
        ui.ctx().allow_widget_id_changes_in(room.expand(SIDE + GAP));
        ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            // While it is looking, the newest are in view.
            let area = egui::ScrollArea::vertical()
                .id_salt("album")
                .auto_shrink([false, false])
                .stick_to_bottom(shelf.looking.is_some());
            area.show_rows(ui, SIDE, n.div_ceil(across), |ui, rows| {
                for row in rows {
                    let (line, _) = ui.allocate_exact_size(vec2(room.width(), SIDE), Sense::hover());
                    for i in (row * across..n).take(across) {
                        let at = pos2(left + (i % across) as f32 * (SIDE + GAP), line.min.y);
                        let cell = Rect::from_min_size(at, vec2(SIDE, SIDE));
                        let p = &mut album.pictures[i];
                        let r = ui.interact(cell, ui.scope_id().with(("picture", i)), Sense::click());
                        let (says, next) = match p.say {
                            Say::Like => ("you like it", Say::Never),
                            Say::Never => ("never", Say::Skip),
                            Say::Skip => ("left out", Say::Like),
                        };
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(Role::Button, true, format!("Picture {}: {says}", i + 1))
                        });
                        if !ui.is_rect_visible(cell) {
                            continue;
                        }
                        // Opened when it first comes into view: there can be thousands.
                        let picture = shelf.small.entry(i).or_insert_with(|| {
                            let p = p.small().unwrap_or_else(|| image::RgbaImage::new(1, 1));
                            let size = [p.width() as usize, p.height() as usize];
                            let p = egui::ColorImage::from_rgba_unmultiplied(size, &p);
                            ui.ctx().load_texture(format!("liked {i}"), p, Default::default())
                        });
                        let size = picture.resolution_vec2() * (SIDE / picture.resolution_vec2().max_elem());
                        let on = Rect::from_center_size(cell.center(), size);
                        let tint = if p.say == Say::Like { Color32::WHITE } else { Color32::from_white_alpha(56) };
                        egui::Image::new((picture.id(), size)).corner_radius(5).tint(tint).paint_at(ui, on);
                        if p.say != Say::Like {
                            if p.say == Say::Never {
                                ui.painter()
                                    .line_segment([on.left_bottom(), on.right_top()], Stroke::new(2.0, look.ink));
                            }
                            let word = if p.say == Say::Never { "Never" } else { "Left out" };
                            let text = ui.painter().layout_no_wrap(word.into(), strong(13.0), look.ink);
                            let on = Rect::from_center_size(cell.center(), text.size() + vec2(12.0, 6.0));
                            ui.painter().rect_filled(on, 4, look.paper);
                            ui.painter().galley(on.min + vec2(6.0, 3.0), text, look.ink);
                        }
                        ring(ui, &r, 5);
                        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            p.say = next;
                        }
                    }
                }
            });
        });
    }
}

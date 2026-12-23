//! The Designer tab: hoodies it has thought of, side by side, and what it is asked for.

use super::look::{choose, small, solid, strong};
use super::stage::Rack;
use super::{App, Msg, View, free_name, scene};
use eframe::egui::{Align2, FontId, Rect, RichText, Ui};
use platen::art;
use platen::designer::{self, ASKED, IDEAS, Plan, TONES, Wish, Work};
use platen::products::Method;
use platen::render::{Camera, Texture};
use std::f32::consts::PI;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many it thinks of at a time.
const MANY: usize = 6;

#[derive(Default)]
pub struct Book {
    wish: Wish,
    /// What the next one is drawn from; the first of them all is by chance.
    seed: u64,
    /// How often it has been asked. Answers to an earlier question may still be on their way.
    round: u32,
    /// In the order they are done.
    sketches: Vec<Sketch>,
}

pub struct Sketch {
    idea: usize,
    work: Work,
    films: Vec<u64>,
}

impl Book {
    /// The pictures it needs kept.
    pub fn films(&self) -> impl Iterator<Item = u64> {
        self.sketches.iter().flat_map(|s| s.films.iter().copied())
    }

    #[cfg(test)]
    pub fn ready(&self) -> bool {
        self.sketches.len() == MANY
    }

    /// Its pictures are large, and drawn again in no time.
    pub fn close(&mut self) {
        self.sketches.clear();
    }
}

/// Draw one, as large as it shows on a screen.
fn sketch(plan: &Plan, seed: u64) -> Result<(Sketch, Vec<Texture>), String> {
    static FILMS: AtomicU64 = AtomicU64::new(1);
    let work = designer::draw(plan, seed);
    let film = |p: &designer::Print| {
        // About 9 dots a centimetre: a hoodie is some 110 cm across, in a picture of up to 920.
        let wide = (p.size.x * 9.0).clamp(64.0, 1800.0) as u32;
        Ok(art::texture(&art::read_svg(p.svg.as_bytes(), None, wide)?))
    };
    let seen = work.prints.iter().map(film).collect::<Result<_, String>>()?;
    let films = work.prints.iter().map(|_| FILMS.fetch_add(1, Ordering::Relaxed)).collect();
    Ok((Sketch { idea: plan[0].into(), work, films }, seen))
}

/// So many ideas on each time, which comes past every one of them before any returns.
const STRIDE: u64 = 7;
const _: () =
    assert!(!(IDEAS.len() as u64).is_multiple_of(STRIDE), "a prime that goes into it would only ever find some");

impl App {
    pub fn open_designer(&mut self) {
        (self.view, self.selected, self.setup) = (View::Designer, None, false);
        if self.book.seed == 0 {
            let now = std::time::UNIX_EPOCH.elapsed().map_or(1, |t| t.as_millis() as u64);
            self.book.seed = now;
        }
        self.open_album();
        if self.book.sketches.is_empty() {
            self.think();
        }
    }

    /// Six more.
    pub fn others(&mut self) {
        self.book.seed += MANY as u64;
        self.think();
    }

    fn think(&mut self) {
        self.book.round += 1;
        self.book.sketches.clear();
        let (round, wish, first) = (self.book.round, self.book.wish, self.book.seed);
        let (post, taste) = (self.post.clone(), self.shelf.taste.clone());
        rayon::spawn(move || {
            let plans: Vec<(Plan, u64)> = if let Some(t) = taste {
                t.choose(wish, first, MANY)
            } else {
                // Anybody's taste, about anything, means a little of everything.
                let one = |seed: u64| {
                    let idea = wish[0].or(Some((seed * STRIDE % IDEAS.len() as u64) as u8));
                    (designer::think([idea, wish[1], wish[2]], seed), seed)
                };
                (first..first + MANY as u64).map(one).collect()
            };
            for (plan, seed) in plans {
                post.later(move || {
                    sketch(&plan, seed).map_or_else(Msg::Failed, |(s, seen)| Msg::Sketched(round, s, seen))
                });
            }
        });
    }

    pub fn sketched(&mut self, round: u32, s: Sketch, seen: &[Texture]) {
        if round != self.book.round || self.view != View::Designer {
            return; // asked for something else since, or gone elsewhere
        }
        for (key, film) in s.films.iter().zip(seen) {
            self.r.set_art(*key, film);
        }
        self.book.sketches.push(s);
    }

    pub fn sketches(&mut self, ui: &mut Ui, full: Rect, room: Rect) {
        let look = self.look;
        ui.painter().rect_filled(full, 0.0, look.paper);
        let rack = Rack::new(room, MANY);
        let mut worn = None;
        for i in 0..self.book.sketches.len() {
            let s = &self.book.sketches[i];
            let mut item = self.item().clone();
            s.work.dress(&mut item, |n| s.films[n].to_string());
            let name = format!("{} on {}", IDEAS[s.idea], item.color.name.to_lowercase());
            let r = rack.press(ui, i, &name);
            // From the side with most on it. It turns round for whoever points at it.
            let yaw = item.product().area(s.work.side()).map_or(0.0, |a| a.yaw);
            let turn = ui.ctx().animate_bool_with_time(r.id.with("turn"), r.hovered() || r.has_focus(), 0.7);
            let turn = turn * turn * (3.0 - 2.0 * turn);
            let camera = Camera { yaw: yaw + 0.22 + turn * PI, zoom: 1.13, ..Default::default() };
            let scene = scene(&item, camera, |l| l.file.parse().ok());
            self.tile(ui, &rack, i, &r, scene, (&name, FontId::proportional(15.0)));
            if r.clicked() {
                worn = Some(i);
            }
        }
        if self.book.sketches.is_empty() {
            let font = FontId::proportional(15.0);
            ui.painter().text(room.center(), Align2::CENTER_CENTER, "Drawing…", font, look.soft);
        }
        if let Some(i) = worn {
            self.put_on(i);
        }
    }

    /// Put one on what is on the table. Its films become files like any other artwork.
    fn put_on(&mut self, i: usize) {
        let s = self.book.sketches.remove(i);
        let (art, idea) = (self.dir.join("art"), IDEAS[s.idea]);
        let mut files = vec![];
        for p in &s.work.prints {
            let what = match p.method {
                Method::Dtf => "patch".into(),
                Method::Embroidery => "stitches".into(),
                _ => p.area.to_lowercase(),
            };
            let path = free_name(&art, &format!("{idea} {what}"), "svg");
            if let Err(e) = std::fs::write(&path, &p.svg) {
                return self.fail(format!("{}: {e}", path.display()));
            }
            files.push(format!("art/{}", path.file_name().unwrap_or_default().to_string_lossy()));
        }
        s.work.dress(self.project.item_mut(), |n| files[n].clone());
        self.looks.clear();
        self.view = View::Worn;
        self.face(s.work.side());
        self.say(format!("{idea} it is. Undo brings back what was there."), None);
    }

    pub fn designer_tag(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        ui.label(RichText::new("Designer").font(strong(22.0)));
        let what = self.product().name.to_lowercase().replace("t-shirt", "T-shirt");
        ui.label(small(
            &look,
            format!(
                "Draws on this computer, and never the same thing twice. Point at one to see its other side. Press it to \
                 put it on your {what}, in place of what is there now."
            ),
        ));
        ui.add_space(6.0);
        let other = solid(ui, &look, "Show me others").clicked();
        ui.add_space(8.0);
        self.taste_tag(ui);
        ui.add_space(8.0);
        let mut wish = self.book.wish;
        let any = |word: &'static str, more: &[&'static str]| -> Vec<(Option<u8>, &'static str)> {
            std::iter::once((None, word)).chain((0..).map(Some).zip(more.iter().copied())).collect()
        };
        let asked: [(&str, _); ASKED] = [
            ("About", any("Anything", &IDEAS)),
            ("Cloth", any("Any", &TONES)),
            ("Patches", any("Maybe", &["No", "Yes"])),
        ];
        for (w, (name, options)) in wish.iter_mut().zip(asked) {
            ui.label(RichText::new(name).font(strong(15.0)));
            choose(ui, &look, w, &options);
            ui.add_space(4.0);
        }
        if other || wish != self.book.wish {
            self.book.wish = wish;
            self.others();
        }
    }
}

//! The tag while a pattern is on the table: the numbers of whatever is chosen there.

use super::bars::panel;
use super::home::Length;
use super::look::{Look, chip, choose, mark, small, solid, strong, tick, word};
use super::own::{measure, naming};
use super::pattern::{Pick, Tool};
use super::{App, Msg, wheel};
use eframe::egui::{self, Align, FontId, Layout, RectAlign, RichText, Slider, Ui};
use glam::Vec2;
use platen::export;
use platen::paper;
use platen::project::free_name;
use platen::sew::body::{Form, PEOPLE};
use platen::sew::design::{Design, FABRICS, Fabric, Point, fabric};
use platen::sew::place::Spot;
use platen::study::Level;

const DEGREES: Length = Length::plain("°");
const PERCENT: Length = Length::plain("%");
const ANYWHERE: (f32, f32) = (-400.0, 400.0);

/// One of a longer list.
fn one_of<T: PartialEq + Copy>(ui: &mut Ui, look: &Look, name: &str, now: T, all: &[(T, String)]) -> Option<T> {
    let mut to = now;
    let label = ui.label(small(look, name)).id;
    let text = all.iter().find(|a| a.0 == now).map_or("", |a| &a.1);
    let wide = ui.available_width();
    let r = egui::ComboBox::from_id_salt(name).selected_text(text).width(wide).show_ui(ui, |ui| {
        for (v, text) in all {
            ui.selectable_value(&mut to, *v, text);
        }
    });
    r.response.labelled_by(label);
    (to != now).then_some(to)
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(strong(15.0)));
}

impl App {
    pub fn pattern_tag(&mut self, ui: &mut Ui) {
        let Some(d) = self.design().cloned() else { return };
        // What is half typed belongs to what is chosen, and to nothing else.
        ui.push_id((self.project.current, format!("{:?}", self.table.pick)), |ui| match self.table.pick {
            Pick::None if self.table.tool == Tool::Draw => self.shapes_tag(ui),
            Pick::None => self.garment_tag(ui, &d),
            Pick::Piece(id) => self.piece_tag(ui, &d, id),
            Pick::Edge(id, e) => self.edge_tag(ui, &d, id, e),
            Pick::Point(id, l, n) => self.point_tag(ui, &d, id, l, n),
            Pick::Print(id, n) => self.print_tag(ui, &d, id, n),
            Pick::Seam(n) => self.seam_tag(ui, &d, n),
        });
    }

    /// What is chosen, and the way back from it.
    fn title(&mut self, ui: &mut Ui, text: &str, up: Pick, to: &str) {
        let look = self.look.on_tag();
        ui.horizontal(|ui| {
            let short: String = text.chars().take(16).collect();
            ui.label(RichText::new(short).font(strong(22.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if word(ui, &look, to, FontId::proportional(14.0), false).clicked() {
                    self.table.pick = up;
                }
            });
        });
    }

    // --- The garment ---------------------------------------------------------------------------

    fn garment_tag(&mut self, ui: &mut Ui, d: &Design) {
        let look = self.look.on_tag();
        let which = self.project.current;
        let own_name = self.product().name;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Your garment").font(strong(22.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if solid(ui, &look, "Print on it").clicked() {
                    self.view = super::View::Worn;
                    self.face(self.area().name);
                }
            });
        });
        if let Some(name) = naming(ui, "Product name", own_name, f32::INFINITY) {
            let name = self.project.free_product(&name, which);
            self.project.item_mut().alter(|o| o.name = name);
        }

        heading(ui, "Cloth");
        for (n, f) in d.fabrics.iter().enumerate() {
            ui.push_id(n, |ui| self.fabric_row(ui, d, n, f));
        }
        if d.fabrics.len() < 8 && ui.button("Add a cloth").clicked() {
            self.change(|d| d.fabrics.push(fabric("Cotton jersey 180")));
        }

        heading(ui, "Worn by");
        self.wearer(ui, d);

        heading(ui, "Sizes");
        self.size_row(ui, d);

        heading(ui, "Before you cut");
        let checks = d.checks();
        for (piece, text) in checks.iter().take(5) {
            ui.horizontal_top(|ui| {
                mark(ui, &look, Level::Warn);
                let r = ui.add(egui::Label::new(text).wrap().sense(egui::Sense::click()));
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.take_tool(Tool::Edit);
                    self.table.pick = Pick::Piece(*piece);
                }
            });
        }
        if checks.is_empty() {
            ui.horizontal_top(|ui| {
                mark(ui, &look, Level::Good);
                ui.add(egui::Label::new("Every piece is sewn, and the sides of every seam match.").wrap());
            });
        }
        let l = self.settings.length();
        let lay = paper::lay(d, &[self.product().size_index(&self.item().size)], paper::BOLT);
        let takes = lay.iter().map(|c| format!("{} of “{}”", l.text(c.length), d.fabrics[c.fabric].name));
        let takes = takes.collect::<Vec<_>>().join(", ");
        ui.label(small(
            &look,
            format!("One in size {} takes {takes}, {} wide.", self.item().size, l.text(paper::BOLT)),
        ));
        ui.add_space(4.0);
        if solid(ui, &look, "Export the pattern").clicked() {
            self.export_pattern();
        }
        ui.label(small(&look, "DXF for a cutter, PDF to print at home, cutting layouts and a 3D model."));

        ui.add_space(8.0);
        if ui.button("Remove this product").clicked() {
            self.project.remove(which);
            self.table.clear();
            self.looks.clear(); // they are known by their number
            self.face(self.area().name);
            self.say("Removed. Undo brings it back.".into(), None);
        }
    }

    fn fabric_row(&mut self, ui: &mut Ui, d: &Design, n: usize, f: &Fabric) {
        let look = self.look.on_tag();
        let mut r = None;
        ui.horizontal(|ui| {
            let rgb = f.rgb.unwrap_or(self.item().color.rgb);
            let a = chip(ui, &look, rgb, 24.0, false, &format!("Cloth {}", n + 1));
            let b = word(ui, &look, &f.name, FontId::proportional(15.0), true);
            r = Some(a | b);
        });
        let Some(r) = r else { return };
        panel(&r, RectAlign::LEFT_START, 290.0, |ui| {
            let mut to = f.clone();
            if let Some(name) = naming(ui, "Name of the cloth", &f.name, f32::INFINITY) {
                to.name = name;
            }
            ui.label(small(&look, "Start from"));
            let names: Vec<_> = FABRICS.iter().map(|(n, _)| (*n, *n)).collect();
            let mut like = FABRICS.iter().map(|f| f.0).find(|n| *n == f.name).unwrap_or("");
            if choose(ui, &look, &mut like, &names) {
                to = Fabric { rgb: f.rgb, ..fabric(like) };
            }
            ui.add_space(4.0);
            ui.spacing_mut().slider_width = 110.0;
            ui.add(Slider::new(&mut to.weight, 50.0..=700.0).integer().suffix(" g/m²").text("Weight"));
            ui.add(Slider::new(&mut to.thickness, 0.1..=6.0).max_decimals(1).suffix(" mm").text("Thickness"));
            for (i, name) in ["Stretch across", "Stretch along"].into_iter().enumerate() {
                ui.add(Slider::new(&mut to.stretch[i], 1.0..=100.0).integer().suffix(" %").text(name));
            }
            ui.add(Slider::new(&mut to.shear, 0.0..=100.0).integer().text("Firmness"));
            ui.add(Slider::new(&mut to.stiff, 0.0..=100.0).integer().text("Stiffness"));
            ui.label(small(&look, "Firm cloth does not pull out of square. Stiff cloth makes few, large folds."));
            let mut own = to.rgb.is_some();
            if tick(ui, &look, &mut own, "Its own colour").changed() {
                to.rgb = own.then_some(self.item().color.rgb);
            }
            if let Some(c) = &mut to.rgb {
                wheel::wheel(ui, &look, c);
                wheel::code(ui, c);
            }
            if to != *f {
                self.change(|d| d.fabrics[n] = to);
            }
            let used = d.pieces.iter().any(|p| p.fabric == n);
            if d.fabrics.len() > 1 && !used && ui.button("Remove this cloth").clicked() {
                self.change(|d| {
                    d.fabrics.remove(n);
                    d.pieces.iter_mut().filter(|p| p.fabric > n).for_each(|p| p.fabric -= 1);
                });
                ui.close();
            }
        });
    }

    fn wearer(&mut self, ui: &mut Ui, d: &Design) {
        let look = self.look.on_tag();
        let mut body = d.body;
        let same = |b: &platen::sew::body::Body| platen::sew::body::Body { arms: d.body.arms, ..*b } == d.body;
        let now = match d.body.form {
            Form::Contents => PEOPLE.len(),
            Form::Person => PEOPLE.iter().position(|p| same(&p.1)).unwrap_or(PEOPLE.len() + 1),
        };
        let mut all: Vec<(usize, String)> = PEOPLE.iter().enumerate().map(|(i, p)| (i, p.0.to_string())).collect();
        all.push((PEOPLE.len(), "Nobody: it is a bag".into()));
        if now > PEOPLE.len() {
            all.push((now, "Your own measurements".into()));
        }
        if let Some(i) = one_of(ui, &look, "Wearer", now, &all) {
            body = PEOPLE.get(i).map_or(body, |p| p.1);
            body.form = if i == PEOPLE.len() { Form::Contents } else { Form::Person };
        }
        if body.form == Form::Person {
            let l = self.settings.length();
            let show = |ui: &mut Ui, name: &str, unit: Length, v: &mut f32, range: (f32, f32)| {
                if let Some(to) = measure(ui, &look, name, unit, *v, range) {
                    *v = to;
                }
            };
            ui.horizontal(|ui| {
                show(ui, "Height", l, &mut body.height, (80.0, 220.0));
                show(ui, "Chest", l, &mut body.chest, (45.0, 180.0));
                show(ui, "Waist", l, &mut body.waist, (40.0, 180.0));
            });
            ui.horizontal(|ui| {
                show(ui, "Hips", l, &mut body.hips, (45.0, 180.0));
                show(ui, "Bust", l, &mut body.bust, (0.0, 12.0));
                show(ui, "Arms out", DEGREES, &mut body.arms, (10.0, 88.0));
            });
        }
        if body != d.body {
            self.change(|d| d.body = body);
        }
    }

    fn size_row(&mut self, ui: &mut Ui, d: &Design) {
        let look = self.look.on_tag();
        let sizes: Vec<(&str, &str)> = self.product().sizes.iter().map(|s| (s.name, s.name)).collect();
        let mut now = self.product().sizes[self.product().size_index(&self.item().size)].name;
        if choose(ui, &look, &mut now, &sizes) {
            self.project.item_mut().size = now.into();
        }
        ui.label(small(&look, format!("The table shows {}, the size it is drawn in.", d.sizes[d.base])));
        tick(ui, &look, &mut self.table.every_size, "Show every size on the table");
        let r = ui.button("Change the sizes…");
        panel(&r, RectAlign::LEFT_START, 250.0, |ui| {
            ui.label(small(&look, "Smallest first. How a point moves from one size to the next is set on the point."));
            for (n, name) in d.sizes.iter().enumerate() {
                ui.push_id(n, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(to) = naming(ui, &format!("Name of size {}", n + 1), name, 92.0) {
                            let to = to.trim().to_string();
                            if !to.is_empty() && !d.sizes.contains(&to) {
                                if self.item().size == *name {
                                    self.project.item_mut().size.clone_from(&to);
                                }
                                self.change(|d| d.sizes[n] = to);
                            }
                        }
                        if n == d.base {
                            ui.label(small(&look, "drawn"));
                        } else if word(ui, &look, "Remove", FontId::proportional(14.0), false).clicked() {
                            self.change(|d| {
                                d.sizes.remove(n);
                                d.base -= usize::from(n < d.base);
                            });
                        }
                    });
                });
            }
            if d.sizes.len() < 16 {
                let free = || platen::own::free("New size", |t| d.sizes.iter().any(|s| s == t));
                ui.horizontal(|ui| {
                    if ui.button("Add a smaller").clicked() {
                        self.change(|d| {
                            d.sizes.insert(0, free());
                            d.base += 1;
                        });
                    }
                    if ui.button("Add a larger").clicked() {
                        self.change(|d| d.sizes.push(free()));
                    }
                });
            }
        });
    }

    /// Everything somebody needs to cut and sew it, next to the project's other exports.
    fn export_pattern(&mut self) {
        let (post, dir) = (self.post.clone(), self.dir.join("Exports"));
        let (item, name) = (self.item().clone(), format!("{} pattern", self.product().name));
        self.post.later(move || {
            let out = free_name(&dir, &name, "");
            match export::pattern(&item, &out) {
                Ok(files) => {
                    post.send(Msg::Exported(Ok((out, files.len()))));
                    Msg::Progress(1.0, String::new())
                }
                Err(e) => Msg::Failed(e),
            }
        });
    }

    // --- A piece -------------------------------------------------------------------------------

    fn piece_tag(&mut self, ui: &mut Ui, d: &Design, id: u32) {
        let look = self.look.on_tag();
        let l = self.settings.length();
        let Some(p) = d.piece(id) else { return };
        self.title(ui, &p.name, Pick::None, "Whole garment");
        if let Some(name) = naming(ui, "Name of the piece", &p.name, f32::INFINITY) {
            let name = d.free_name(&name, id);
            // Artwork knows its place by the print area, not by the piece, so it stays.
            self.change(|d| _ = d.piece_mut(id).map(|p| p.name = name));
        }
        let (lo, hi) = p.bounds();
        ui.label(small(&look, format!("{} wide, {} high", l.text(hi.x - lo.x), l.text(hi.y - lo.y))));

        let spots: Vec<_> = Spot::ALL.iter().map(|(s, n)| (*s, n.to_string())).collect();
        if let Some(to) = one_of(ui, &look, "Where it is worn", p.spot, &spots) {
            self.change(|d| d.alter(id, |p| p.spot = to));
        }
        let cloths: Vec<_> = d.fabrics.iter().enumerate().map(|(i, f)| (i, f.name.clone())).collect();
        if let Some(to) = one_of(ui, &look, "Cloth", p.fabric, &cloths) {
            self.change(|d| d.alter(id, |p| p.fabric = to));
        }
        ui.horizontal(|ui| {
            if let Some(to) = measure(ui, &look, "Sideways", l, p.slide.x, (-60.0, 60.0)) {
                self.change(|d| d.alter(id, |p| p.slide.x = to));
            }
            if let Some(to) = measure(ui, &look, "Up", l, p.slide.y, (-80.0, 80.0)) {
                self.change(|d| d.alter(id, |p| p.slide.y = to));
            }
            if let Some(to) = measure(ui, &look, "Off the body", l, p.out, (-5.0, 60.0)) {
                self.change(|d| d.alter(id, |p| p.out = to));
            }
        });
        ui.label(small(&look, "Where it starts before it is sewn. The cloth does the rest."));
        ui.horizontal(|ui| {
            if let Some(to) = measure(ui, &look, "Allowance", l, p.margin, (0.0, 10.0)) {
                self.change(|d| d.alter(id, |p| p.margin = to));
            }
            if let Some(to) = measure(ui, &look, "Grain", DEGREES, p.grain, (-180.0, 180.0)) {
                self.change(|d| d.alter(id, |p| p.grain = to));
            }
        });

        ui.add_space(4.0);
        if let Some(twin) = p.twin.and_then(|t| d.piece(t)) {
            ui.label(format!("Whatever you change here changes on “{}” too.", twin.name));
            let other = twin.id;
            if ui.button("Let the two differ").clicked() {
                self.change(|d| {
                    d.pieces.iter_mut().filter(|p| p.id == id || p.id == other).for_each(|p| p.twin = None)
                });
            }
        } else if p.even || p.symmetric() {
            let mut even = p.even;
            if tick(ui, &look, &mut even, "Change both halves together").changed() {
                self.change(|d| _ = d.piece_mut(id).map(|p| p.even = even));
            }
        }

        heading(ui, "Where it is printed");
        let names: Vec<(usize, &str)> = p.prints.iter().enumerate().map(|(n, q)| (n, q.name.as_str())).collect();
        let mut n = usize::MAX;
        if choose(ui, &look, &mut n, &names) {
            self.take_tool(Tool::Edit);
            self.table.pick = Pick::Print(id, n);
        }
        if p.prints.len() < 4 && ui.button("Add a print area").clicked() {
            let taken = |t: &str| d.pieces.iter().flat_map(|p| &p.prints).any(|q| q.name == t);
            let mut name = p.name.clone();
            if let Some(c) = name.get_mut(..1) {
                c.make_ascii_uppercase();
            }
            let print = p.print(&platen::own::free(&name, taken));
            self.change(|d| _ = d.piece_mut(id).map(|p| p.prints.push(print)));
            self.table.pick = Pick::Print(id, p.prints.len());
        }

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (text, mirror) in [("Copy", false), ("Mirrored copy", true)] {
                if ui.button(text).clicked() {
                    let mut new = None;
                    self.change(|d| new = d.copy(id, mirror));
                    self.table.pick = new.map_or(Pick::None, Pick::Piece);
                }
            }
            if d.pieces.len() > 1 && ui.button("Remove").clicked() {
                self.remove_picked();
            }
        });
    }

    // --- Parts of a piece ----------------------------------------------------------------------

    fn edge_tag(&mut self, ui: &mut Ui, d: &Design, id: u32, e: usize) {
        let look = self.look.on_tag();
        let l = self.settings.length();
        let Some((p, (line, a, b))) = d.piece(id).and_then(|p| Some((p, p.ends(e)?))) else { return };
        self.title(
            ui,
            if line.is_some() { "Line" } else { "Edge" },
            Pick::Piece(id),
            &format!("All of “{}”", short(&p.name)),
        );
        ui.label(format!("{} long", l.text(p.length(e))));
        let q = p.list(line)[a];
        if let Some(to) = measure(ui, &look, "Elastic", PERCENT, q.elastic * 100.0, (20.0, 200.0)) {
            self.change(|d| d.alter(id, |p| p.list_mut(line)[a].elastic = to / 100.0));
        }
        ui.label(small(&look, "Below 100% elastic gathers the edge to that much of its length."));
        let mut hem = !q.raw;
        if line.is_none() && tick(ui, &look, &mut hem, "Hem it where nothing is sewn on").changed() {
            self.change(|d| d.alter(id, |p| p.list_mut(line)[a].raw = !hem));
        }
        let straight = q.after == Vec2::ZERO && p.list(line)[b].before == Vec2::ZERO;
        ui.horizontal_wrapped(|ui| {
            if ui.button(if straight { "Make it a curve" } else { "Make it straight" }).clicked() {
                let third = if straight { (p.list(line)[b].at - q.at) / 3.0 } else { Vec2::ZERO };
                self.change(|d| {
                    d.alter(id, |p| {
                        let list = p.list_mut(line);
                        (list[a].after, list[b].before) = (third, -third);
                    });
                });
            }
            if ui.button("Add a point").clicked() {
                self.change(|d| d.split(id, e, 0.5));
                self.table.pick = Pick::Point(id, line, a + 1);
            }
        });
        if let Some(n) = line {
            let now = &p.lines[n];
            let mut hole = now.hole;
            if now.closed && tick(ui, &look, &mut hole, "Cut this shape out").changed() {
                self.change(|d| d.alter(id, |p| p.lines[n].hole = hole));
            }
            if ui.button("Remove this line").clicked() {
                self.remove_picked();
            }
        }
        let sewn: Vec<usize> = (0..d.seams.len())
            .filter(|n| [d.seams[*n].a, d.seams[*n].b].iter().any(|r| (r.piece, r.edge) == (id, e)))
            .collect();
        heading(ui, "Seams");
        if sewn.is_empty() {
            ui.label(small(&look, "Nothing is sewn to it."));
        }
        for n in sewn {
            let s = &d.seams[n];
            let other = if (s.a.piece, s.a.edge) == (id, e) { &s.b } else { &s.a };
            let name = d.piece(other.piece).map_or("", |p| &p.name);
            ui.push_id(n, |ui| {
                if ui.button(format!("{} to “{name}”", l.text(d.run_length(other)))).clicked() {
                    self.take_tool(Tool::Sew);
                    self.table.pick = Pick::Seam(n);
                }
            });
        }
        if ui.button("Sew it to something").clicked() {
            self.take_tool(Tool::Sew);
            self.start_seam((id, e, 0.0));
        }
    }

    fn point_tag(&mut self, ui: &mut Ui, d: &Design, id: u32, line: Option<usize>, n: usize) {
        let look = self.look.on_tag();
        let l = self.settings.length();
        let Some(p) = d.piece(id) else { return };
        self.title(ui, "Point", Pick::Piece(id), &format!("All of “{}”", short(&p.name)));
        let q: Point = p.list(line)[n];
        ui.horizontal(|ui| {
            for (i, name) in ["Across", "Height"].into_iter().enumerate() {
                if let Some(to) = measure(ui, &look, name, l, q.at[i], ANYWHERE) {
                    let mut at = q.at;
                    at[i] = to;
                    self.change(|d| d.move_point(id, line, n, at));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let corner = q.before == Vec2::ZERO && q.after == Vec2::ZERO;
            if ui.button(if corner { "Round it" } else { "Make it a corner" }).clicked() {
                self.change(|d| d.round_point(id, line, n));
            }
            if ui.button("Remove").clicked() {
                self.remove_picked();
            }
        });
        heading(ui, "For every size up it moves");
        ui.horizontal(|ui| {
            for (i, name) in ["Sideways", "Up"].into_iter().enumerate() {
                if let Some(to) = measure(ui, &look, name, l, q.grow[i], (-20.0, 20.0)) {
                    let mut by = q.grow;
                    by[i] = to;
                    self.change(|d| d.grow_point(id, line, n, by));
                }
            }
        });
        if d.sizes.len() == 1 {
            ui.label(small(&look, "It comes in one size. Add sizes on the tag of the whole garment."));
        }
    }

    fn print_tag(&mut self, ui: &mut Ui, d: &Design, id: u32, n: usize) {
        let look = self.look.on_tag();
        let l = self.settings.length();
        let Some((p, q)) = d.piece(id).and_then(|p| Some((p, p.prints.get(n)?))) else { return };
        self.title(ui, "Print area", Pick::Piece(id), &format!("All of “{}”", short(&p.name)));
        if let Some(name) = naming(ui, "Name of the print area", &q.name, f32::INFINITY) {
            let taken = |t: &str| d.pieces.iter().flat_map(|p| &p.prints).any(|o| o != q && o.name == t);
            let to = platen::own::free(if name.trim().is_empty() { &q.name } else { name.trim() }, taken);
            for l in self.project.item_mut().layers.iter_mut().filter(|l| l.area == q.name) {
                l.area.clone_from(&to);
            }
            self.change(|d| _ = d.piece_mut(id).map(|p| p.prints[n].name = to));
        }
        let mut to = q.clone();
        ui.horizontal(|ui| {
            for (i, name) in ["Print width", "Print height"].into_iter().enumerate() {
                if let Some(v) = measure(ui, &look, name, l, q.size[i], (2.0, 120.0)) {
                    to.size[i] = v;
                }
            }
        });
        ui.horizontal(|ui| {
            for (i, name) in ["Middle", "Top"].into_iter().enumerate() {
                if let Some(v) = measure(ui, &look, name, l, q.top[i], ANYWHERE) {
                    to.top[i] = v;
                }
            }
        });
        tick(ui, &look, &mut to.inside, "On the inside of the cloth");
        if to != *q {
            self.change(|d| _ = d.piece_mut(id).map(|p| p.prints[n] = to));
        }
        if ui.button("Do not print here").clicked() {
            self.remove_picked();
        }
    }

    fn seam_tag(&mut self, ui: &mut Ui, d: &Design, n: usize) {
        let look = self.look.on_tag();
        let l = self.settings.length();
        let s = d.seams[n];
        self.title(ui, "Seam", Pick::None, "Whole garment");
        for r in [&s.a, &s.b] {
            let name = d.piece(r.piece).map_or("", |p| &p.name);
            ui.label(format!("{} of “{name}”", l.text(d.run_length(r))));
        }
        let (a, b) = (d.run_length(&s.a), d.run_length(&s.b));
        let off = (a - b).abs();
        ui.horizontal_top(|ui| {
            let (level, text) = if off > 0.5 {
                (Level::Warn, format!("One side is {} longer. It gathers or stretches.", l.text(off)))
            } else {
                (Level::Good, "Both sides are the same length.".into())
            };
            mark(ui, &look, level);
            ui.add(egui::Label::new(text).wrap());
        });
        ui.label(small(&look, "The two ends with a dot come together."));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Turn one side round").clicked() {
                self.change(|d| d.seams[n].b = d.seams[n].b.turned());
            }
            if ui.button("Unpick").clicked() {
                self.remove_picked();
            }
        });
    }

    /// While drawing: shapes nobody wants to draw by hand.
    fn shapes_tag(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        ui.label(RichText::new("Draw a piece").font(strong(22.0)));
        ui.label("Draw it on the table, without seam allowance: that is added by itself.");
        heading(ui, "Or start from a shape");
        let at = self.sheet(super::pattern::halves(ui.ctx().content_rect()).0).middle();
        ui.horizontal_wrapped(|ui| {
            let corners = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)];
            if ui.button("Rectangle").clicked() {
                self.add_piece(corners.map(|(x, y)| Point::new(at + Vec2::new(x, y))).to_vec());
            }
            if ui.button("Circle").clicked() {
                const K: f32 = 5.523; // the handles that make a curve of four parts round
                let round = [(0.0, -10.0), (10.0, 0.0), (0.0, 10.0), (-10.0, 0.0)].map(|(x, y)| {
                    let (out, way) = (Vec2::new(x, y), Vec2::new(-y, x) / 10.0 * K);
                    Point { before: -way, after: way, ..Point::new(at + out) }
                });
                self.add_piece(round.to_vec());
            }
        });
        ui.label(small(&look, "20 cm across. Change it on the table or by its numbers."));
    }
}

fn short(name: &str) -> String {
    if name.chars().count() > 12 { name.chars().take(11).collect::<String>() + "…" } else { name.into() }
}

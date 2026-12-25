//! The real window, driven by its accessibility tree and by pointer, drawn without a screen.

use super::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use platen::project::SAMPLE;

struct Desk {
    ui: Harness<'static, App>,
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Desk {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("platen-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        home::TEST_ROOT.set(dir.clone());
        let (project_dir, project) = home::sample();
        let mut d = Self { ui: open(project_dir, project, 1.0), dir };
        d.until("the sample is on the shirt", |a| {
            a.stage.as_ref().is_some_and(|s| s.drawn.as_ref().is_some_and(|s| !s.decals.is_empty()))
        });
        d.ui.run_steps(90);
        d
    }

    /// The app saves as it goes, so work on a copy of a project that should stay as it is.
    fn copy_of(&self, project: &Path) -> PathBuf {
        let copy = self.dir.join("shown");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::copy(project.join("project.json"), copy.join("project.json")).unwrap();
        for folder in ["art", platen::own::FOLDER].iter().filter(|f| project.join(f).is_dir()) {
            std::fs::create_dir_all(copy.join(folder)).unwrap();
            for f in std::fs::read_dir(project.join(folder)).unwrap().map(|f| f.unwrap()) {
                std::fs::copy(f.path(), copy.join(folder).join(f.file_name())).unwrap();
            }
        }
        copy
    }

    /// Work happens on other threads, so give it real time. The limit is there to end a hang, not to measure anything:
    /// Windows's runner draws without a graphics card and takes many times as long as the others.
    fn until(&mut self, what: &str, ok: impl Fn(&App) -> bool) {
        let t = Instant::now();
        while !ok(self.ui.state()) {
            assert!(t.elapsed() < Duration::from_secs(180), "waited too long until {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.ui.step();
        }
        self.ui.step();
    }

    fn button<'a>(&'a self, label: &'a str) -> egui_kittest::Node<'a> {
        let all = self.ui.query_all_by_label(label);
        let hit = all.into_iter().find(|n| !matches!(n.accesskit_node().role(), Role::Label | Role::TextRun));
        hit.unwrap_or_else(|| panic!("no button called {label}"))
    }

    fn press(&mut self, label: &str) {
        self.button(label).click();
        self.ui.run_steps(3);
    }

    /// Where a spot on the garment is in the window, cm on the front panel.
    fn spot(&self, at: glam::Vec2) -> egui::Pos2 {
        let a = self.ui.state();
        let s = a.stage.as_ref().unwrap().drawn.as_ref().unwrap();
        let size = self.ui.ctx.content_rect().size();
        let q = a.r.locate(s, size.x / size.y, a.area().panel, at);
        let q = q.unwrap_or_else(|| panic!("{at} on {} is out of sight from {:?}", a.area().panel, s.camera));
        egui::pos2(q.x * size.x, q.y * size.y)
    }

    fn outline(&self) -> (glam::Vec2, glam::Vec2) {
        let a = self.ui.state();
        let l = &a.item().layers[a.selected.unwrap_or(0)];
        let area = a.product().area(&l.area).unwrap();
        let (c, h, _) = l.outline(a.seen(l), area.top * a.item().scale());
        (c, h)
    }

    /// Where a spot of a piece lies on the cutting table, cm from its middle.
    fn table(&self, piece: &str, at: glam::Vec2) -> egui::Pos2 {
        let a = self.ui.state();
        let p = a.design().unwrap().pieces.iter().find(|p| p.name == piece).unwrap();
        a.sheet(pattern::halves(self.ui.ctx.content_rect()).0).at(p.at + at)
    }

    fn click(&mut self, at: egui::Pos2) {
        self.ui.hover_at(at);
        self.ui.step();
        self.ui.drag_at(at);
        self.ui.step();
        self.ui.drop_at(at);
        self.ui.run_steps(2);
    }

    /// Wait until the garment as it is now hangs still, and say how tall it is.
    fn hangs(&mut self) -> f32 {
        // The tailor hears of a change when the window is next drawn.
        self.ui.run_steps(3);
        self.until("it hangs still", |a| {
            let shown = a.table.look.as_ref().filter(|l| !l.moving).and_then(|l| l.design.as_ref());
            shown.is_some_and(|d| a.table.told.as_ref().is_some_and(|t| t.0 == d.stamp()))
        });
        // Not the frame of the picture: that has room to spare, and how much depends on how fast the window is.
        let mesh = &self.ui.state().table.look.as_ref().unwrap().mesh;
        let cloth = mesh.panels.iter().filter(|p| p.name != platen::sew::live::SKIN);
        let drawn = cloth.flat_map(|p| &mesh.indices[p.indices.start as usize..p.indices.end as usize]);
        let (lo, hi) = drawn.fold((f32::MAX, f32::MIN), |(lo, hi), i| {
            let y = mesh.vertices[*i as usize].pos.y;
            (lo.min(y), hi.max(y))
        });
        hi - lo
    }

    fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        self.ui.hover_at(from);
        self.ui.step();
        self.ui.drag_at(from);
        self.ui.step();
        for i in 1..=8 {
            self.ui.hover_at(from + (to - from) * (i as f32 / 8.0));
            self.ui.step();
        }
        self.ui.drop_at(to);
        self.ui.run_steps(3);
    }
}

fn open(dir: PathBuf, project: Project, scale: f32) -> Harness<'static, App> {
    window(Start::new(dir, project, Settings::default()), scale)
}

fn window(start: Start, scale: f32) -> Harness<'static, App> {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.device_descriptor = Arc::new(platen::render::device_descriptor);
    Harness::builder()
        .with_size([1360.0, 860.0])
        .with_pixels_per_point(scale)
        .with_max_steps(400)
        .wgpu_setup(setup.into())
        .build_eframe(move |cc| App::new(cc, start))
}

#[test]
fn the_first_start_is_a_blank_hoodie() {
    let dir = std::env::temp_dir().join(format!("platen-ui-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    home::TEST_ROOT.set(dir.clone());
    let (project_dir, project) = home::resume(None).unwrap();
    let mut d = Desk { ui: open(project_dir, project, 1.0), dir };
    d.until("it is drawn", |a| a.stage.as_ref().is_some_and(|s| s.drawn.is_some()));
    let a = d.ui.state();
    assert_eq!((a.product().id, a.item().layers.len(), a.project.items.len()), ("hoodie", 0, 1));
    assert!(d.ui.query_by_label_contains("Nothing printed here yet").is_some());

    // The first thing to try: somewhere on the ring. The hoodie is nearly white, which has no hue to turn.
    d.press("Colour wheel");
    let r = d.button("Hue").rect();
    let blue = r.center() + egui::vec2(-0.5, 0.866) * (r.width() / 2.0 - 11.0);
    d.drag(blue, blue);
    let [r, g, b] = d.ui.state().item().color.rgb;
    assert!(b > 190 && b - r > 90 && b - g > 40, "a blue one can see: {r} {g} {b}");
}

#[test]
fn artwork_is_moved_sized_turned_and_undone_on_the_cloth() {
    let mut d = Desk::new("drag");
    let (c, half) = d.outline();
    let start = d.ui.state().item().layers[0].clone();
    let (from, to) = (d.spot(c), d.spot(c + glam::vec2(5.0, -4.0)));
    d.drag(from, to);
    let (c2, _) = d.outline();
    assert!((c2 - c - glam::vec2(5.0, -4.0)).length() < 0.5, "it follows the pointer on the cloth: {c} to {c2}");
    assert_eq!(d.ui.state().selected, Some(0));

    let (centre, corner) = (d.spot(c2), d.spot(c2 + half));
    d.drag(corner, centre + (corner - centre) * 0.5);
    let (c3, half3) = d.outline();
    assert!((half3.x / half.x - 0.5).abs() < 0.03 && c3.distance(c2) < 0.05, "{half} to {half3}");

    let corner = d.spot(c3 + half3);
    let out = (corner - centre).normalized();
    let from = centre + out * (corner.distance(centre) + 19.0);
    d.drag(from, centre + egui::emath::Rot2::from_angle(std::f32::consts::FRAC_PI_2) * (from - centre));
    assert!((d.ui.state().item().layers[0].angle - 90.0).abs() < 0.1, "{}", d.ui.state().item().layers[0].angle);

    for _ in 0..3 {
        d.ui.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.ui.run_steps(2);
    }
    assert_eq!(d.ui.state().item().layers[0], start, "three steps back");
    d.ui.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    d.ui.run_steps(2);
    assert!((d.outline().0 - c2).length() < 0.01, "and one forward");
}

#[test]
fn dragging_the_background_turns_the_garment_and_keeps_the_art() {
    let mut d = Desk::new("turn");
    let before = d.ui.state().project.clone();
    let yaw = d.ui.state().camera.yaw;
    d.drag(egui::pos2(250.0, 500.0), egui::pos2(450.0, 500.0));
    assert!((d.ui.state().camera.yaw - yaw).abs() > 1.0);
    assert!(d.ui.state().project == before);
    d.press("Back");
    assert_eq!(d.ui.state().area, "Back");
}

#[test]
fn everything_in_the_window_can_be_reached_by_name() {
    let mut d = Desk::new("names");
    for p in platen::products::PRODUCTS {
        d.press(p.name);
        assert_eq!(d.ui.state().product().id, p.id);
        for a in p.areas.iter().filter(|_| p.areas.len() > 1) {
            d.press(a.name);
            assert_eq!(d.ui.state().area, a.name);
        }
        for v in ["Flat", "Colours", "3D"] {
            d.press(v);
            d.ui.run_steps(4);
        }
    }
    d.press("T-shirt");
    d.press("Sizes");
    d.press("XL");
    assert_eq!((d.ui.state().item().size.as_str(), d.ui.state().view), ("XL", View::Worn));
    assert!(d.ui.query_by_label("Add artwork…").is_some() || d.ui.query_by_label("Placement").is_some());
}

#[test]
fn a_design_is_asked_for_put_on_and_taken_off_again() {
    let mut d = Desk::new("designer");
    d.press("Hoodie");
    let (before, dir) = (d.ui.state().item().clone(), d.ui.state().dir.clone());
    d.press("Design one for me…");
    let all = |a: &App| a.view == View::Designer && a.book.ready();
    d.until("it has thought of some", all);
    d.press("Koi");
    d.press("Dark");
    d.until("they are all fish", all);
    let dark = ["soot", "ink", "pine", "oxblood", "umber", "dusk"].map(|c| format!("Koi on {c}"));
    let shown = |d: &Desk| dark.iter().map(|n| d.ui.query_all_by_label(n).count()).sum::<usize>();
    assert_eq!(shown(&d), 6);

    // The first of them, whatever cloth it is on.
    let name = dark.iter().find(|n| d.ui.query_all_by_label(n).count() > 0);
    let first = d.ui.query_all_by_label(name.unwrap()).next().unwrap().rect().center();
    d.click(first);
    let a = d.ui.state();
    assert_eq!((a.view, a.item().color.name.to_lowercase()), (View::Worn, name.unwrap()[7..].to_string()));
    assert!(!a.item().layers.is_empty() && a.item().layers.iter().all(|l| dir.join(&l.file).is_file()));
    d.until("it is on the hoodie", |a| {
        a.stage.as_ref().is_some_and(|s| s.drawn.as_ref().is_some_and(|s| s.decals.len() >= a.item().layers.len()))
    });
    assert!(d.ui.state().book.films().next().is_none(), "the others are let go");
    d.ui.run_steps(3);
    d.ui.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    d.ui.run_steps(3);
    assert!(*d.ui.state().item() == before, "one step back");

    d.press("Mug");
    assert!(d.ui.query_by_label("Designer").is_none(), "there is no room for it on a mug");
}

#[test]
fn pictures_somebody_likes_are_dropped_looked_at_and_gone_by() {
    use platen::taste::Say;
    let mut d = Desk::new("taste");
    d.press("Hoodie");
    d.press("Design one for me…");
    let ready = |a: &App| a.view == View::Designer && !a.shelf.open && !a.shelf.looking() && a.book.ready();
    d.until("it has thought of some", ready);
    let before = d.ui.state().item().layers.len();

    // Its own drawings of koi do for pictures: they are what it can draw.
    let likes = home::root().join("Koi I like");
    std::fs::create_dir_all(&likes).unwrap();
    let print = |n: u64| {
        let work = platen::designer::draw(&platen::designer::think([Some(9), None, Some(0)], n), n);
        let p = work.prints.iter().max_by(|a, b| a.size.x.total_cmp(&b.size.x)).unwrap();
        platen::art::read_svg(p.svg.as_bytes(), None, 600).unwrap()
    };
    (0..5).for_each(|n| print(n).save(likes.join(format!("{n}.png"))).unwrap());
    std::fs::write(likes.join("torn.jpg"), "not a picture").unwrap();
    d.ui.input_mut().dropped_files.push(dropped(&likes));
    d.until("it is looking", |a| a.shelf.open);
    d.until("it has looked, and drawn others", ready);
    let a = d.ui.state();
    assert_eq!((a.shelf.album().liked(), a.shelf.album().files.len()), (5, 6));
    assert_eq!(a.item().layers.len(), before, "they are not artwork");
    let said = &a.toast.as_ref().unwrap().text;
    assert!(said.contains("5 pictures") && said.contains("koi") && said.contains("1 picture could not"), "{said}");
    assert!(d.ui.query_by_label_contains("From 5 pictures you like: koi").is_some());

    // The same folder again has nothing new in it.
    d.ui.input_mut().dropped_files.push(dropped(&likes));
    d.until("it says so", |a| a.toast.as_ref().is_some_and(|t| t.text.starts_with("Nothing new")));
    d.press("Picture 2: you like it");
    d.press("Picture 3: you like it");
    d.press("Picture 3: never");
    d.press("Design from these");
    d.until("it has drawn others", ready);
    let says = |a: &App| a.shelf.album().pictures.iter().map(|p| p.say).collect::<Vec<_>>();
    assert_eq!(says(d.ui.state()), [Say::Like, Say::Never, Say::Skip, Say::Like, Say::Like]);

    // It is there the next time Platen is opened, whatever the project.
    let kept = platen::taste::Album::open(&home::root().join("taste.json"));
    assert_eq!(kept.pictures.iter().map(|p| p.say).collect::<Vec<_>>(), says(d.ui.state()));

    d.press("Anybody's");
    assert!(d.ui.state().shelf.taste.is_none() && d.ui.state().shelf.album().liked() == 3);
    d.press("Mine");
    assert!(d.ui.state().shelf.taste.is_some());
    d.press("See or add pictures…");
    d.press("Forget them all…");
    assert_eq!(d.ui.state().shelf.album().liked(), 3, "not at the first press");
    d.press("Yes, forget them all");
    assert!(d.ui.state().shelf.album().pictures.is_empty() && d.ui.state().shelf.taste.is_none());
    assert_eq!(std::fs::read_dir(&likes).unwrap().count(), 6, "the files themselves are nobody's business");
}

#[test]
fn words_are_typed_on_the_garment_changed_and_taken_back() {
    let mut d = Desk::new("words");
    d.press("Hoodie");
    d.press("Back");
    d.ui.run_steps(90);
    let before = d.ui.state().item().layers.len();
    d.press("Write words…");
    let shows = |a: &App| {
        let l = a.item().layers.last().unwrap();
        let set = a.case.set.get(&l.file).map(|s| &s.0);
        set.is_some()
            && set == a.project.words.get(&l.file)
            && a.known(&l.file)
                .is_some_and(|k| (k.study.height as f32 / k.study.width as f32 / l.aspect - 1.0).abs() < 0.02)
    };
    d.until("they are there", shows);
    let l = d.ui.state().item().layers.last().unwrap().clone();
    assert_eq!((d.ui.state().item().layers.len(), l.area.as_str()), (before + 1, "Back"));

    // The keyboard is already theirs, and the letters keep their size however many there are.
    d.ui.run_steps(2);
    d.ui.input_mut().events.push(egui::Event::Text("NIGHT".into()));
    d.ui.run_steps(2);
    d.until("the new ones are there", shows);
    let night = d.ui.state().item().layers.last().unwrap().clone();
    assert!(d.ui.state().project.words[&l.file].text == "NIGHT" && night.file == l.file);
    d.ui.input_mut().events.push(egui::Event::Text("\nSWIM".into()));
    d.ui.run_steps(2);
    d.until("both lines are there", shows);
    let both = d.ui.state().item().layers.last().unwrap().clone();
    assert!((both.width / night.width - 1.0).abs() < 0.05 && both.aspect > night.aspect * 1.8, "{night:?} {both:?}");
    assert!((both.y - both.height() / 2.0 - (night.y - night.height() / 2.0)).abs() < 1e-3, "down from the same line");
    d.press("Block");
    d.press("Outline");
    d.until("they are dressed", shows);
    let file = d.ui.state().dir.join(&l.file);
    let svg = std::fs::read_to_string(&file).unwrap();
    assert!(svg.contains("stroke") && !svg.contains("<text"), "anyone can open it");

    // Back to plain, in the file too.
    d.ui.ctx.memory_mut(|m| m.stop_text_input());
    d.ui.run_steps(3);
    d.ui.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    d.ui.run_steps(3);
    d.until("that is undone", shows);
    assert!(std::fs::read_to_string(&file).unwrap() != svg);
    d.until("it is saved", |a| a.project == a.saved);
    assert!(Project::load(&d.ui.state().dir).unwrap() == d.ui.state().project);

    // Whoever draws in the file makes it a drawing.
    std::fs::write(&file, &svg).unwrap();
    d.until("it is noticed", |a| !a.project.words.contains_key(&l.file));
}

#[test]
fn a_piece_is_repeated_mirrored_and_loses_its_background() {
    let mut d = Desk::new("again");
    let file = d.dir.join("Badge.png");
    let badge = |x: u32, y: u32| {
        let ink = (100..300).contains(&x) && (80..400).contains(&y);
        image::Rgba(if ink { [30, 60, 140, 255] } else { [255; 4] })
    };
    image::RgbaImage::from_fn(900, 600, badge).save(&file).unwrap();
    d.ui.input_mut().dropped_files.push(dropped(&file));
    d.until("the badge is on the shirt", |a| a.item().layers.len() == 2);
    d.ui.run_steps(5);
    assert!(d.ui.query_by_label("It will print as a box").is_some());
    d.press("Remove it");
    d.until("the white is gone", |a| a.item().layers[1].file == "art/Badge cut out.png");
    d.ui.run_steps(3);
    assert!(d.ui.query_by_label("It will print as a box").is_none());
    let (at, _) = d.outline();

    // Mirrored, what is drawn stays put, though it sits off the middle of its file.
    d.press("More");
    d.press("Mirror "); // the space keeps what is in the menu to the left
    let l = d.ui.state().item().layers[1].clone();
    assert!(l.flip && d.outline().0.distance(at) < 1e-3, "{} {at}", d.outline().0);

    d.ui.key_press_modifiers(Modifiers::COMMAND, Key::D);
    d.ui.run_steps(3);
    assert!((d.outline().0 - at).abs_diff_eq(glam::vec2(2.0, -2.0), 1e-3), "a little beside the first");
    d.press("More");
    d.press("Also on the back ");
    let a = d.ui.state();
    let l = &a.item().layers[3];
    assert_eq!((a.item().layers.len(), l.area.as_str(), a.area), (4, "Back", "Back"));
    assert!(l.flip && l.file == "art/Badge cut out.png");
    let found = platen::study::check(&a.known(&l.file).unwrap().study, l, a.item(), &a.item().color);
    assert!(found.iter().all(|f| f.title != "Outside the print area"));
}

#[test]
fn an_order_is_counted_priced_and_can_be_taken_back() {
    let mut d = Desk::new("order");
    d.press("Order…");
    let colour = d.ui.state().item().lineup[0].name.clone();
    type_into(&mut d, &format!("{colour}, M"), "12");
    type_into(&mut d, "Blank", "10");
    type_into(&mut d, "Once", "30");
    type_into(&mut d, "You sell at", "25");
    d.ui.run_steps(3);
    assert_eq!(d.ui.state().item().order.of(&colour, "M"), 12);
    assert!(d.ui.query_by_label("12 pieces for 150.00, or 12.50 each").is_some());
    assert!(d.ui.query_by_label_contains("150.00 is left over. It has paid for itself after 6.").is_some());
    d.ui.key_press(Key::Escape);
    d.ui.run_steps(3);
    assert!(d.ui.query_by_label("Order: 12").is_some());
    (0..4).for_each(|_| d.press("Undo"));
    assert!(d.ui.state().item().order.is_empty());
}

#[test]
fn keys_and_gestures_are_on_a_card() {
    let mut d = Desk::new("help");
    d.ui.input_mut().events.push(egui::Event::Text("?".into()));
    d.ui.run_steps(4);
    assert!(d.ui.query_by_label("Double-click").is_some());
    d.press("Close");
    d.ui.run_steps(4);
    assert!(d.ui.query_by_label("Double-click").is_none());
}

#[test]
fn a_dropped_file_is_copied_into_the_project_and_placed_where_it_fell() {
    let mut d = Desk::new("drop");
    let file = d.dir.join("My logo.png");
    image::RgbaImage::from_pixel(1200, 600, image::Rgba([200, 30, 40, 255])).save(&file).unwrap();
    let at = glam::vec2(8.0, 45.0);
    let p = d.spot(at);
    d.ui.hover_at(p);
    d.ui.step();
    d.ui.input_mut().dropped_files.push(dropped(&file));
    d.until("the file is on the shirt", |a| a.item().layers.len() == 2);
    let a = d.ui.state();
    assert_eq!((a.item().layers[1].file.as_str(), a.selected), ("art/My logo.png", Some(1)));
    assert!(a.dir.join("art/My logo.png").is_file());
    assert!((d.outline().0 - at).length() < 0.6, "{:?}", d.outline());

    // What an editor saves over the file shows up by itself.
    let before = d.ui.state().known("art/My logo.png").unwrap().stamp;
    std::thread::sleep(Duration::from_millis(20));
    let inside = d.ui.state().dir.join("art/My logo.png");
    image::RgbaImage::from_pixel(1200, 600, image::Rgba([20, 30, 240, 255])).save(inside).unwrap();
    d.until("the new version shows", |a| a.known("art/My logo.png").unwrap().stamp != before);
    let art = d.ui.state().known("art/My logo.png").unwrap().clone();
    assert_eq!(art.image.get_pixel(5, 5).0, [20, 30, 240, 255]);

    d.ui.key_press(Key::Delete);
    d.ui.run_steps(2);
    assert_eq!(d.ui.state().item().layers.len(), 1);
    d.until("it is saved", |a| a.project == a.saved);
    assert!(Project::load(&d.ui.state().dir).unwrap() == d.ui.state().project);
}

#[test]
fn a_model_becomes_a_product_that_is_measured_and_printed_on() {
    let mut d = Desk::new("own");
    let file = d.dir.join("Phone case.gltf");
    crate::cli::tests::phone_case(&file);
    d.ui.input_mut().dropped_files.push(dropped(&file));
    d.until("the case is in the range", |a| a.item().own.is_some());
    let art = |a: &App| a.stage.as_ref().is_some_and(|s| s.drawn.as_ref().is_some_and(|s| !s.decals.is_empty()));
    d.until("the artwork is on it", art);
    let size = |d: &Desk| d.ui.state().item().own.as_ref().unwrap().measures();
    assert!(size(&d).abs_diff_eq(glam::Vec3::new(7.2, 1.0, 14.7), 0.01), "{}", size(&d));
    assert!(d.ui.state().setup && d.ui.state().product().name == "Phone case");

    // It came lying down. Stood up, its back is the front, and one measurement sets all three.
    d.press("Stand it another way");
    assert!(size(&d).abs_diff_eq(glam::Vec3::new(7.2, 14.7, 1.0), 0.01), "{}", size(&d));
    let wide = d.ui.state().item().layers[0].width;
    type_into(&mut d, "Height", "29.4");
    assert!(size(&d).abs_diff_eq(glam::Vec3::new(14.4, 29.4, 2.0), 0.02), "{}", size(&d));
    assert!((d.ui.state().item().layers[0].width / wide - 2.0).abs() < 1e-3, "the print keeps its place on it");
    type_into(&mut d, "Product name", "Case, mine");
    assert_eq!(d.ui.state().product().name, "Case, mine");

    d.press("back");
    assert_eq!((d.ui.state().area, d.ui.state().product().areas.len()), ("Back", 2));
    type_into(&mut d, "Print width", "5");
    type_into(&mut d, "Print height", "6");
    assert_eq!(d.ui.state().area().size(false), glam::vec2(5.0, 6.0));
    d.ui.run_steps(90);
    // Pressing it moves the print area there, as large as it was. It shows its back, so right is left.
    let (o, x, y) = (d.spot(glam::Vec2::ZERO), d.spot(glam::Vec2::X), d.spot(glam::Vec2::Y));
    let p = o + (x - o) * 3.0 - (y - o) * 8.0;
    d.ui.hover_at(p);
    d.ui.step();
    d.ui.drag_at(p);
    d.ui.drop_at(p);
    d.ui.run_steps(3);
    let spot = d.ui.state().item().own.as_ref().unwrap().areas[1].clone();
    let unit = 29.4 / platen::model::LONGEST;
    let at = glam::vec2(spot.at[0], spot.at[2]) * unit;
    assert!((at.x.abs() - 3.0).abs() < 0.2 && (at.y.abs() - 8.0).abs() < 0.2 && spot.size == [5.0, 6.0], "{spot:?}");

    d.button("Add a larger size").scroll_to_me();
    d.ui.run_steps(20);
    d.press("Add a larger size");
    d.button("Done").scroll_to_me();
    d.ui.run_steps(20);
    d.press("Done");
    assert!(!d.ui.state().setup);
    for v in ["Flat", "Colours", "Sizes", "3D"] {
        d.press(v);
        d.ui.run_steps(4);
    }
    d.press("T-shirt");
    d.press("Case, mine");
    assert_eq!(d.ui.state().item().size, "Size 1");
    let sizes: Vec<_> = d.ui.state().product().sizes.iter().map(|s| (s.width, s.length)).collect();
    assert!((sizes[1].0 - 18.0).abs() < 0.02 && (sizes[1].1 - 36.75).abs() < 0.02, "{sizes:?}");
    d.until("it is saved", |a| a.project == a.saved);
    assert!(Project::load(&d.ui.state().dir).unwrap() == d.ui.state().project);

    d.press("Size and print areas…");
    d.button("Remove this product").scroll_to_me();
    d.ui.run_steps(20);
    d.press("Remove this product");
    assert!(d.ui.state().project.items.iter().all(|i| i.own.is_none()));
    d.ui.run_steps(3);
    d.press("Undo");
    assert_eq!(d.ui.state().project.items.len(), 2);
}

/// With a stand-in for Sculta; the real one is tried in `src/sculta.rs`.
#[cfg(unix)]
#[test]
fn a_recipe_from_a_chat_becomes_a_product_and_changes_its_shape() {
    use std::os::unix::fs::PermissionsExt;
    let mut d = Desk::new("recipe");
    let paste = |d: &mut Desk, text: &str| {
        d.ui.input_mut().events.push(egui::Event::Paste(text.into()));
        d.ui.run_steps(2);
    };
    let answer = "Here you go:\n```\n# Travel case\ncase = box(7.2, 1, 14.7)\n```\nEnjoy!";
    paste(&mut d, answer);
    let said = |d: &Desk| d.ui.state().toast.as_ref().map(|t| t.text.clone()).unwrap_or_default();
    assert!(said(&d).contains("gets it for you"), "{}", said(&d));
    d.press("Add your own…");
    d.button("Get Sculta"); // not pressed: it would download

    let tools = home::tools();
    std::fs::create_dir_all(&tools).unwrap();
    crate::cli::tests::phone_case(&tools.join("case"));
    let script = "#!/bin/sh
        [ $1 = spec ] && echo 'box(sx,sy,sz)' && exit
        grep -q bax $8 && echo 'ERR: there is no bax' >&2 && exit 1
        cp $(dirname $0)/case $7\n";
    std::fs::write(tools.join("sculta-0.4.7"), script).unwrap();
    std::fs::set_permissions(tools.join("sculta-0.4.7"), PermissionsExt::from_mode(0o700)).unwrap();
    d.ui.run_steps(3);
    type_into(&mut d, "What it is, and how large", "a travel case");
    d.press("Copy what to ask");
    assert!(said(&d).starts_with("Copied"), "{}", said(&d));
    paste(&mut d, "some other text");
    assert!(said(&d).contains("no recipe"), "{}", said(&d));

    // What went wrong is there to be sent back, where it was pasted.
    paste(&mut d, &answer.replace("1,", "bax,"));
    d.until("there is an explanation", |a| a.bringing == 0);
    d.ui.run_steps(5);
    d.button("Copy what to tell the chat");
    paste(&mut d, answer);
    d.until("the case is in the range", |a| a.item().own.is_some());
    d.ui.run_steps(5);
    let first = d.ui.state().item().product.clone();
    assert!(d.ui.state().setup && d.ui.state().product().name == "Travel case", "{first}");
    assert_eq!(d.ui.state().item().layers.len(), 1);

    // A new answer changes that product, and undo changes it back.
    d.button("Paste its new recipe");
    paste(&mut d, answer);
    d.until("it has its new shape", |a| a.item().product != first);
    d.ui.run_steps(5);
    let a = d.ui.state();
    assert_eq!((a.project.items.len(), a.item().layers.len(), a.product().name), (2, 1, "Travel case"));
    assert!(a.setup);
    d.press("Undo");
    assert_eq!(d.ui.state().item().product, first);
    d.until("it is saved", |a| a.project == a.saved);
    assert!(Project::load(&d.ui.state().dir).unwrap() == d.ui.state().project);
}

/// Replace what a field says, and leave it.
fn type_into(d: &mut Desk, label: &str, text: &str) {
    d.button(label).click();
    d.ui.run_steps(3);
    d.ui.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    d.ui.run_steps(1);
    d.button(label).type_text(text);
    d.ui.run_steps(2);
    d.ui.key_press(egui::Key::Enter);
    d.ui.run_steps(4);
}

#[test]
fn unreadable_files_are_refused_and_explained() {
    let mut d = Desk::new("refuse");
    let bad = d.dir.join("broken.png");
    std::fs::write(&bad, "not a picture").unwrap();
    for f in [bad, d.dir.join("settings.json")] {
        d.ui.state_mut().toast = None;
        d.ui.input_mut().dropped_files.push(dropped(&f));
        d.until("there is an explanation", |a| a.toast.as_ref().is_some_and(|t| t.bad));
    }
    let a = d.ui.state();
    assert_eq!(a.item().layers.len(), 1);
    assert_eq!(std::fs::read_dir(a.dir.join("art")).unwrap().count(), 1, "nothing is left behind");
}

#[test]
fn whichever_editors_are_here_are_offered() {
    let mut d = Desk::new("editors");
    let mut offered = |here: &[&'static str], labels: &[&str]| -> Vec<bool> {
        d.ui.state_mut().installed = here.to_vec();
        d.ui.run_steps(4);
        labels.iter().map(|l| d.ui.query_all_by_label_contains(l).next().is_some()).collect()
    };
    let new =
        ["in VectorCraft", "in Illustrator", "in PhotoCraft", "in Photoshop", "Get VectorCraft", "Get PhotoCraft"];
    let inside = craft::HERE; // then the free ones need no installing
    assert_eq!(offered(&[], &new), [inside, false, inside, false, !inside, !inside]);
    assert_eq!(offered(&["Illustrator"], &new), [inside, true, inside, false, false, !inside]);
    assert_eq!(offered(&["PhotoCraft", "Photoshop", "VectorCraft"], &new), [true, false, true, true, false, false]);
    d.press("Edit high-tide");
    d.ui.state_mut().installed = vec!["Photoshop", "Illustrator", "VectorCraft"];
    d.ui.run_steps(4);
    let edit = |n: &str| d.ui.query_by_label(&format!("Edit in {n}")).is_some();
    assert!(edit("VectorCraft") && edit("Illustrator") && !edit("Photoshop"), "an SVG is for the other two");
}

#[test]
fn an_editor_works_inside_the_window() {
    use platen::desk::Said;
    let mut d = Desk::new("inside");
    if !craft::HERE {
        return assert!(d.ui.query_by_label("VectorCraft").is_none(), "no web view to count on here");
    }
    d.press("VectorCraft");
    d.button("Get VectorCraft (88 MB)");
    // As if it had been fetched.
    let home = home::tools().join("vectorcraft-web-0.26.0");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("index.html"), "").unwrap();
    d.ui.run_steps(3);
    assert!(d.ui.query_by_label("Get VectorCraft (88 MB)").is_none());

    let before = d.ui.state().item().layers.len();
    d.press("New page for front");
    d.until("the page is on the shirt", |a| a.item().layers.len() == before + 1);
    let file = d.ui.state().item().layers[before].file.clone();
    let (name, path) = (file.strip_prefix("art/").unwrap().to_string(), d.ui.state().dir.join(&file));
    assert!(file.ends_with(".svg") && path.is_file() && d.ui.state().view == View::Vector, "{file}");

    let tell = |d: &mut Desk, s: Said| {
        d.ui.state().post.send(Msg::Desk(&link::VECTOR, s));
        d.ui.run_steps(2);
    };
    tell(&mut d, Said::Ready { live: true });
    tell(&mut d, Said::Unsaved(true));
    let red = image::RgbaImage::from_pixel(300, 400, image::Rgba([220, 30, 40, 255]));
    let mut png = std::io::Cursor::new(vec![]);
    red.write_to(&mut png, image::ImageFormat::Png).unwrap();
    tell(&mut d, Said::Draft { name: name.clone(), png: png.into_inner() });
    let shows = |a: &App, f: &str| a.known(f).map(|k| k.image.get_pixel(5, 5).0[0]);
    d.until("the unsaved work shows", |a| shows(a, &file) == Some(220));

    d.ui.state_mut().may_leave();
    assert!(d.ui.state().toast.as_ref().unwrap().text.contains("VectorCraft has work you have not saved"));
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="30cm" height="40cm" viewBox="0 0 3 4"><path fill="#14c828" d="M0 0h3v4H0z"/></svg>"##;
    tell(&mut d, Said::Save { name: name.clone(), data: svg.into() });
    tell(&mut d, Said::Unsaved(false));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), svg);
    d.until("the saved work shows", |a| shows(a, &file) == Some(0x14));
    assert!(d.ui.state_mut().may_leave());

    // It has not been given the other file, so it may not write over it.
    let other = d.ui.state().dir.join(SAMPLE.0);
    let was = std::fs::read(&other).unwrap();
    let called = other.file_name().unwrap().to_str().unwrap().to_string();
    tell(&mut d, Said::Save { name: called, data: svg.into() });
    assert_eq!(std::fs::read(&other).unwrap(), was);
    tell(&mut d, Said::Save { name: "../evil.sh".into(), data: vec![1] });
    assert!(d.ui.state().toast.as_ref().unwrap().bad);
    assert_eq!(std::fs::read_dir(d.ui.state().dir.join("art")).unwrap().count(), 3, "two pages and the copy");
    d.press("3D");
    assert!(d.ui.state().rooms.values().all(|r| !r.shown()));
}

#[test]
fn an_editor_that_cannot_start_says_so_and_its_app_takes_over() {
    use platen::desk::Said;
    let mut d = Desk::new("stuck");
    if !craft::HERE {
        return;
    }
    let home = home::tools().join("vectorcraft-web-0.26.0");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("index.html"), "").unwrap();
    d.ui.state_mut().installed = vec![];
    d.press("VectorCraft");
    d.ui.run_steps(3);
    assert!(d.ui.query_by_label_contains("cannot run in here").is_none());
    d.ui.state().post.send(Msg::Desk(&link::VECTOR, Said::Failed("no web graphics".into())));
    d.ui.run_steps(3);
    d.ui.get_by_label("VectorCraft cannot run in here");
    d.ui.get_by_label_contains("no web graphics");
    d.ui.get_by_label_contains("Get VectorCraft, it is free");

    // From here on it is the app that is asked for, also in the next project.
    assert!(!d.ui.state().offers(&link::VECTOR) && d.ui.state().offers(&link::PHOTO));
    d.ui.state_mut().rooms.clear();
    d.ui.state_mut().installed = vec!["VectorCraft"];
    d.ui.run_steps(3);
    d.ui.get_by_label("VectorCraft cannot run in here");
    assert!(d.ui.query_by_label_contains("Get VectorCraft, it is free").is_none());
    assert!(d.ui.state().offers(&link::VECTOR) && d.ui.state().inside(&link::VECTOR).is_none());
}

#[test]
fn unsaved_work_in_an_editor_shows_until_it_is_saved_or_dropped() {
    let mut d = Desk::new("draft");
    let name = link::VECTOR.name;
    let red = |shade: u8| image::RgbaImage::from_pixel(600, 700, image::Rgba([shade, 0, 0, 255]));
    let shown = |a: &App| a.known(SAMPLE.0).unwrap().image.get_pixel(50, 50).0[0];
    let tell = |d: &Desk, e: Event| d.ui.state().post.send(Msg::Link(name, e));
    let clean = d.ui.state().known(SAMPLE.0).unwrap().stamp;
    d.ui.state_mut().links.insert(name, (link::Live::idle(&link::VECTOR), LinkState::Live));

    tell(&d, Event::Draft { file: SAMPLE.0.into(), image: red(200) });
    d.until("the draft is on the shirt", |a| shown(a) == 200);
    tell(&d, Event::Draft { file: SAMPLE.0.into(), image: red(210) });
    d.until("the next one replaces it", |a| shown(a) == 210);
    // The editor could not hand over a picture: the tag says so, until one comes through again.
    tell(&d, Event::OnSave);
    d.until("it says so", |a| a.links[name].1 == LinkState::OnSave && a.toast.is_some());
    tell(&d, Event::Draft { file: SAMPLE.0.into(), image: red(220) });
    d.until("it is live again", |a| a.links[name].1 == LinkState::Live && shown(a) == 220);
    // Something else touches the file: the newer, unsaved work stays up.
    d.ui.state().post.send(Msg::Changed(SAMPLE.0.into()));
    d.ui.run_steps(40);
    assert_eq!(shown(d.ui.state()), 220);
    // Closed without saving, with another picture still being made: back to what the file says, for good.
    tell(&d, Event::Draft { file: SAMPLE.0.into(), image: red(230) });
    tell(&d, Event::Settled { file: SAMPLE.0.into() });
    tell(&d, Event::Closed);
    let back = |a: &App| a.known(SAMPLE.0).unwrap().stamp == clean && a.art[SAMPLE.0].draft.is_none();
    d.until("the file is back", back);
    for _ in 0..40 {
        d.ui.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(back(d.ui.state()), "a late picture does not bring the unsaved work back");
}

#[test]
fn a_garment_colour_is_mixed_on_the_wheel_and_shows_at_once() {
    let mut d = Desk::new("wheel");
    let stock = d.ui.state().item().lineup.clone();
    d.press("Colour wheel");
    let hold = |d: &mut Desk, label: &str, at: egui::Vec2| {
        let r = d.button(label).rect();
        let to = r.center() + at * r.size() / 2.0;
        d.ui.hover_at(to);
        d.ui.run_steps(2);
        d.ui.drag_at(to);
        d.ui.run_steps(3);
        to
    };
    // Three o'clock on the ring is a quarter of the way from red: a yellow green.
    let at = hold(&mut d, "Hue", egui::vec2(0.9, 0.0));
    let a = d.ui.state();
    let [r, g, b] = a.item().color.rgb;
    assert!(g > r && r > b, "the shirt changes while the button is still down: {r} {g} {b}");
    assert_eq!(a.stage.as_ref().unwrap().drawn.as_ref().unwrap().color, [r, g, b], "and so does its picture");
    assert!(!a.stage.as_ref().unwrap().drawn.as_ref().unwrap().decals.is_empty(), "with the artwork still on it");
    assert_eq!(a.item().lineup.len(), stock.len() + 1);
    assert_eq!(a.item().lineup[..stock.len()], stock, "the colours that were there stay as they were");
    d.ui.drop_at(at);
    d.ui.run_steps(3);

    let at = hold(&mut d, "Shade", egui::vec2(1.0, -1.0));
    d.ui.drop_at(at);
    d.ui.run_steps(3);
    let item = d.ui.state().item();
    assert_eq!(item.color.rgb, wheel::from_hsv([0.25, 1.0, 1.0]), "the top right corner is the hue itself");
    assert_eq!(item.lineup.len(), stock.len() + 1, "the same colour changed, not a third one");

    d.ui.get_by_label("Colour code").click();
    d.ui.run_steps(2);
    d.ui.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    d.ui.get_by_label("Colour code").type_text("#1d3557");
    d.ui.run_steps(3);
    assert_eq!(d.ui.state().item().color.rgb, [0x1D, 0x35, 0x57]);
    assert_eq!(d.ui.state().item().color.name, "#1D3557");

    d.press("Mix another");
    assert_eq!(d.ui.state().item().lineup.len(), stock.len() + 2);
    d.press("Remove");
    assert_eq!(d.ui.state().item().lineup.len(), stock.len() + 1);
    assert!(d.ui.state().item().lineup.iter().any(|c| c.name == "#1D3557"));
}

#[test]
fn feedback_goes_to_a_filled_in_form_or_to_the_clipboard() {
    let mut d = Desk::new("feedback");
    d.press("Feedback");
    let sent = |d: &mut Desk, label: &str| {
        d.button(label).click();
        for _ in 0..4 {
            d.ui.step();
            if let Some(c) = d.ui.output().platform_output.commands.first() {
                return Some(c.clone());
            }
        }
        None
    };
    assert!(sent(&mut d, "Post on GitHub").is_none(), "nothing to say yet");
    d.ui.get_by_label("Your feedback").click();
    d.ui.run_steps(2);
    d.ui.get_by_label("Your feedback").type_text("Where is 50% & “more”?");
    d.ui.run_steps(3);
    let Some(egui::OutputCommand::OpenUrl(to)) = sent(&mut d, "Post on GitHub") else { panic!("no page opened") };
    let wanted =
        "/issues/new?template=feedback.yml&what=Where%20is%2050%25%20%26%20%E2%80%9Cmore%E2%80%9D%3F&about=Platen%20";
    assert!(to.url.contains(wanted), "{}", to.url);
    let Some(egui::OutputCommand::CopyText(text)) = sent(&mut d, "Copy to send in a chat") else {
        panic!("not copied")
    };
    assert!(text.starts_with("Where is 50% & “more”?\n\n(Platen ") && text.contains("T-shirt in 3D"), "{text}");
}

#[test]
fn an_update_that_was_installed_offers_to_restart() {
    let mut d = Desk::new("update");
    assert!(d.ui.query_by_label("Restart to update").is_none());
    d.ui.state().post.send(Msg::Updated("9.0.0".into(), d.dir.join("no such program")));
    d.until("it is offered", |a| a.newer.is_some());
    // With every tab there is, in the smallest window, nothing at the top covers anything else.
    d.press("Change its pattern…");
    d.until("the table is laid", |a| a.view == View::Pattern && a.design().is_some());
    for name in ["Wild mountains of the west", "Another"] {
        d.ui.state_mut().project.name = name.into();
        d.ui.run_steps(90); // or both are one step
    }
    d.press("Undo");
    d.ui.set_size(egui::vec2(1040.0, 660.0));
    d.ui.run_steps(4);
    let mut names = vec!["Wild mou…", "Undo", "Redo", "3D", "Pattern", "Restart to update", "Backdrop", "Export"];
    if platen::craft::HERE {
        names.extend(["VectorCraft", "PhotoCraft"]);
    }
    let mut top: Vec<_> = names.into_iter().map(|n| (n, d.button(n).rect())).collect();
    top.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
    for w in top.windows(2) {
        assert!(w[0].1.max.x <= w[1].1.min.x + 1.0, "{w:?}");
    }
    d.press("Restart to update");
    if !cfg!(target_os = "macos") {
        assert!(d.ui.state().toast.as_ref().is_some_and(|t| t.bad), "a restart that fails says so and stays open");
    }
}

#[test]
fn a_new_version_is_offered_in_a_box_when_platen_opens() {
    let mut d = Desk::new("offer");
    let offered = |d: &Desk| d.ui.query_by_label("Platen 9.0.0 is out").is_some();
    let send = |d: &mut Desk, m| {
        d.ui.state().post.send(m);
        d.ui.run_steps(3);
    };
    assert!(!offered(&d));

    send(&mut d, Msg::Found("9.0.0".into()));
    assert!(offered(&d));
    d.press("Later");
    assert!(!offered(&d));
    let place = d.dir.join("no such program");
    send(&mut d, Msg::Updated("9.0.0".into(), place.clone()));
    assert!(d.ui.query_by_label("Restart to update").is_some(), "and it can still be had from the top");

    // Wanted, but the connection goes.
    d.ui.state_mut().newer = None;
    send(&mut d, Msg::Found("9.0.0".into()));
    d.press("Update now");
    assert!(offered(&d) && d.ui.query_by_label("Update now").is_none(), "it says that it is at it");
    send(&mut d, Msg::NotUpdated(None));
    assert!(!offered(&d) && d.ui.state().toast.as_ref().is_some_and(|t| t.bad));

    // Wanted, and there: Platen starts again without another question.
    d.ui.state_mut().toast = None;
    send(&mut d, Msg::Found("9.0.0".into()));
    d.press("Update now");
    d.ui.state().post.send(Msg::Updated("9.0.0".into(), place));
    d.ui.step();
    let closes = d.ui.output().viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Close));
    assert!(closes || d.ui.state().toast.as_ref().is_some_and(|t| t.bad), "it starts again, or says why not");
    assert!(!offered(&d));
}

#[test]
fn artwork_sent_to_a_project_that_was_left_goes_nowhere() {
    let mut d = Desk::new("left");
    let art = Art::new(image::RgbaImage::from_pixel(9, 9, image::Rgba([1, 2, 3, 255])), false, 7);
    let spot = d.ui.state().spot();
    let made = home::create("Other");
    d.ui.state_mut().open_project(made);
    d.ui.run_steps(5);
    d.ui.state().post.send(Msg::Added { file: "art/late.png".into(), art, spot });
    d.ui.run_steps(5);
    assert!(d.ui.state().item().layers.is_empty());
    assert!(d.ui.query_by_label_contains("Nothing printed here yet").is_some());
}

/// Artwork is read while the window is still opening, and a big file may take longer than that.
#[test]
fn news_wakes_a_window_that_has_come_to_rest() {
    let root = std::env::temp_dir().join(format!("platen-ui-news-{}", std::process::id()));
    home::TEST_ROOT.set(root.clone());
    let (dir, project) = home::resume(None).unwrap();
    let start = Start::new(dir, project, Settings::default());
    let reader = start.post.clone();
    let mut ui = window(start, 1.0);
    ui.run_steps(150);
    assert!(!ui.ctx.has_requested_repaint());
    reader.send(Msg::Changed(SAMPLE.0.into()));
    assert!(ui.ctx.has_requested_repaint());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_window_left_alone_draws_nothing() {
    let mut d = Desk::new("idle");
    let quiet = |d: &mut Desk, what: &str| {
        d.ui.run_steps(150);
        let causes = d.ui.ctx.repaint_causes();
        assert!(!d.ui.ctx.has_requested_repaint(), "{what}: {causes:?}");
    };
    quiet(&mut d, "as opened");
    let p = d.spot(d.outline().0);
    d.ui.hover_at(p);
    quiet(&mut d, "pointer over the art");
    d.ui.drag_at(p);
    d.ui.drop_at(p);
    d.ui.run_steps(2);
    assert_eq!(d.ui.state().selected, Some(0));
    quiet(&mut d, "art selected");
    for v in ["Flat", "Colours", "Sizes"] {
        d.press(v);
        quiet(&mut d, v);
    }
    d.ui.set_size(egui::vec2(1040.0, 660.0));
    d.press("3D");
    quiet(&mut d, "in the smallest window");
}

#[test]
fn exports_from_the_button() {
    let mut d = Desk::new("export");
    d.ui.state_mut().want = Want { mockups: false, spin: false, ..Want::default() };
    d.press("Export");
    d.press("Export everything ticked");
    d.until("the export is done", |a| a.export.is_none() && a.toast.is_some());
    let t = d.ui.state().toast.as_ref().unwrap();
    assert!(!t.bad, "{}", t.text);
    let out = t.show.clone().unwrap();
    assert!(std::fs::read_dir(&out).unwrap().count() >= 2);
    assert!(d.ui.query_by_label("Show files").is_some());
}

#[test]
fn a_garment_is_sewn_changed_at_the_table_and_printed_on() {
    let mut d = Desk::new("sew");
    d.press("Add your own…");
    d.press("Tank top");
    d.until("the table is laid", |a| a.view == View::Pattern && a.design().is_some());
    assert_eq!(d.ui.state().product().name, "My tank top");
    assert_eq!(d.ui.state().item().layers.len(), 1, "the artwork comes along");
    let tall = d.hangs();
    d.ui.run_steps(150);
    assert!(!d.ui.ctx.has_requested_repaint(), "it goes on drawing: {:?}", d.ui.ctx.repaint_causes());

    // Choose the front, take a corner of its hem, and the other corner comes along.
    let hem = |d: &Desk| {
        let p = &d.ui.state().design().unwrap().pieces[0];
        assert_eq!(p.name, "front");
        (p.points[0].at, p.points[1].at)
    };
    let (a, b) = hem(&d);
    d.click(d.table("front", glam::Vec2::ZERO));
    assert_eq!(d.ui.state().table.pick, pattern::Pick::Piece(1));
    for piece in ["front", "back"] {
        d.click(d.table(piece, glam::Vec2::ZERO));
        d.drag(d.table(piece, a), d.table(piece, a - glam::Vec2::Y * 12.0));
    }
    let (a2, b2) = hem(&d);
    assert!((a - a2 - glam::Vec2::Y * 12.0).length() < 0.6, "{a} to {a2}");
    assert!((b.y - b2.y - (a.y - a2.y)).abs() < 1e-3 && a2.x == -b2.x, "{a2} and {b2}");
    let longer = d.hangs();
    assert!((longer - tall - 12.0).abs() < 4.0, "{tall} to {longer}");

    // Away from the table it is sewn finely, which is no step of its own.
    d.press("3D");
    assert!(d.ui.state().item().own.as_ref().unwrap().stale());
    d.until("it is sewn", |a| !a.item().own.as_ref().unwrap().stale());
    assert!(d.ui.state().toast.as_ref().is_none_or(|t| !t.bad));
    let undo = |d: &mut Desk| {
        d.ui.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.ui.run_steps(2);
    };
    undo(&mut d);
    let (_, off) = d.ui.state().table.finishing.clone().expect("it is sewn again at once");
    assert!(!off.load(Ordering::Relaxed));
    undo(&mut d);
    assert_eq!(hem(&d), (a, b), "two steps back");
    assert!(off.load(Ordering::Relaxed), "it goes on sewing what was changed since");
    d.until("it is sewn again", |a| !a.item().own.as_ref().unwrap().stale());
    assert!(d.ui.state().toast.as_ref().is_none_or(|t| !t.bad), "what is called off has not failed");

    // It prints and exports as any other product does.
    d.ui.state_mut().want = Want { mockups: false, spin: false, films: false, spec: false, ..Want::default() };
    d.press("Export");
    d.press("Export everything ticked");
    d.until("the export is done", |a| a.export.is_none() && a.toast.is_some());
    let t = d.ui.state().toast.as_ref().unwrap();
    assert!(!t.bad, "{}", t.text);
    let out = t.show.clone().unwrap().join("Patterns");
    let mut made: Vec<_> = std::fs::read_dir(&out).unwrap().map(|f| f.unwrap().path()).collect();
    made.sort();
    let mut kinds: Vec<_> = made.iter().map(|p| p.extension().unwrap().to_str().unwrap()).collect();
    kinds.sort();
    assert_eq!(kinds, ["dxf", "glb", "mtl", "obj", "pdf", "svg", "svg", "usda"], "{made:?}");

    // Its own cutting file makes the same garment again.
    let file = made.iter().find(|p| platen::dxf::readable(p)).unwrap().clone();
    d.ui.input_mut().dropped_files.push(dropped(&file));
    let n = d.ui.state().project.items.len();
    d.until("the file is on the table", |a| a.project.items.len() > n && a.view == View::Pattern);
    assert_eq!(d.ui.state().design().unwrap().pieces.len(), 3);

    // Undo may put another garment in the same place. It does not start from how this one hangs.
    d.ui.run_steps(2);
    let tailor = d.ui.state().table.serial;
    d.ui.state_mut().project.item_mut().alter(|o| o.name = "Another".into());
    d.ui.run_steps(2);
    assert_ne!(d.ui.state().table.serial, tailor);
}

#[test]
fn a_garment_is_drawn_and_sewn_from_nothing() {
    use glam::vec2;
    let mut d = Desk::new("draw");
    d.press("Add your own…");
    d.press("Empty table");
    d.until("the table is laid", |a| a.view == View::Pattern && a.design().is_some());
    let first = d.ui.state().design().unwrap().pieces[0].name.clone();
    d.hangs();
    // Room for a second piece beside the first.
    let (lo, hi) = d.ui.state().design().unwrap().pieces[0].bounds();
    d.press("Draw");
    let corners = [vec2(hi.x + 5.0, lo.y), vec2(hi.x + 5.0, hi.y), vec2(hi.x + 35.0, hi.y), vec2(hi.x + 35.0, lo.y)];
    d.ui.hover_at(d.table(&first, glam::Vec2::ZERO));
    for _ in 0..14 {
        d.ui.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -30.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        d.ui.run_steps(4);
    }
    for at in corners.iter().chain(&corners[..1]) {
        d.click(d.table(&first, *at));
    }
    let a = d.ui.state();
    assert_eq!(a.design().unwrap().pieces.len(), 2, "{:?}", a.design().unwrap().pieces);
    let second = a.design().unwrap().pieces[1].clone();
    assert_eq!((second.points.len(), a.table.tool), (4, pattern::Tool::Edit));
    let size = second.bounds().1 - second.bounds().0;
    assert!((size - vec2(30.0, hi.y - lo.y)).length() < 0.5, "{size}");

    d.press("Sew");
    d.click(d.table(&first, vec2(hi.x, (lo.y + hi.y) / 2.0)));
    d.click(d.table(&second.name, vec2(-15.0, 0.0)));
    let seams = &d.ui.state().design().unwrap().seams;
    assert_eq!(seams.len(), 1);
    assert_eq!((seams[0].a.piece, seams[0].b.piece), (d.ui.state().design().unwrap().pieces[0].id, second.id));
    d.hangs();
    assert!(d.ui.state().table.look.as_ref().unwrap().trouble.is_none());
    d.ui.key_press(Key::Delete);
    d.ui.run_steps(2);
    assert!(d.ui.state().design().unwrap().seams.is_empty(), "the seam was chosen, and is taken out");
}

/// A boxy T-shirt on the table and on the body.
fn tee_on_the_table(name: &str) -> Desk {
    let mut d = Desk::new(name);
    d.press("Add your own…");
    d.press("Boxy T-shirt");
    d.until("the table is laid", |a| a.view == View::Pattern && a.design().is_some());
    d.hangs();
    d
}

#[test]
fn rows_of_edges_are_sewn_at_once_and_darts_and_buttons_go_on() {
    use glam::vec2;
    let mut d = tee_on_the_table("trims");
    let sewn = |d: &Desk| d.ui.state().design().unwrap().seams.len();
    let all = sewn(&d);

    // Unpicked altogether, it sews itself up again as it was.
    d.ui.state_mut().change(|d| d.seams.clear());
    d.press("Sew up what fits together");
    assert!(sewn(&d) >= all, "{:?}", d.ui.state().toast.as_ref().unwrap().text);
    assert_eq!(d.ui.state().design().unwrap().checks(), []);

    // Two edges in a row, held together by the command key, to one.
    d.ui.state_mut().change(|d| d.seams.clear());
    d.press("Sew");
    let edge = |d: &Desk, piece: &str, e: usize| {
        let p = d.ui.state().design().unwrap().pieces.iter().find(|p| p.name == piece).unwrap().clone();
        let l = p.line(e);
        d.table(piece, l[0].lerp(l[l.len() - 1], 0.3))
    };
    let first = edge(&d, "front", 0);
    d.ui.event(egui::Event::ModifiersChanged(Modifiers::COMMAND));
    d.click(first);
    d.ui.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    d.ui.run_steps(2);
    let (second, other) = (edge(&d, "front", 1), edge(&d, "back", 0));
    d.click(second);
    assert_eq!(sewn(&d), 0, "the other side is still to come");
    d.click(other);
    let seams = d.ui.state().design().unwrap().seams.clone();
    assert_eq!(seams.len(), 2, "{seams:?}");
    assert!(seams.iter().all(|s| s.a.piece == 1 && (s.b.piece, s.b.edge) == (2, 0)));
    assert!((seams[0].b.to - seams[1].b.from).abs() < 1e-3, "one goes on where the other ends: {seams:?}");
    for _ in 0..3 {
        d.ui.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.ui.run_steps(2);
    }

    // A dart where the hem is pressed.
    d.press("Edit");
    d.ui.state_mut().table.pick = pattern::Pick::Piece(1);
    let before = sewn(&d);
    let hem = edge(&d, "front", 0);
    d.click(hem);
    assert_eq!(d.ui.state().table.pick, pattern::Pick::Edge(1, 0));
    d.press("Darts, pleats and more cloth");
    d.ui.run_steps(20);
    d.press("Take in");
    assert_eq!(sewn(&d), before + 2, "one on either half: {:?}", d.ui.state().toast.as_ref().map(|t| &t.text));

    // A button through one place and sewn on at another, and then a snap.
    d.press("Buttons");
    let (a, b) = (d.table("front", vec2(0.0, 30.0)), d.table("front", vec2(0.0, 24.0)));
    d.click(a);
    d.click(b);
    let tacks = d.ui.state().design().unwrap().tacks.clone();
    assert_eq!((tacks.len(), d.ui.state().table.pick), (1, pattern::Pick::Tack(0)));
    assert!((tacks[0].a.1 - vec2(0.0, 30.0)).length() < 0.5 && !tacks[0].button.unwrap().snap);
    d.press("Snap");
    assert!(d.ui.state().design().unwrap().tacks[0].button.unwrap().snap);
    d.hangs();
    let look = d.ui.state().table.look.clone().unwrap();
    assert!(look.trouble.is_none());
    assert!(look.mesh.panels.iter().any(|p| platen::sew::trim::is_trim(p.name)), "the snap shows");

    // The tape holds on to points: the hem is as wide as the pattern says.
    d.press("Measure");
    let p = d.ui.state().design().unwrap().pieces[1].clone();
    assert_eq!(p.name, "back");
    let (x, y) = (p.points[0].at, p.points[1].at);
    d.drag(d.table("back", x) + egui::vec2(2.0, 1.0), d.table("back", y) - egui::vec2(2.0, 1.0));
    let r = d.ui.state().table.ruler.unwrap();
    assert!((r[0].distance(r[1]) - p.length(0)).abs() < 1e-3, "{r:?}");
}

#[test]
fn a_garment_walks_is_held_and_measured_on_the_body() {
    let mut d = tee_on_the_table("walks");
    let look = |d: &Desk| d.ui.state().table.look.clone().unwrap();
    let girths = look(&d).girths;
    assert!(girths[0].is_some_and(|g| (100.0..160.0).contains(&g)), "{girths:?} round");
    let on = |d: &Desk, piece: &str, at: glam::Vec2| {
        let a = d.ui.state();
        let s = a.stage.as_ref().unwrap().drawn.as_ref().unwrap();
        let size = d.ui.ctx.content_rect().size();
        let q = a.r.locate(s, size.x / size.y, piece, at).unwrap();
        egui::pos2(q.x * size.x, q.y * size.y)
    };

    // A tape across the chest is a little shorter than the cloth, which goes round.
    d.press("Tape");
    let half = glam::Vec2::X * 12.0;
    let at = glam::vec2(0.0, 45.0);
    d.drag(on(&d, "front", at - half), on(&d, "front", at + half));
    let [a, b] = d.ui.state().table.tape.unwrap();
    assert!((20.0..24.5).contains(&a.distance(b)), "{}", a.distance(b));

    // An edge can be pressed on the body too.
    d.press("Turn");
    d.ui.state_mut().change(|d| d.seams.retain(|s| (s.a.piece, s.b.piece) != (1, 2) || s.a.edge == 0));
    d.hangs();
    d.press("Sew");
    let p = d.ui.state().design().unwrap().pieces[0].clone();
    let hem = p.line(0);
    let low = hem[0].lerp(hem[hem.len() - 1], 0.5) + glam::Vec2::Y * 1.5;
    d.click(on(&d, "front", low));
    d.click(d.table("back", hem[0].lerp(hem[hem.len() - 1], 0.5)));
    let last = *d.ui.state().design().unwrap().seams.last().unwrap();
    assert_eq!((last.a.piece, last.a.edge, last.b.piece), (1, 0, 2), "a bag for a head");
    d.ui.key_press(Key::Delete);
    d.press("Edit");

    // What is held stays while the rest is blown about.
    d.ui.state_mut().table.pick = pattern::Pick::Piece(1);
    d.ui.run_steps(2);
    d.press("Hold it as it hangs now");
    assert_eq!(d.ui.state().table.frozen, [1]);

    // Everything in the bar under the body has room, in the smallest window too.
    d.ui.set_size(egui::vec2(1040.0, 660.0));
    d.ui.run_steps(5);
    d.press("Show");
    d.press("Stretch");
    // Whoever has heard of the colours has heard before that the seam is gone.
    d.until("the colours have changed", |a| a.table.look.as_ref().is_some_and(|l| l.heat));
    // The bar ends 348 from the right, where the tag begins.
    let mut bar: Vec<_> = ["Body", "Show", "Walk", "Wind", "Cut open"].map(|n| (n, d.button(n).rect())).to_vec();
    bar.push(("the scale", d.ui.get_by_label("+20%").rect()));
    for (name, r) in bar {
        assert!(r.right() < 1040.0 - 348.0 && r.bottom() < 660.0, "{name} is cut off: {r:?}");
    }
    d.ui.set_size(egui::vec2(1360.0, 860.0));
    d.ui.run_steps(5);

    // Cut open halfway, the front is gone but for the shoulders, and the back is not. Then it all comes back.
    let cloth = |a: &App, name: &str| {
        let mesh = &a.table.look.as_ref().unwrap().mesh;
        mesh.panels.iter().find(|p| p.name == name).map_or(0, |p| p.indices.len())
    };
    let whole = ["front", "back"].map(|n| cloth(d.ui.state(), n));
    let bar = d.button("Cut open").rect();
    d.click(bar.center());
    d.until("it is cut open", |a| cloth(a, "front") * 3 < whole[0]);
    assert!(cloth(d.ui.state(), "back") * 10 > whole[1] * 8, "the back is still there");
    d.drag(bar.center(), bar.left_center() - egui::vec2(20.0, 0.0));
    d.until("it is whole", |a| cloth(a, "front") == whole[0]);

    d.press("Walk");
    d.until("it moves", |a| a.table.look.as_ref().unwrap().moving);
    d.press("3D");
    d.until("nobody looks, so it stands still", |a| !a.table.walks);

    d.press("Pattern");
    d.ui.state_mut().table.pick = pattern::Pick::None;
    d.ui.run_steps(2);
    d.ui.state_mut().toast = None;
    d.button("Export it walking").scroll_to_me();
    d.ui.run_steps(40);
    // What the tape says changes while the cloth swings. The buttons below it stay where they are.
    let places = [[None; 3], [Some(99.9); 3], [Some(188.8); 3]].map(|girths| {
        let was = look(&d);
        let (design, mesh) = (was.design.clone(), was.mesh.clone());
        let now = platen::sew::live::Look {
            design,
            mesh,
            frame: was.frame,
            middle: was.middle,
            girths,
            ..Default::default()
        };
        d.ui.state_mut().table.look = Some(now.into());
        d.ui.step();
        d.button("Export it walking").rect().min
    });
    assert!(places.iter().all(|p| *p == places[0]), "{places:?}");
    d.press("Export it walking");
    assert!(d.ui.state().toast.is_some(), "it says that this takes a while");
    d.until("it has walked", |a| a.toast.as_ref().is_some_and(|t| t.show.is_some() || t.bad));
    let t = d.ui.state().toast.as_ref().unwrap();
    assert!(!t.bad, "{}", t.text);
    let made = std::fs::read_dir(t.show.as_ref().unwrap()).unwrap().next().unwrap().unwrap().path();
    assert_eq!(made.extension().unwrap(), "glb");
}

#[test]
fn a_design_covers_the_whole_garment_and_can_be_moved_over_a_seam() {
    let mut d = Desk::new("whole");
    let before = d.ui.state().item().layers.clone();
    d.press("Edit high-tide");
    d.press("Whole garment");
    d.until("both sides are drawn", |a| {
        let s = a.stage.as_ref().and_then(|s| s.drawn.as_ref());
        s.is_some_and(|s| s.decals.iter().any(|d| d.panel == "back") && s.decals.iter().any(|d| d.panel == "collar"))
    });
    assert_eq!(d.ui.state().item().layers.len(), 2);

    // Take hold of it on the sleeve: the sleeve moves with the body, and only what is in hand moves.
    let sleeve = |d: &Desk| {
        let a = d.ui.state();
        let p = a.item().pieces(&a.item().layers[0]).into_iter().find(|p| p.panel == "left sleeve").unwrap();
        let s = a.stage.as_ref().unwrap().drawn.as_ref().unwrap();
        let size = d.ui.ctx.content_rect().size();
        let see = |at| a.r.locate(s, size.x / size.y, p.panel, at).map(|q| egui::pos2(q.x * size.x, q.y * size.y));
        (see(glam::vec2(-6.0, 12.0)).unwrap(), p.back(glam::vec2(-6.0, 12.0)))
    };
    let ((from, held), to) = (sleeve(&d), d.spot(glam::vec2(8.0, 40.0)));
    d.drag(from, to);
    let l = d.ui.state().item().layers.clone();
    let moved = glam::vec2(l[0].x, l[0].y);
    let start = {
        let mut i = d.ui.state().item().clone();
        i.wrap(0, d.ui.state().seen(&l[0]));
        glam::vec2(i.layers[0].x, i.layers[0].y)
    };
    let want = start + glam::vec2(8.0 - held.x, held.y - 40.0);
    assert!(moved.distance(want) < 1.5, "{moved} should be near {want}");

    d.press("Undo");
    d.press("Undo");
    assert_eq!(d.ui.state().item().layers, before, "two steps back is how it was");
}

#[test]
fn a_lost_artwork_file_is_reported_not_fatal() {
    let mut d = Desk::new("lost");
    let file = d.ui.state().dir.join(SAMPLE.0);
    std::fs::remove_file(&file).unwrap();
    d.until("the loss is noticed", |a| a.art[SAMPLE.0].error.is_some());
    assert!(d.ui.state().known(SAMPLE.0).is_some(), "the last good picture stays up");
    std::fs::write(&file, SAMPLE.1).unwrap();
    d.until("it is back", |a| a.art[SAMPLE.0].error.is_none());
}

#[derive(Debug)]
struct File(PathBuf);

impl egui::DroppedFile for File {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn dropped(path: &Path) -> egui::DroppedFileHandle {
    Arc::new(File(path.into()))
}

/// `EDITOR=PhotoCraft SHOT=dir cargo test --bin platen real_editor -- --ignored` presses the button that opens the
/// editor, then waits for whoever is at it to change something and save. Draws the window at each step.
/// `EDITOR` can also be VectorCraft, Photoshop or Illustrator, and `EDITOR_APP` names another copy of it.
#[test]
#[ignore = "opens an editor on screen"]
fn the_buttons_open_a_real_editor() {
    let name = std::env::var("EDITOR").expect("EDITOR=PhotoCraft");
    let editor = *link::EDITORS.iter().find(|e| e.name == name).expect("one of the four editors");
    let out = PathBuf::from(std::env::var("SHOT").expect("SHOT=dir"));
    if let Some(app) = std::env::var_os("EDITOR_APP") {
        editor.set_home(Path::new(&app));
    }
    let mut d = Desk::new("real");
    if name == "VectorCraft" {
        d.press("Edit high-tide");
        d.press("Whole garment");
        d.press("Edit in VectorCraft");
    } else {
        let what = if name == "Illustrator" { "Shapes and lettering" } else { "Painting and photos" };
        d.press(&format!("{what} in {name}"));
    }
    let name = editor.name;
    let picture = |d: &mut Desk, n: &str| {
        for _ in 0..60 {
            d.ui.step();
            std::thread::sleep(Duration::from_millis(8));
        }
        d.ui.render().unwrap().save(out.join(format!("{name} {n}.png"))).unwrap();
    };
    d.until("the editor is linked", |a| a.links.get(name).is_some_and(|l| l.1 == LinkState::Live));
    picture(&mut d, "1 linked");
    d.until("unsaved work shows", |a| a.art.values().any(|s| s.draft > Some(0)));
    picture(&mut d, "2 drawing");
    d.until("it is saved", |a| a.art.values().all(|s| s.draft.is_none() && !s.loading));
    picture(&mut d, "3 saved");
    assert!(d.ui.state().links.contains_key(name), "it was saved, not just closed");
    d.until("the editor is closed", |a| !a.links.contains_key(name));
    assert!(d.ui.state().toast.as_ref().is_none_or(|t| !t.bad));
}

/// `SHOT=file.png cargo test --bin platen shot -- --ignored` draws the window to a file.
/// `SHOT_DIR` opens another project; `SHOT_PRESS` does things first: "Sizes|XL|600,300|wait 5|drop picture.png".
#[test]
#[ignore = "draws pictures for people"]
fn shot() {
    let mut d = Desk::new("shot");
    let small = std::env::var("SHOT_SMALL").is_ok();
    let set = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
    if let Some(p) = set("SHOT_DIR") {
        let copy = d.copy_of(Path::new(&p));
        let project = Project::load(&copy).unwrap();
        d.ui = open(copy, project, 2.0);
    } else {
        let (dir, project) = home::resume(None).unwrap();
        d.ui = open(dir, project, 2.0);
    }
    let rest = |d: &mut Desk| {
        for _ in 0..150 {
            d.ui.step();
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    if small {
        d.ui.set_size(egui::vec2(1040.0, 660.0));
    }
    rest(&mut d);
    for what in set("SHOT_PRESS").iter().flat_map(|s| s.split('|')) {
        if let Some(s) = what.strip_prefix("wait ") {
            let until = Instant::now() + Duration::from_secs(s.parse().unwrap());
            while Instant::now() < until {
                d.ui.step();
                std::thread::sleep(Duration::from_millis(8));
            }
        } else if let Some((x, y)) = what.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) {
            d.click(egui::pos2(x, y));
        } else if let Some(path) = what.strip_prefix("drop ") {
            d.ui.input_mut().dropped_files.push(dropped(Path::new(path)));
        } else {
            d.button(what).click();
        }
        rest(&mut d);
    }
    d.ui.render().unwrap().save(set("SHOT").expect("SHOT=file.png")).unwrap();
}

/// `FILM=dir SHOT_DIR=project cargo test --release --bin platen film -- --ignored` draws the frames of the film in
/// the README, 25 a second.
#[test]
#[ignore = "draws pictures for people"]
fn film() {
    let out = PathBuf::from(std::env::var("FILM").expect("FILM=dir"));
    std::fs::create_dir_all(&out).unwrap();
    let mut d = Desk::new("film");
    let dir = d.copy_of(Path::new(&std::env::var("SHOT_DIR").expect("SHOT_DIR=project")));
    let project = Project::load(&dir).unwrap();
    d.ui = open(dir, project, 1.0);
    let mut n = 0;
    let mut at = egui::pos2(720.0, 640.0);
    d.ui.hover_at(at);
    for _ in 0..120 {
        d.ui.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut frame = |d: &mut Desk| {
        // 25 frames a second of the film are 60 of the window.
        n += 1;
        for _ in 0..if n % 5 < 2 { 3 } else { 2 } {
            d.ui.step();
        }
        d.ui.render().unwrap().save(out.join(format!("{n:04}.png"))).unwrap();
    };
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let mut go = |d: &mut Desk, to: egui::Pos2, frames: usize, frame: &mut dyn FnMut(&mut Desk)| {
        let from = at;
        for i in 1..=frames {
            at = from + (to - from) * ease(i as f32 / frames as f32);
            d.ui.hover_at(at);
            frame(d);
        }
    };
    let hold = |d: &mut Desk, frames: usize, frame: &mut dyn FnMut(&mut Desk)| (0..frames).for_each(|_| frame(d));
    macro_rules! press {
        ($label:expr, $hold:expr) => {{
            let p = d.button($label).rect().center();
            go(&mut d, p, 11, &mut frame);
            d.ui.drag_at(p);
            d.ui.drop_at(p);
            hold(&mut d, $hold, &mut frame);
        }};
    }
    hold(&mut d, 10, &mut frame);
    // Take hold of the art and carry it across the chest.
    let (c, half) = d.outline();
    let (from, to) = (d.spot(c), d.spot(c + glam::vec2(-8.0, 1.0)));
    go(&mut d, from, 12, &mut frame);
    d.ui.drag_at(from);
    go(&mut d, to, 16, &mut frame);
    d.ui.drop_at(to);
    hold(&mut d, 4, &mut frame);
    // And a corner of it, to make it larger.
    let (c, _) = d.outline();
    let (corner, out_to) = (d.spot(c + half * glam::vec2(1.0, -1.0)), d.spot(c + half * glam::vec2(1.9, -1.9)));
    go(&mut d, corner, 9, &mut frame);
    d.ui.drag_at(corner);
    go(&mut d, out_to, 14, &mut frame);
    d.ui.drop_at(out_to);
    hold(&mut d, 6, &mut frame);
    press!("Full front", 14);
    press!("Back", 24);
    press!("Flat", 26);
    press!("3D", 22);
    press!("Navy", 12);
    press!("Forest", 12);
    press!("Colours", 34);
    press!("Hoodie", 4);
    press!("3D", 26);
    press!("Mug", 26);
    press!("Cap", 26);
    press!("T-shirt", 20);
    // To the cutting table. Nobody needs to see it being dressed.
    press!("Change its pattern…", 0);
    d.hangs();
    hold(&mut d, 30, &mut frame);
    // The cloth keeps its own time, so from here on the film is drawn no faster than life.
    let mut live = |d: &mut Desk| {
        let began = Instant::now();
        frame(d);
        std::thread::sleep(Duration::from_millis(40).saturating_sub(began.elapsed()));
    };
    let walk = d.button("Walk").rect().center();
    go(&mut d, walk, 11, &mut live);
    d.click(walk);
    hold(&mut d, 75, &mut live);
}

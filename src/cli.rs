//! The same engine without a window, for scripts and shops.

use platen::export::{self, Want};
use platen::own::{self, HEIGHTS, SIDES, STRETCHED, Side, Surface, Up};
use platen::products::Method;
use platen::project::{Dye, Item, Project, free_name};
use platen::render::Renderer;
use platen::sculta::{self, Sculta};
use platen::sew::live;
use platen::shelf::Shelf;
use platen::study::{self, Level};
use platen::{link, model, print, products};
use std::path::{Path, PathBuf};

pub const HELP: &str = "\
Platen: design merch, see it on real cloth, send it to print.

  platen [PROJECT]                         open the app
  platen check PROJECT                     list print problems; exits 1 if any would ruin a print
  platen export PROJECT [--out DIR]        mockups, print files, films, spec sheet, patterns,
                                           and a page and a moving picture of each product turning round
       [--mockups] [--prints] [--films] [--spec] [--spin] [--patterns]   only these
       [--size PX] [--tall 1.25] [--clear] mockup width, height for that width, and a transparent background
       [--worn]                            every garment on somebody as well
       [--quick]                           mockups as on screen rather than as photographs
  platen mockup ART --out FILE.png         one picture of artwork on a product
       [--product ID] [--color NAME|#RRGGBB] [--area NAME] [--all-over] [--size PX] [--clear] [--quick] [--worn]
  platen psd MOCKUP.psd ART --out FILE.png [--layer NAME]
                                           fill a Photoshop mockup's smart object (needs PhotoCraft or Photoshop)
  platen products                          list products, colours and print areas
  platen add MODEL.glb PROJECT --height CM put a product of your own in a project, from a 3D model
       [--width CM | --depth CM]           measure another side instead
       [--name NAME] [--side Front,Back] [--area WxH] [--art FILE]
       [--up x|y|z|-x|-y|-z] [--surface glossy|satin|matte|fabric] [--sizes S=18,L=24]
  platen add RECIPE.sculta PROJECT         the same from a recipe, which says itself how large it is
  platen sculta [WISH]                     get Sculta, the free program that builds recipes, and print what to
                                           ask an AI for a recipe for, say, \"a steel bottle, 24 cm tall\"
  platen --version
";

struct Args {
    free: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse(args: &[String], with_value: &[&str], without: &[&str]) -> Result<Self, String> {
        let mut out = Self { free: vec![], flags: vec![] };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.strip_prefix("--") {
                Some(f) if with_value.contains(&f) => {
                    let v = it.next().ok_or_else(|| format!("--{f} needs a value"))?;
                    out.flags.push((f.into(), Some(v.clone())));
                }
                Some(f) if without.contains(&f) => out.flags.push((f.into(), None)),
                Some(f) => return Err(format!("Unknown option --{f}. Try platen --help")),
                None => out.free.push(a.clone()),
            }
        }
        Ok(out)
    }

    fn has(&self, f: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == f)
    }

    fn value(&self, f: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(n, _)| n == f).and_then(|(_, v)| v.as_deref())
    }

    fn take(&self, i: usize, what: &str) -> Result<&str, String> {
        self.free.get(i).map(String::as_str).ok_or_else(|| format!("Missing {what}. Try platen --help"))
    }

    fn size(&self, or: u32) -> Result<u32, String> {
        match self.value("size").map(str::parse) {
            None => Ok(or),
            Some(Ok(n @ 64..=8192)) => Ok(n),
            _ => Err("--size takes pixels from 64 to 8192".into()),
        }
    }
}

/// Runs a subcommand. `None` means the arguments ask for the window instead.
pub fn run(args: &[String]) -> Option<Result<i32, String>> {
    let rest = args.get(1..).unwrap_or_default();
    Some(match args.first()?.as_str() {
        "check" => check(rest),
        "export" => export(rest),
        "mockup" => mockup(rest),
        "psd" => psd(rest),
        "products" => list(),
        "add" => add(rest),
        "sculta" => recipes(rest),
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(0)
        }
        "--version" | "-V" => {
            println!("platen {}", platen::update::VERSION);
            Ok(0)
        }
        f if f.starts_with('-') => Err(format!("Unknown option {f}. Try platen --help")),
        _ => return None,
    })
}

/// Accept the folder or the project.json inside it.
pub fn project_dir(arg: &str) -> PathBuf {
    let p = Path::new(arg);
    if p.is_file() { p.parent().unwrap_or(p).to_path_buf() } else { p.to_path_buf() }
}

fn check(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &[])?;
    let dir = project_dir(a.take(0, "PROJECT")?);
    let project = Project::load(&dir)?;
    let mut shelf = Shelf::new(&dir);
    let mut worst = Level::Good;
    for item in &project.items {
        for l in item.layers.iter().filter(|l| !l.hidden) {
            let known = shelf.get(&l.file)?;
            println!("{}, {}: {} ({})", item.product().name, l.area, l.file, l.method.name());
            let mut told: Vec<String> = vec![];
            for dye in &item.lineup {
                for f in study::check(&known.study, l, item, dye) {
                    worst = worst.max(f.level);
                    let mark = ["ok  ", "warn", "STOP"][f.level as usize];
                    let text = format!("  {mark}  {}. {}", f.title, f.detail);
                    if !told.contains(&text) {
                        println!("{text}");
                        told.push(text);
                    }
                }
            }
        }
    }
    Ok(i32::from(worst == Level::Stop))
}

fn export(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(
        args,
        &["out", "size", "tall"],
        &["mockups", "prints", "films", "spec", "spin", "patterns", "clear", "quick", "worn"],
    )?;
    let dir = project_dir(a.take(0, "PROJECT")?);
    let project = Project::load(&dir)?;
    let all = !["mockups", "prints", "films", "spec", "spin", "patterns"].iter().any(|f| a.has(f));
    let want = Want {
        mockups: all || a.has("mockups"),
        prints: all || a.has("prints"),
        films: all || a.has("films"),
        spec: all || a.has("spec"),
        spin: all || a.has("spin"),
        patterns: all || a.has("patterns"),
        size: a.size(2000)?,
        tall: match a.value("tall") {
            None => 1.0,
            Some(t) => {
                t.parse().ok().filter(|t| (0.5..=2.0).contains(t)).ok_or("--tall takes a number from 0.5 to 2")?
            }
        },
        clear: a.has("clear"),
        photo: !a.has("quick"),
        worn: a.has("worn"),
    };
    let out = a.value("out").map_or_else(|| dir.join("Exports"), PathBuf::from);
    let files =
        export::run(&project, &mut Shelf::new(&dir), &mut Renderer::headless()?, want, &out, &mut |_, what| {
            eprintln!("{what}");
            true
        })?;
    files.iter().for_each(|f| println!("{}", f.display()));
    Ok(0)
}

fn mockup(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["out", "product", "color", "area", "size"], &["clear", "all-over", "quick", "worn"])?;
    let art = Path::new(a.take(0, "ART")?);
    let out = a.value("out").ok_or("Say where to save it with --out FILE.png")?;
    let id = a.value("product").unwrap_or("tee");
    let product = products::find(id).ok_or_else(|| format!("No product called {id}. See platen products"))?;
    let mut item = Item::new(product);
    if let Some(c) = a.value("color") {
        item.color = match product.colors.iter().find(|s| s.name.eq_ignore_ascii_case(c)) {
            Some(s) => Dye::from(s),
            None => Dye {
                name: c.into(),
                rgb: hex(c).ok_or_else(|| format!("No colour called {c}. See platen products"))?,
                heather: false,
            },
        };
    }
    let area = match a.value("area") {
        None => &product.areas[0],
        Some(n) => product
            .areas
            .iter()
            .find(|x| x.name.eq_ignore_ascii_case(n))
            .ok_or_else(|| format!("No print area called {n}"))?,
    };
    let dir = art.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let file = art.file_name().ok_or("ART must be a file")?.to_string_lossy().into_owned();
    let mut shelf = Shelf::new(dir);
    let known = shelf.get(&file)?;
    let aspect = known.image.height() as f32 / known.image.width() as f32;
    item.layers.push(item.place(&file, aspect, known.study.visible, area));
    if a.has("all-over") {
        if !product.methods.contains(&Method::AllOver) {
            return Err(format!("A {} cannot be printed all over", product.name.to_lowercase()));
        }
        item.wrap(0, known.study.visible);
    }
    let mut r = Renderer::headless()?;
    let camera = platen::render::Camera { yaw: area.yaw, pitch: area.pitch, ..Default::default() };
    let mut s = export::dressed(&mut r, &mut shelf, &item, &item.color, camera)?;
    s.backdrop = (!a.has("clear")).then_some(Project::blank("").backdrop);
    if a.has("worn") {
        let design =
            export::wearable(&item).ok_or_else(|| format!("Nobody wears a {}", product.name.to_lowercase()))?;
        s.live = Some(live::worn(&design, live::FINE)?.into());
    }
    let size = a.size(2000)?;
    print::write_png(Path::new(out), &export::picture(&mut r, &s, size, size, !a.has("quick"))?, 144.0)?;
    Ok(0)
}

pub fn hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let at = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

fn psd(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["out", "layer"], &[])?;
    let (psd, art) = (Path::new(a.take(0, "MOCKUP.psd")?), Path::new(a.take(1, "ART")?));
    let out = a.value("out").ok_or("Say where to save it with --out FILE.png")?;
    link::fill_psd(psd, a.value("layer"), &link::read(art, 3600)?, Path::new(out))?;
    Ok(0)
}

fn list() -> Result<i32, String> {
    for p in products::PRODUCTS {
        println!("{}  {}, {}", p.id, p.name, p.blank);
        for a in p.areas {
            let s: Vec<String> = a.sizes.iter().map(|s| format!("{:.1} × {:.1} cm", s[0], s[1])).collect();
            println!("    {}: {}", a.name, s.join(" or "));
        }
        println!("    {}", p.colors.iter().map(|c| c.name).collect::<Vec<_>>().join(", "));
    }
    Ok(0)
}

/// One of a few words, whatever the case it is written in.
fn pick<T: Copy>(flag: &str, said: &str, of: &[(T, &str)]) -> Result<T, String> {
    let found = of.iter().find(|o| o.1.eq_ignore_ascii_case(said.trim()));
    let all = || of.iter().map(|o| o.1.to_lowercase()).collect::<Vec<_>>().join(", ");
    found.map(|o| o.0).ok_or_else(|| format!("--{flag} takes one of {}, not {said}", all()))
}

fn centimetres(flag: &str, said: &str, (least, most): (f32, f32)) -> Result<f32, String> {
    let cm = said.trim().trim_end_matches("cm").trim().parse::<f32>().ok().filter(|v| (least..=most).contains(v));
    cm.ok_or_else(|| format!("--{flag} takes centimetres from {least} to {most}, not {said}"))
}

fn recipes(args: &[String]) -> Result<i32, String> {
    let wish = Args::parse(args, &[], &[])?.free.join(" ");
    let tools = crate::app::home::tools();
    let sculta = Sculta::find(&tools).map_or_else(
        || {
            eprintln!("Getting Sculta from {}", sculta::SITE);
            Sculta::get(&tools)
        },
        Ok,
    )?;
    if wish.trim().is_empty() {
        println!("Sculta is in {}", tools.display());
    } else {
        print!("{}", sculta.ask(&wish)?);
    }
    Ok(0)
}

fn add(args: &[String]) -> Result<i32, String> {
    const SIDE: [&str; 3] = ["width", "height", "depth"];
    let others = ["name", "side", "area", "art", "up", "surface", "sizes"];
    let a = Args::parse(args, &[&SIDE[..], &others].concat(), &[])?;
    let (from, dir) = (Path::new(a.take(0, "MODEL.glb")?), project_dir(a.take(1, "PROJECT")?));
    let missing = "Recipes need Sculta, a free program by others. To get it: platen sculta";
    let recipe = sculta::readable(from).then(|| {
        let text = std::fs::read_to_string(from).map_err(|e| format!("{}: {e}", from.display()));
        Ok::<_, String>((text?, Sculta::find(&crate::app::home::tools()).ok_or(missing)?))
    });
    let recipe = recipe.transpose()?;
    if recipe.is_none() && !model::readable(from) {
        return Err("The model must be a .glb or .gltf file. Most 3D programs and generators can save one".into());
    }
    // Everything is understood before anything is written.
    let up = a.value("up").map(|v| pick("up", v, &Up::ALL)).transpose()?;
    let surface = a.value("surface").map(|v| pick("surface", v, &Surface::ALL)).transpose()?;
    let mut sides: Vec<Side> = vec![];
    for s in a.value("side").unwrap_or("Front").split(',') {
        let side = pick("side", s, &Side::ALL)?;
        if !sides.contains(&side) {
            sides.push(side);
        }
    }
    let area = match a.value("area").map(|v| v.split_once(['x', 'X', '×']).ok_or(v)) {
        None => None,
        Some(Ok((w, h))) => Some([centimetres("area", w, SIDES)?, centimetres("area", h, SIDES)?]),
        Some(Err(v)) => return Err(format!("--area takes a width and a height, as in 8x12, not {v}")),
    };
    let sizes = a.value("sizes").unwrap_or_default().split(',').filter(|s| !s.trim().is_empty());
    let mut sizes: Vec<(String, f32)> = sizes
        .map(|s| {
            let (name, cm) = s.split_once('=').ok_or("--sizes takes names and heights, as in S=18,L=24")?;
            Ok((name.trim().to_string(), centimetres("sizes", cm, HEIGHTS)?))
        })
        .collect::<Result<_, String>>()?;
    sizes.sort_by(|a, b| a.1.total_cmp(&b.1));
    let given: Vec<(usize, f32)> = SIDE
        .iter()
        .enumerate()
        .filter_map(|(n, f)| Some((n, centimetres(f, a.value(f)?, HEIGHTS))))
        .map(|(n, cm)| Ok((n, cm?)))
        .collect::<Result<_, String>>()?;
    let real = match (&given[..], sizes.first()) {
        ([one], None) => Some(*one),
        ([], Some(s)) => Some((1, s.1)),
        ([], None) if recipe.is_some() => None,
        ([], None) => {
            let (lo, hi) = model::read(from)?.bounds();
            let [w, h, d] = ((hi - lo) * 100.0).to_array();
            return Err(format!(
                "How large is it really? Give one measurement in cm, such as --height 24; the others follow. \
                 The file itself says {w:.1} wide, {h:.1} high and {d:.1} deep, which is often not true"
            ));
        }
        _ => {
            return Err(
                "Give one measurement only, or --sizes with the height of each. The others follow from it".into()
            );
        }
    };

    let (dir, mut project) = crate::app::home::open(&dir)?;
    let art = a.value("art").map(|art| -> Result<_, String> {
        let (art, folder) = (Path::new(art), dir.join("art"));
        let stem = art.file_stem().unwrap_or_default().to_string_lossy();
        let to = free_name(&folder, &stem, &platen::art::extension(art));
        platen::shelf::Art::open(art)?;
        std::fs::copy(art, &to).map_err(|e| format!("{}: {e}", art.display()))?;
        Ok(format!("art/{}", to.file_name().unwrap_or_default().to_string_lossy()))
    });
    let art = art.transpose()?;
    let mut shelf = Shelf::new(&dir);
    let mut item = Item::own(match &recipe {
        Some((text, sculta)) => {
            own::build(&dir, &from.file_stem().unwrap_or_default().to_string_lossy(), text, sculta)?
        }
        None => own::import(&dir, from)?,
    });
    let mut lost = vec![];
    item.alter(|o| {
        if let Some(name) = a.value("name") {
            o.name = name.into();
        }
        o.surface = surface.unwrap_or_default();
        if let Some(up) = up {
            o.stand(up);
        }
        if let Some((side, cm)) = real {
            o.grow(cm / o.measures()[side]);
        }
        if !sizes.is_empty() {
            o.sizes = std::mem::take(&mut sizes);
        }
        let found: Vec<_> = sides.iter().map(|s| (*s, o.suggest(*s))).collect();
        lost = found.iter().filter(|f| f.1.is_none()).map(|f| f.0).collect();
        o.areas = found.into_iter().filter_map(|f| f.1).collect();
        o.areas.iter_mut().for_each(|s| s.size = area.unwrap_or(s.size));
    });
    if let Some(s) = lost.first() {
        let _ = std::fs::remove_file(dir.join(&item.product)); // nothing uses it
        return Err(format!("There is nowhere to print on the {} of this model", s.name().to_lowercase()));
    }
    project.add(item, |f| shelf.get(f).map_or([0.0, 0.0, 1.0, 1.0], |a| a.study.visible));
    if let Some(file) = art {
        let known = shelf.get(&file)?;
        let (aspect, seen) = (known.image.height() as f32 / known.image.width() as f32, known.study.visible);
        let item = project.item_mut();
        item.layers = item.product().areas.iter().map(|a| item.place(&file, aspect, seen, a)).collect();
    }
    project.save(&dir)?;
    let product = project.item().product();
    let [w, h, d] = project.item().own.as_ref().map_or([0.0; 3], |o| o.measures().to_array());
    println!("{}: {w:.1} cm wide, {h:.1} high, {d:.1} deep", product.name);
    for a in product.areas {
        let bends =
            if a.stretch > STRETCHED { ". The surface curves both ways here; a smaller area is truer" } else { "" };
        let off = if a.cover < 0.98 { ". Part of it is off the product" } else { "" };
        println!("    {}: {:.1} × {:.1} cm{bends}{off}", a.name, a.size(false).x, a.size(false).y);
    }
    Ok(0)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A phone case as a drawing program saves it: lying on its back, in metres.
    pub fn phone_case(to: &Path) {
        use base64::Engine;
        let (points, sides) =
            ([-1.0_f32, 1.0], [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]]);
        let mut data: Vec<u8> = vec![];
        for n in 0..8 {
            let at = [points[n >> 2] * 0.036, points[n >> 1 & 1] * 0.005, points[n & 1] * 0.0735];
            data.extend(at.iter().flat_map(|v| v.to_le_bytes()));
        }
        for [a, b, c, d] in sides {
            data.extend([a, b, c, a, c, d].iter().flat_map(|i: &u16| i.to_le_bytes()));
        }
        let text = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":8,"type":"VEC3"}},
                         {{"bufferView":1,"componentType":5123,"count":36,"type":"SCALAR"}}],
            "bufferViews":[{{"buffer":0,"byteLength":96}},{{"buffer":0,"byteOffset":96,"byteLength":72}}],
            "buffers":[{{"byteLength":168,"uri":"data:application/octet-stream;base64,{}"}}]}}"#,
            base64::engine::general_purpose::STANDARD.encode(data)
        );
        std::fs::write(to, text).unwrap();
    }

    #[test]
    fn a_phone_case_goes_from_a_model_to_a_print_file() {
        let root = std::env::temp_dir().join(format!("platen-cli-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = |f: &str| root.join(f).to_string_lossy().into_owned();
        phone_case(Path::new(&path("case.gltf")));
        image::RgbaImage::from_pixel(600, 1200, image::Rgba([200, 30, 40, 255])).save(path("stripe.png")).unwrap();
        let go = |line: &str| {
            let file = |w: &str| ["case.gltf", "stripe.png", "mine"].contains(&w);
            let words = line.split(' ').map(|w| if file(w) { path(w) } else { w.replace('_', " ") });
            run(&words.collect::<Vec<_>>()).unwrap()
        };

        let no = go("add case.gltf mine").unwrap_err();
        assert!(no.contains("7.2 wide, 1.0 high and 14.7 deep"), "{no}");
        for wrong in [
            "add stripe.png mine --height 14",
            "add case.gltf mine --height 900",
            "add case.gltf mine --height 14 --width 7",
            "add case.gltf mine --height 14 --area 8",
            "add case.gltf mine --height 14 --side inside",
            "add case.gltf mine --height 14 --up w",
            "add case.gltf mine --sizes S",
        ] {
            assert!(go(wrong).is_err(), "{wrong}");
            assert!(!root.join("mine").exists(), "{wrong} must leave nothing behind");
        }

        // Twice as tall as the file says: everything follows from the one measurement.
        assert_eq!(
            go(
                "add case.gltf mine --up z --height 29.4 --name My_case --side Front,Back --area 10x20 --surface matte --art stripe.png"
            ),
            Ok(0)
        );
        let project = Project::load(&root.join("mine")).unwrap();
        let item = project.item();
        let own = item.own.as_ref().unwrap();
        assert!(own.measures().abs_diff_eq(glam::Vec3::new(14.4, 29.4, 2.0), 0.01), "{}", own.measures());
        assert_eq!((own.name.as_str(), own.surface), ("My case", Surface::Matte));
        assert_eq!(item.layers.iter().map(|l| l.area.as_str()).collect::<Vec<_>>(), ["Front", "Back"]);
        assert_eq!(go("check mine"), Ok(0));
        assert_eq!(go("export mine --prints --mockups --size 200"), Ok(0));
        let print = image::open(root.join("mine/Exports/Print files/My case - Front.png")).unwrap().into_rgba8();
        let (pixels, at) = (print.enumerate_pixels(), |cm: f32| cm / 2.54 * 300.0);
        let wide = pixels.filter(|(_, y, p)| *y == print.height() / 2 && p[3] > 127).count() as f32;
        assert!((print.width() as f32 - at(10.0)).abs() < 2.0 && (print.height() as f32 - at(20.0)).abs() < 2.0);
        assert!((wide - at(item.layers[0].width)).abs() < 2.0, "{wide}");
        assert!(root.join("mine/Exports/Mockups/My case - White - Back.png").is_file());

        // The artwork at hand goes onto the next one, and no two may be called the same.
        assert_eq!(go("add case.gltf mine --depth 14.7 --name My_case"), Ok(0));
        let project = Project::load(&root.join("mine")).unwrap();
        assert_eq!((project.item().product().name, project.item().layers.len()), ("My case 2", 1));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn arguments_are_checked() {
        let args = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let a = Args::parse(&args("p --size 800 --clear"), &["size"], &["clear"]).unwrap();
        assert!(a.has("clear") && a.size(1).unwrap() == 800 && a.free == ["p"]);
        assert!(Args::parse(&args("p --sise 800"), &["size"], &[]).is_err());
        assert!(Args::parse(&args("p --size"), &["size"], &[]).is_err());
        assert!(Args::parse(&args("p --size 9"), &["size"], &[]).unwrap().size(1).is_err());
        assert!(run(&args("some/folder")).is_none(), "a bare path opens the window");
        assert!(run(&args("--nope")).unwrap().is_err());
    }

    #[test]
    fn colours_parse() {
        assert_eq!(hex("#1C2437"), Some([0x1c, 0x24, 0x37]));
        assert_eq!(hex("1c243"), None);
        assert_eq!(hex("éé34"), None);
    }
}

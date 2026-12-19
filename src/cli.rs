//! The same engine without a window, for scripts and shops.

use platen::export::{self, Want};
use platen::products::Method;
use platen::project::{Dye, Item, Project};
use platen::render::Renderer;
use platen::shelf::Shelf;
use platen::study::{self, Level};
use platen::{link, print, products};
use std::path::{Path, PathBuf};

pub const HELP: &str = "\
Platen: design merch, see it on real cloth, send it to print.

  platen [PROJECT]                         open the app
  platen check PROJECT                     list print problems; exits 1 if any would ruin a print
  platen export PROJECT [--out DIR]        mockups, print files, films and spec sheet
       [--mockups] [--prints] [--films] [--spec]   only these
       [--size PX] [--clear]               mockup size, and a transparent background
  platen mockup ART --out FILE.png         one picture of artwork on a product
       [--product ID] [--color NAME|#RRGGBB] [--area NAME] [--all-over] [--size PX] [--clear]
  platen psd MOCKUP.psd ART --out FILE.png [--layer NAME]
                                           fill a Photoshop mockup's smart object (needs PhotoCraft)
  platen products                          list products, colours and print areas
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
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(0)
        }
        "--version" | "-V" => {
            println!("platen {}", env!("CARGO_PKG_VERSION"));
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
    let a = Args::parse(args, &["out", "size"], &["mockups", "prints", "films", "spec", "clear"])?;
    let dir = project_dir(a.take(0, "PROJECT")?);
    let project = Project::load(&dir)?;
    let all = !["mockups", "prints", "films", "spec"].iter().any(|f| a.has(f));
    let want = Want {
        mockups: all || a.has("mockups"),
        prints: all || a.has("prints"),
        films: all || a.has("films"),
        spec: all || a.has("spec"),
        size: a.size(2000)?,
        clear: a.has("clear"),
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
    let a = Args::parse(args, &["out", "product", "color", "area", "size"], &["clear", "all-over"])?;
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
    let size = a.size(2000)?;
    print::write_png(Path::new(out), &r.image(&s, size, size)?, 144.0)?;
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

#[cfg(test)]
mod tests {
    use super::*;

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

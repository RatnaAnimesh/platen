//! Products from words. Any AI chat can write a recipe for Sculta, a free modelling program by others, and Sculta
//! builds it: exact, offline, in a moment.
//!
//! Sculta is under the GPL, so it stays a program of its own that Platen starts, and it is fetched only when
//! somebody asks for it.

use crate::link::{Temp, finish, quiet};
use crate::model::{self, Raw};
use crate::update::{fetch, intact, unpack};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

pub const SITE: &str = "https://github.com/wrong-nebula/sculta";
const VERSION: &str = "0.4.7";
/// What that version was when it was tried with Platen. Anything else is not installed.
const FILES: [(&str, &str, &str, &str); 6] = [
    ("macos", "aarch64", "macos-aarch64.tar.gz", "5dad2c36edd2341759995ee164d1462e0f54d67aeedbf73d1cc2a4467e7ae554"),
    ("macos", "x86_64", "macos-x86_64.tar.gz", "df10df3d161469af1540b35d14dcd3450871097845d17a4dda5904c4a93af9cc"),
    (
        "linux",
        "aarch64",
        "linux-aarch64-musl.tar.gz",
        "214a9b47ebfdcca1d7e2f16b012c8f73300663c81f85b783384d12f1ae4e532d",
    ),
    ("linux", "x86_64", "linux-x86_64-musl.tar.gz", "6372c368ff2fd2c5525d400ef1746ea8765617c0c0f701809933027d6d107f29"),
    ("windows", "x86_64", "windows-x86_64.zip", "e3219806d314595138a8cba5ab9cbee6c8dc3f2d212ceaa5bbff75808eb30eea"),
    // Windows on Arm runs the other one.
    ("windows", "aarch64", "windows-x86_64.zip", "e3219806d314595138a8cba5ab9cbee6c8dc3f2d212ceaa5bbff75808eb30eea"),
];

/// Nothing real takes a tenth of this.
const LONG: Duration = Duration::from_secs(60);

/// The program, ready to start.
#[derive(Clone, Debug)]
pub struct Sculta(PathBuf);

/// Whether a file is a recipe.
pub fn readable(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sculta"))
}

/// The recipe in what a chat answered. They wrap it in ``` and like to talk around it.
pub fn recipe(said: &str) -> Option<String> {
    let block = said.split("```").skip(1).step_by(2).max_by_key(|b| b.len());
    let text = match block.map(|b| b.split_once('\n').unwrap_or(("", b))) {
        None => said,
        Some((_, inside)) => inside, // the first line only names the language
    };
    // Some line is like `cup = revolve(`. Sculta itself is better at saying what is wrong with the rest.
    let word = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_');
    let makes =
        |l: &str| l.split_once('=').and_then(|(n, m)| Some(word(n.trim()) && word(m.split_once('(')?.0.trim())));
    (text.len() < 100_000 && text.lines().any(|l| makes(l) == Some(true))).then(|| format!("{}\n", text.trim()))
}

/// What a recipe calls what it makes, in its first line.
pub fn name(recipe: &str) -> Option<&str> {
    let name = recipe.lines().next()?.strip_prefix('#')?.trim();
    (1..=40).contains(&name.chars().count()).then_some(name)
}

impl Sculta {
    fn at(tools: &Path) -> PathBuf {
        tools.join(format!("sculta-{VERSION}{}", std::env::consts::EXE_SUFFIX))
    }

    /// The copy Platen has fetched into `tools` before.
    pub fn find(tools: &Path) -> Option<Self> {
        Some(Self(Self::at(tools))).filter(|s| s.0.is_file())
    }

    /// Fetch it from its makers.
    pub fn get(tools: &Path) -> Result<Self, String> {
        let here = |f: &&(&str, &str, &str, &str)| f.0 == std::env::consts::OS && f.1 == std::env::consts::ARCH;
        let (_, _, file, sum) = FILES.iter().find(here).ok_or("There is no Sculta for this kind of computer")?;
        let temp = Temp::new("sculta")?;
        let archive = temp.0.join(file);
        if !fetch(&format!("{SITE}/releases/download/v{VERSION}/sculta-{file}"), &archive) {
            return Err("Could not get Sculta from GitHub. Check your connection and try again".into());
        }
        intact(&archive, sum)
            .and_then(|()| unpack(&archive, &temp.0))
            .map_err(|e| format!("Could not get Sculta: {e}"))?;
        let fresh = temp.0.join(format!("sculta{}", std::env::consts::EXE_SUFFIX));
        let mut c = quiet(&fresh);
        c.arg("--version");
        finish(c, "Sculta")?;

        let (program, half) = (Self::at(tools), tools.join(format!("sculta-{}.part", std::process::id())));
        let moved = std::fs::create_dir_all(tools)
            .and_then(|()| std::fs::copy(&fresh, &half)) // another disk, perhaps
            .and_then(|_| std::fs::rename(&half, &program));
        moved.map_err(|e| format!("Could not save Sculta in {}: {e}", tools.display()))?;
        Ok(Self(program))
    }

    /// What to send to an AI chat to get a recipe for something.
    pub fn ask(&self, wish: &str) -> Result<String, String> {
        let mut c = quiet(&self.0);
        c.arg("spec");
        let language = finish(c, "Sculta")?;
        Ok(format!(
            "Write a recipe for Sculta, a program that builds 3D models from text. I need a blank product to print my \
             artwork on:\n\n{}\n\n\
             - Answer with the whole recipe in one code block, every time, also when I ask for changes.\n\
             - The first line is a comment with a short name for it, as in: # Water bottle\n\
             - Then units(\"cm\"), and real sizes throughout. Where I gave none, use the usual ones for such a product.\n\
             - It stands as it is used: z is up, its front faces -y, and its middle is at x=0, y=0.\n\
             - Get the outline right, with rounded edges where the real thing has them. Use segs=96 for round parts.\n\
             - Keep the places people print on smooth: no logos, lettering or grooves there.\n\
             - Names of helper shapes start with _. Parts that touch overlap by 0.02.\n\
             - Do not use load, and no materials.\n\n\
             Its language, in brief:\n\n{}\n",
            wish.trim(),
            language.trim()
        ))
    }

    /// Build a recipe. What goes wrong is said in Sculta's own words, for whoever wrote the recipe.
    pub fn build(&self, recipe: &str) -> Result<Raw, String> {
        self.within(LONG, recipe)
    }

    fn within(&self, limit: Duration, recipe: &str) -> Result<Raw, String> {
        let temp = Temp::new("recipe")?;
        let [from, to, said] = ["product.sculta", "product.glb", "said.txt"].map(|f| temp.0.join(f));
        let io = |e: std::io::Error| format!("Could not run Sculta: {e}");
        std::fs::write(&from, recipe).map_err(io)?;
        let mut c = quiet(&self.0);
        // A recipe comes from anywhere, so it may not open files.
        c.args(["eval", "--scene", "--no-fs", "--unit", "cm", "--out"]).arg(&to).arg(&from);
        c.current_dir(&temp.0).stdin(Stdio::null()).stdout(Stdio::null());
        c.stderr(std::fs::File::create(&said).map_err(io)?);
        let (mut run, since) = (c.spawn().map_err(io)?, Instant::now());
        let done = loop {
            match run.try_wait().map_err(io)? {
                Some(done) => break done,
                None if since.elapsed() > limit => {
                    let _ = run.kill();
                    let _ = run.wait();
                    return Err("It takes too long to build. Make it simpler".into());
                }
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        if !done.success() {
            let said = std::fs::read(&said).unwrap_or_default();
            let said = String::from_utf8_lossy(&said);
            let error = said.split_once("ERR:").map_or("It stopped without saying why", |s| s.1.trim());
            return Err(error.chars().take(2000).collect());
        }
        model::read(&to)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::own::{self, Side};
    use crate::project::Item;
    use glam::Vec3;

    pub const BOTTLE: &str = "# Steel bottle
units(\"cm\")
_body = revolve([(0, 0), (3.2, 0), (3.5, 0.3), (3.5, 17), (1.6, 20.5), (1.6, 21.5), (0, 21.5)], segs=96)
_cap = cyl(1.9, 2.6, segs=96, z0=21.4)
bottle = _body | add(_cap)
";

    #[test]
    fn the_recipe_is_found_in_what_a_chat_says() {
        let said =
            format!("Sure! Here it is:\n\n```python\n{BOTTLE}```\n\nUse `segs=96` (or more).\n\n```sh\nls\n```\n");
        assert_eq!(recipe(&said).as_deref(), Some(BOTTLE));
        assert_eq!(recipe(BOTTLE).as_deref(), Some(BOTTLE), "copied without the marks");
        assert_eq!((name(BOTTLE), name("a = box(1, 2, 3)"), name("#")), (Some("Steel bottle"), None, None));
        assert_eq!(recipe(&format!("```\n{BOTTLE}")).as_deref(), Some(BOTTLE), "cut off at the end");
        let unknown = "tin = cylindre(4, 12)\n";
        assert_eq!(recipe(unknown).as_deref(), Some(unknown), "Sculta can say what that should have been");
        for other in ["", "a water bottle, 24 cm tall", "https://example.com/?a=1(b)", "```\nlet a = f(1);\n```"] {
            assert_eq!(recipe(other), None, "{other}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_never_ends_is_stopped() {
        use std::os::unix::fs::PermissionsExt;
        let dir = own::tests::folder("slow");
        let program = dir.join("sculta");
        std::fs::write(&program, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
        let since = Instant::now();
        let e = Sculta(program).within(Duration::from_millis(300), BOTTLE).err().unwrap();
        assert!(e.contains("too long") && since.elapsed() < Duration::from_secs(10), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `cargo test sculta -- --ignored` fetches the real one. GitHub does so for every pull request.
    #[test]
    #[ignore = "downloads Sculta"]
    fn the_real_sculta_builds_what_a_recipe_says() {
        let dir = own::tests::folder("sculta");
        let tools = dir.join("tools");
        assert!(Sculta::find(&tools).is_none());
        Sculta::get(&tools).unwrap();
        let sculta = Sculta::find(&tools).unwrap();
        assert_eq!(std::fs::read_dir(&tools).unwrap().count(), 1, "nothing is left lying about");

        let ask = sculta.ask(" a steel water bottle, 24 cm tall ").unwrap();
        assert!(ask.contains("\na steel water bottle, 24 cm tall\n") && ask.contains("revolve(["), "{ask}");

        let mut item = Item::own(own::build(&dir, "Bottle", BOTTLE, &sculta).unwrap());
        let own = item.own.clone().unwrap();
        assert!(own.measures().abs_diff_eq(Vec3::new(7.0, 24.0, 7.0), 0.02), "{}", own.measures());
        let area = &item.product().areas[0];
        assert!(area.name == "Front" && area.cover == 1.0 && area.stretch < 0.01, "{area:?}");
        assert_eq!(own::recipe(&dir, &item.product).as_deref(), Some(BOTTLE), "the recipe stays with the product");

        // Without units it is centimetres all the same, and the front is the side that faces -y.
        let sign = "sign = box(30, 4, 20) | add(box(8, 2, 8, at=(0, -2.5, 0)))\n";
        item.reshape(own::build(&dir, "Sign", sign, &sculta).unwrap());
        let own = item.own.as_ref().unwrap();
        assert!(own.measures().abs_diff_eq(Vec3::new(30.0, 20.0, 5.5), 0.02), "{}", own.measures());
        let front = own.suggest(Side::Front).unwrap().at[2];
        assert!(front > 0.0 && own.name == "Bottle", "{front}");

        for (wrong, why) in [
            ("a = bax(1, 2, 3)", "bax"),
            ("a = load(\"/etc/hosts.obj\")", "disabled"),
            ("units(\"m\")\na = box(24, 24, 24)", "2400.0 cm"),
            ("a = [", ""),
        ] {
            let e = own::build(&dir, "Wrong", wrong, &sculta).unwrap_err();
            println!("{wrong:?}: {e}");
            assert!(e.contains(why) && !e.is_empty(), "{wrong:?}: {e}");
        }
        assert!(!dir.join("products/Wrong.mesh").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

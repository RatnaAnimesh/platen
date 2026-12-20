//! Where projects and preferences live: `~/Platen`, in plain sight.

use platen::link::{self, Editor};
use platen::products::INCH;
use platen::project::{self, FILE, Project, free_name};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize, PartialEq, Clone)]
#[serde(default)]
pub struct Settings {
    pub last: Option<PathBuf>,
    pub inches: bool,
    /// Editors that are not where Platen looks by itself.
    pub photocraft: Option<PathBuf>,
    pub vectorcraft: Option<PathBuf>,
    pub photoshop: Option<PathBuf>,
    pub illustrator: Option<PathBuf>,
}

/// Centimetres inside, whichever the person prefers on screen.
#[derive(Clone, Copy)]
pub struct Length {
    pub per: f32,
    pub unit: &'static str,
    digits: usize,
}

impl Length {
    /// Any other unit, to be shown as it is.
    pub const fn plain(unit: &'static str) -> Self {
        Self { per: 1.0, unit, digits: 1 }
    }

    pub fn number(self, cm: f32) -> String {
        format!("{:.*}", self.digits, cm / self.per)
    }

    pub fn text(self, cm: f32) -> String {
        format!("{} {}", self.number(cm), self.unit)
    }
}

impl Settings {
    pub fn length(&self) -> Length {
        if self.inches {
            Length { per: INCH, unit: "in", digits: 2 }
        } else {
            Length { per: 1.0, unit: "cm", digits: 1 }
        }
    }
}

#[cfg(test)]
thread_local! { pub static TEST_ROOT: std::cell::RefCell<PathBuf> = std::cell::RefCell::default(); }

pub fn root() -> PathBuf {
    #[cfg(test)]
    return TEST_ROOT.with_borrow(Clone::clone); // tests must never touch the real one
    #[allow(unreachable_code)]
    let home = || std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    std::env::var_os("PLATEN_HOME").map(PathBuf::from).unwrap_or_else(|| home().unwrap_or_default().join("Platen"))
}

/// Programs by others that somebody asked Platen to fetch.
pub fn tools() -> PathBuf {
    root().join("tools")
}

impl Settings {
    /// Preferences are not worth failing over: anything unreadable means the defaults.
    pub fn load() -> Self {
        let mut s: Self = std::fs::read(root().join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        for e in link::EDITORS {
            if let Some(p) = s.place(e) {
                e.set_home(p);
            }
        }
        s
    }

    /// Where the person says an editor is.
    pub fn place(&mut self, e: &Editor) -> &mut Option<PathBuf> {
        match e.name {
            "PhotoCraft" => &mut self.photocraft,
            "VectorCraft" => &mut self.vectorcraft,
            "Photoshop" => &mut self.photoshop,
            _ => &mut self.illustrator,
        }
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(root());
        let _ = std::fs::write(root().join("settings.json"), serde_json::to_vec_pretty(self).expect("plain data"));
    }
}

/// Projects in the usual place, newest first.
pub fn projects() -> Vec<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(root())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((std::fs::metadata(e.path().join(FILE)).ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().map(|f| f.1).collect()
}

pub fn create(name: &str) -> Result<(PathBuf, Project), String> {
    let dir = free_name(&root(), name, "");
    let p = Project::blank(&dir.file_name().unwrap_or_default().to_string_lossy());
    p.save(&dir)?;
    Ok((dir, p))
}

/// A project with something in it, to try things on.
#[cfg(test)]
pub fn sample() -> (PathBuf, Project) {
    let (file, art) = project::SAMPLE;
    let p = Project::sample();
    let dir = free_name(&root(), &p.name, "");
    p.save(&dir).unwrap();
    std::fs::write(dir.join(file), art).unwrap();
    (dir, p)
}

/// What to show when nothing was asked for: the last project, else the newest, else a new one.
pub fn resume(last: Option<&Path>) -> Result<(PathBuf, Project), String> {
    last.map(Path::to_path_buf)
        .into_iter()
        .chain(projects())
        .find_map(|d| Project::load(&d).ok().map(|p| (d, p)))
        .map_or_else(|| create("Untitled"), Ok)
}

/// Open what was named on the command line. A folder that does not exist yet becomes a project.
pub fn open(path: &Path) -> Result<(PathBuf, Project), String> {
    if path.join(project::FILE).is_file() {
        return Ok((path.to_path_buf(), Project::load(path)?));
    }
    let empty = std::fs::read_dir(path).map_or(!path.exists(), |mut d| d.next().is_none());
    if !empty {
        return Err(format!("{} is not a Platen project", path.display()));
    }
    let p = Project::blank(&path.file_name().unwrap_or_default().to_string_lossy());
    p.save(path)?;
    Ok((path.to_path_buf(), p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_gets_a_blank_hoodie_then_the_last_project() {
        let dir = std::env::temp_dir().join(format!("platen-home-{}", std::process::id()));
        TEST_ROOT.set(dir.clone());
        let (first, p) = resume(None).unwrap();
        assert!(p.name == "Untitled" && p.item().product == "hoodie" && p.item().layers.is_empty());
        let (second, _) = create("Tour/2027").unwrap();
        assert_eq!(second.file_name().unwrap(), "Tour-2027");
        assert_eq!(create("Tour/2027").unwrap().0.file_name().unwrap(), "Tour-2027 2");
        assert_eq!(resume(Some(&first)).unwrap().0, first);
        assert_eq!(projects().len(), 3);
        std::fs::remove_dir_all(&first).unwrap();
        assert_ne!(resume(Some(&first)).unwrap().0, first, "a deleted project is passed over");
        assert!(open(&dir).is_err(), "a folder of other things is left alone");
        assert!(open(&dir.join("fresh")).is_ok());
        let s = Settings { inches: true, last: Some(second), ..Default::default() };
        s.save();
        assert!(Settings::load() == s);
        std::fs::write(dir.join("settings.json"), "garbage").unwrap();
        assert!(Settings::load() == Settings::default());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

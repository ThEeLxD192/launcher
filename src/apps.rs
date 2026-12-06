//! Installed apps: the `.desktop` files of the XDG data dirs. The first file
//! with a given id wins (~/.local/share overrides /usr/share).

use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct App {
    /// Desktop file id, without `.desktop` (`org.kde.dolphin`).
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    pub keywords: String,
    pub icon: String,
    pub startup_class: String,
}

fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs = vec![
        std::env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(&home).join(".local/share")),
    ];
    let system = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(system.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    dirs
}

pub fn load() -> Vec<App> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in data_dirs() {
        let root = dir.join("applications");
        let mut files = Vec::new();
        collect(&root, &mut files);
        for path in files {
            // Subfolders are part of the id: kde/foo.desktop -> kde-foo.
            let Ok(rel) = path.strip_prefix(&root) else { continue };
            let id = rel.to_string_lossy().trim_end_matches(".desktop").replace('/', "-");
            // Hidden or broken files still take their id: they hide the
            // system file of the same name.
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Some(app) = parse(&id, &text)
            {
                apps.push(app);
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "desktop") {
            out.push(path);
        }
    }
}

/// The `[Desktop Entry]` group of a visible application, or None.
fn parse(id: &str, text: &str) -> Option<App> {
    let mut in_entry = false;
    let mut app = App {
        id: id.to_owned(),
        name: String::new(),
        generic_name: String::new(),
        comment: String::new(),
        keywords: String::new(),
        icon: String::new(),
        startup_class: String::new(),
    };
    let mut is_app = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim().to_owned();
        match key.trim() {
            "Type" => is_app = value == "Application",
            "NoDisplay" | "Hidden" if value == "true" => return None,
            "Name" => app.name = value,
            "GenericName" => app.generic_name = value,
            "Comment" => app.comment = value,
            "Keywords" => app.keywords = value.replace(';', " "),
            "Icon" => app.icon = value,
            "StartupWMClass" => app.startup_class = value,
            _ => {}
        }
    }
    (is_app && !app.name.is_empty()).then_some(app)
}

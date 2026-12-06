//! Icon theme lookup (breeze-dark, breeze, hicolor, then /usr/share/pixmaps)
//! and loading into egui textures. Only the rows on screen ask for icons, so
//! each is found and decoded the first time it shows, then kept.

use std::collections::HashMap;
use std::path::PathBuf;

const THEMES: [&str; 3] = ["breeze-dark", "breeze", "hicolor"];
/// Pixels the icons are decoded at (drawn at 30 logical px).
const SIZE: u32 = 64;

/// A theme folder with the size of its icons (Scalable ones count as best).
struct Dir {
    path: PathBuf,
    /// Distance from the wanted size; 0 for scalable.
    distance: u32,
}

pub struct Icons {
    dirs: Vec<Dir>,
    cache: HashMap<String, Option<egui::TextureHandle>>,
}

impl Icons {
    pub fn new() -> Self {
        let home = std::env::var("HOME").unwrap_or_default();
        let bases = [PathBuf::from(&home).join(".local/share/icons"), PathBuf::from("/usr/share/icons")];
        let mut dirs = Vec::new();
        for theme in THEMES {
            // A theme's index.theme may be in one base only (hicolor has
            // none in ~/.local/share/icons), and it applies to all of them.
            let Some(index) = bases.iter().find_map(|b| std::fs::read_to_string(b.join(theme).join("index.theme")).ok()) else {
                continue;
            };
            let folders = theme_folders(&index);
            let mut theme_dirs = Vec::new();
            for base in &bases {
                let root = base.join(theme);
                if root.is_dir() {
                    theme_dirs.extend(folders.iter().map(|(sub, distance)| Dir { path: root.join(sub), distance: *distance }));
                }
            }
            // Within a theme, the closest size first; themes stay in order.
            theme_dirs.sort_by_key(|d| d.distance);
            dirs.extend(theme_dirs);
        }
        dirs.push(Dir { path: PathBuf::from("/usr/share/pixmaps"), distance: 0 });
        Self { dirs, cache: HashMap::new() }
    }

    pub fn get(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        if let Some(found) = self.cache.get(name) {
            return found.clone();
        }
        let texture = self.find(name).and_then(|path| load(&path)).map(|image| ctx.load_texture(name, image, egui::TextureOptions::LINEAR));
        self.cache.insert(name.to_owned(), texture.clone());
        texture
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() {
            return None;
        }
        if name.starts_with('/') {
            return Some(PathBuf::from(name));
        }
        for dir in &self.dirs {
            for ext in ["svg", "png"] {
                let path = dir.path.join(format!("{name}.{ext}"));
                if path.is_file() {
                    return Some(path);
                }
            }
        }
        None
    }
}

/// The `Directories=` of an index.theme, with how far each is from SIZE.
fn theme_folders(index: &str) -> Vec<(String, u32)> {
    let mut folders = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    let mut size = 0u32;
    let mut scalable = false;
    let finish = |current: &Option<String>, size: u32, scalable: bool, folders: &mut Vec<(String, u32)>| {
        if let Some(sub) = current {
            folders.push((sub.clone(), if scalable { 0 } else { size.abs_diff(48) + 1 }));
        }
    };
    for line in index.lines() {
        let line = line.trim();
        if let Some(list) = line.strip_prefix("Directories=") {
            names = list.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        } else if line.starts_with('[') {
            finish(&current, size, scalable, &mut folders);
            let section = line.trim_matches(|c| c == '[' || c == ']').to_owned();
            current = names.contains(&section).then_some(section);
            size = 0;
            scalable = false;
        } else if let Some(v) = line.strip_prefix("Size=") {
            size = v.parse().unwrap_or(0);
        } else if line == "Type=Scalable" {
            scalable = true;
        }
    }
    finish(&current, size, scalable, &mut folders);
    folders
}

fn load(path: &PathBuf) -> Option<egui::ColorImage> {
    let bytes = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e == "svg" || e == "svgz") {
        let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).ok()?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(SIZE, SIZE)?;
        let size = tree.size();
        let scale = SIZE as f32 / size.width().max(size.height());
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        Some(egui::ColorImage::from_rgba_premultiplied([SIZE as usize, SIZE as usize], pixmap.data()))
    } else {
        let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
        let image = image::imageops::resize(&image, SIZE, SIZE, image::imageops::FilterType::Triangle);
        Some(egui::ColorImage::from_rgba_unmultiplied([SIZE as usize, SIZE as usize], image.as_raw()))
    }
}

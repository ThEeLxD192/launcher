//! The bar's colors, worked out the same way as Quickshell's theme/Theme.qml
//! from `$XDG_STATE_HOME/wallpaper-theme/colors.json`, and its font.

use egui::Color32;
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg_popup: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub hover_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub disabled: Color32,
    pub accent: Color32,
    pub pink: Color32,
}

fn hex(value: &str) -> Option<Color32> {
    let v = value.strip_prefix('#')?;
    if v.len() != 6 {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&v[i..i + 2], 16).ok();
    Some(Color32::from_rgb(c(0)?, c(2)?, c(4)?))
}

/// Qt.tint: `tint` over `base` with `amount` opacity.
fn tint(base: Color32, tint: Color32, amount: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 * (1.0 - amount) + b as f32 * amount).round() as u8;
    Color32::from_rgb(mix(base.r(), tint.r()), mix(base.g(), tint.g()), mix(base.b(), tint.b()))
}

pub fn load() -> Colors {
    let state = std::env::var("XDG_STATE_HOME")
        .unwrap_or_else(|_| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    let palette: HashMap<String, serde_json::Value> = std::fs::read_to_string(format!("{state}/wallpaper-theme/colors.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let pick = |role: &str, fallback: &str| {
        palette.get(role).and_then(|v| v.as_str()).and_then(hex).unwrap_or_else(|| hex(fallback).unwrap())
    };
    let accent = pick("accent_text", "#cba6f7");
    // Theme.qml mixes 8% of the accent into the surfaces.
    let surface = |role: &str, fallback: &str| tint(pick(role, fallback), accent, 0.08);
    let surface1 = surface("outline_variant", "#45475a");
    Colors {
        bg_popup: surface("surface_container", "#1e1e2e"),
        border: tint(surface1, accent, 0.5),
        hover: surface("surface_container_highest", "#313244"),
        hover_strong: surface1,
        text: pick("on_surface", "#cdd6f4"),
        muted: pick("on_surface_variant", "#a6adc8"),
        disabled: surface("outline_variant_light", "#585b70"),
        accent,
        pink: pick("secondary_text", "#f5c2e7"),
    }
}

/// The bar's font (JetBrainsMono Nerd Font) for everything, so the glyph
/// icons work; egui's own fonts as fallback.
pub fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let path = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "JetBrainsMono Nerd Font"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok());
    if let Some(bytes) = path.and_then(|p| std::fs::read(p.trim()).ok()) {
        fonts.font_data.insert("jetbrains".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().insert(0, "jetbrains".into());
        }
    }
    fonts
}

/// Quickshell font sizes are in points; egui's in pixels (96 DPI).
pub fn pt(points: f32) -> f32 {
    points * 96.0 / 72.0
}

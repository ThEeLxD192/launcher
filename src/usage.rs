//! How often each app is opened, so the usual ones come first:
//! `$XDG_STATE_HOME/launcher/usage.json`, `{ "<desktop id>": count }`.

use std::collections::HashMap;
use std::path::PathBuf;

fn path() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/state"));
    state.join("launcher/usage.json")
}

#[derive(Default)]
pub struct Usage {
    counts: HashMap<String, u32>,
}

impl Usage {
    pub fn load() -> Self {
        let counts = std::fs::read_to_string(path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { counts }
    }

    pub fn count(&self, id: &str) -> u32 {
        self.counts.get(id).copied().unwrap_or(0)
    }

    /// Added to a search score: grows slowly, so a much better name match
    /// still wins over an app opened often.
    pub fn bonus(&self, id: &str) -> u32 {
        (((self.count(id) as f32).ln_1p()) * 12.0) as u32
    }

    /// One more opening of `id`, saved at once (the launcher exits next).
    pub fn record(id: &str) {
        let mut usage = Self::load();
        *usage.counts.entry(id.to_owned()).or_default() += 1;
        let path = path();
        let Some(dir) = path.parent() else { return };
        let Ok(json) = serde_json::to_string_pretty(&usage.counts) else { return };
        // Written beside it and renamed, so a crash never leaves half a file.
        let tmp = path.with_extension("json.tmp");
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&tmp, json)).and_then(|_| std::fs::rename(&tmp, &path)) {
            log::warn!("could not save {}: {e}", path.display());
        }
    }
}

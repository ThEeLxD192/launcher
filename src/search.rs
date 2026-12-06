//! What the list shows: calculator answer, open windows, apps; ranked with
//! nucleo (the fuzzy matcher of the Helix editor).

use crate::apps::App;
use crate::usage::Usage;
use nucleo_matcher::Config;
use nucleo_matcher::Matcher;
use nucleo_matcher::Utf32Str;
use nucleo_matcher::pattern::AtomKind;
use nucleo_matcher::pattern::CaseMatching;
use nucleo_matcher::pattern::Normalization;
use nucleo_matcher::pattern::Pattern;
use serde::Deserialize;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;

pub const MAX_RESULTS: usize = 8;

#[derive(Clone, Debug, Deserialize)]
pub struct Window {
    pub address: String,
    pub class: String,
    pub title: String,
    pub mapped: bool,
    pub workspace: Workspace,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Workspace {
    pub id: i64,
    pub name: String,
}

/// Open windows on normal workspaces (`hyprctl clients -j`).
pub fn windows() -> Vec<Window> {
    let Ok(out) = std::process::Command::new("hyprctl").args(["clients", "-j"]).output() else {
        return Vec::new();
    };
    let list: Vec<Window> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    list.into_iter().filter(|w| w.mapped && w.workspace.id > 0).collect()
}

#[derive(Clone, Debug)]
pub enum Action {
    Launch(String),
    Focus(String),
    Copy(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub tag: &'static str,
    pub action: Action,
}

pub struct Searcher {
    matcher: Matcher,
    buf: Vec<char>,
}

impl Searcher {
    pub fn new() -> Self {
        Self { matcher: Matcher::new(Config::DEFAULT), buf: Vec::new() }
    }

    fn score(&mut self, pattern: &Pattern, text: &str) -> u32 {
        if text.is_empty() {
            return 0;
        }
        pattern.score(Utf32Str::new(text, &mut self.buf), &mut self.matcher).unwrap_or(0)
    }

    /// Score of the best text, as typed (`exact`) and letters in order (`fuzzy`).
    fn best(&mut self, exact: &Pattern, fuzzy: &Pattern, texts: &[(&str, u32)], fuzzy_texts: &[&str]) -> (u32, u32) {
        let e = texts.iter().map(|(t, weight)| self.score(exact, t) * weight / 10).max().unwrap_or(0);
        let f = fuzzy_texts.iter().map(|t| self.score(fuzzy, t)).max().unwrap_or(0);
        (e, f)
    }

    pub fn results(&mut self, query: &str, calc: Option<&str>, windows: &[Window], apps: &[App], usage: &Usage) -> Vec<Item> {
        let q = query.trim();
        // As typed, in any text; or letters in order ("frfx" finds Firefox),
        // in names and titles only. Letters in order match too much
        // ("fire" in "LibreOffice Impress"), so they are used only when
        // nothing has the text as typed.
        let exact = Pattern::new(q, CaseMatching::Ignore, Normalization::Smart, AtomKind::Substring);
        let fuzzy = Pattern::parse(q, CaseMatching::Ignore, Normalization::Smart);
        let mut list = Vec::new();

        if let Some(answer) = calc {
            list.push(Item {
                title: answer.to_owned(),
                subtitle: format!("{q}  ·  Enter copies"),
                icon: "accessories-calculator".into(),
                tag: "Calculator",
                action: Action::Copy(answer.to_owned()),
            });
        }

        // (exact, fuzzy, is a window, item)
        let mut candidates: Vec<(u32, u32, bool, Item)> = Vec::new();
        for w in windows {
            let (e, f) = if q.is_empty() { (1, 1) } else { self.best(&exact, &fuzzy, &[(&w.title, 10), (&w.class, 10)], &[&w.title, &w.class]) };
            if e == 0 && f == 0 {
                continue;
            }
            let icon = apps
                .iter()
                .find(|a| a.startup_class.eq_ignore_ascii_case(&w.class) || a.id.eq_ignore_ascii_case(&w.class) || a.id.to_lowercase().ends_with(&format!(".{}", w.class.to_lowercase())))
                .map(|a| a.icon.clone())
                .unwrap_or_else(|| w.class.to_lowercase());
            candidates.push((e, f, true, Item {
                title: if w.title.is_empty() { w.class.clone() } else { w.title.clone() },
                subtitle: format!("{}  ·  workspace {}", w.class, w.workspace.name),
                icon,
                tag: "Window",
                action: Action::Focus(w.address.clone()),
            }));
        }
        for a in apps {
            let (e, f) = if q.is_empty() {
                // No query: the most used first.
                let s = 1 + usage.count(&a.id);
                (s, s)
            } else {
                let (e, f) = self.best(&exact, &fuzzy, &[(&a.name, 10), (&a.generic_name, 7), (&a.keywords, 6), (&a.id, 5)], &[&a.name]);
                let bonus = usage.bonus(&a.id);
                (if e > 0 { e + bonus } else { 0 }, if f > 0 { f + bonus } else { 0 })
            };
            if e == 0 && f == 0 {
                continue;
            }
            candidates.push((e, f, false, Item {
                title: a.name.clone(),
                subtitle: if a.generic_name.is_empty() { a.comment.clone() } else { a.generic_name.clone() },
                icon: a.icon.clone(),
                tag: "",
                action: Action::Launch(a.id.clone()),
            }));
        }

        let use_exact = candidates.iter().any(|(e, ..)| *e > 0);
        let mut ranked: Vec<(u32, bool, Item)> = candidates
            .into_iter()
            .map(|(e, f, window, item)| (if use_exact { e } else { f }, window, item))
            .filter(|(s, ..)| *s > 0)
            .collect();
        if !q.is_empty() {
            // Far below the best match is noise.
            let best = ranked.iter().map(|(s, ..)| *s).max().unwrap_or(0);
            ranked.retain(|(s, ..)| *s * 5 >= best * 2);
        }
        // With no query, the open windows lead; otherwise the best match
        // does, a window first on a tie. Stable: apps stay alphabetical.
        ranked.sort_by_key(|(s, window, _)| {
            let lead = if q.is_empty() { u32::from(*window) * 1_000_000 } else { 0 };
            std::cmp::Reverse((lead + *s, *window))
        });
        let mut windows_left = if q.is_empty() { 3 } else { 4 };
        for (_, window, item) in ranked {
            if window {
                if windows_left == 0 {
                    continue;
                }
                windows_left -= 1;
            }
            list.push(item);
            if list.len() == MAX_RESULTS {
                break;
            }
        }
        list
    }
}

/// Only things that look like math go to qalc: it turns any word into
/// something ("firefox" -> "0 B").
pub fn looks_like_math(q: &str) -> bool {
    let q = q.trim();
    q.starts_with('=')
        || (q.chars().any(|c| c.is_ascii_digit())
            && (q.chars().any(|c| "+-*/^%()".contains(c)) || q.contains(" to ") || q.contains(" in ")))
}

/// qalc on its own thread: the last expression asked, after 120 ms without
/// a newer one. The answer is left in `answer` as (expression, result).
pub struct Calculator {
    tx: mpsc::Sender<String>,
    pub answer: Arc<Mutex<(String, String)>>,
    /// Answer at once, on the caller's thread (snapshots).
    blocking: bool,
}

fn qalc(expression: &str) -> (String, String) {
    let input = expression.trim().trim_start_matches('=');
    let result = std::process::Command::new("qalc")
        .args(["-t", "--", input])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let result = if result == expression.trim() { String::new() } else { result };
    (expression.trim().to_owned(), result)
}

impl Calculator {
    pub fn new(ctx: egui::Context, blocking: bool) -> Self {
        let (tx, rx) = mpsc::channel::<String>();
        let answer = Arc::new(Mutex::new((String::new(), String::new())));
        let shared = answer.clone();
        std::thread::spawn(move || {
            while let Ok(mut expression) = rx.recv() {
                while let Ok(newer) = rx.recv_timeout(Duration::from_millis(120)) {
                    expression = newer;
                }
                *shared.lock().unwrap() = qalc(&expression);
                ctx.request_repaint();
            }
        });
        Self { tx, answer, blocking }
    }

    pub fn ask(&self, expression: &str) {
        if self.blocking {
            *self.answer.lock().unwrap() = qalc(expression);
            return;
        }
        let _ = self.tx.send(expression.to_owned());
    }

    /// The answer for `query`, if it is in.
    pub fn answer_for(&self, query: &str) -> Option<String> {
        let (expression, result) = &*self.answer.lock().unwrap();
        (expression == query.trim() && !result.is_empty()).then(|| result.clone())
    }
}

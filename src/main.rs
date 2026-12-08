//! App launcher for Hyprland: apps, open windows and a calculator, drawn
//! with egui on a wlr-layer-shell surface (no Hyprland rules needed). It
//! does not depend on the bar: it works when the bar is down.
//!
//! One process per opening: `launcher` shows it, and it exits when closed
//! (Esc, a click outside, after launching something, or running `launcher`
//! again, so one key opens and closes it).
//!
//! `launcher --snapshot <file.png> [query]` draws it off screen, for
//! checking the look without putting anything on the desktop.
//!
//! LAUNCHER_TEST=1: never takes the keyboard, starts with LAUNCHER_QUERY
//! typed in, and closes after LAUNCHER_EXIT_AFTER ms (default 4000).
//! LAUNCHER_TIMING=1 prints how long the first frame took.

mod apps;
mod ipc;
mod search;
mod usage;

use egui::Align2;
use egui::Color32;
use egui::FontId;
use egui::Key;
use egui::Modifiers;
use egui::Rect;
use egui::Sense;
use egui::StrokeKind;
use egui::pos2;
use egui::text::LayoutJob;
use egui::text::TextFormat;
use egui::text::TextWrapping;
use egui::vec2;
use search::Action;
use search::Item;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::Anchor;
use smithay_client_toolkit::shell::wlr_layer::KeyboardInteractivity;
use smithay_client_toolkit::shell::wlr_layer::Layer;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use egui_wayland::theme::pt;
use egui_wayland::Application;
use egui_wayland::DispatchToken;
use egui_wayland::EguiSurfaceState;
use egui_wayland::WaylandEvent;
use egui_wayland::icons;
use egui_wayland::snapshot;
use egui_wayland::theme;
use usage::Usage;

const CARD_WIDTH: f32 = 600.0;
const PADDING: f32 = 12.0;
const SEARCH_HEIGHT: f32 = 42.0;
const ROW_HEIGHT: f32 = 46.0;
const SPACING: f32 = 8.0;

const USAGE: &str = "usage: launcher                         open it, or close the open one
       launcher --version               print the version
       launcher --snapshot <file.png> [query]   draw it off screen";

/// What wakes the main loop.
enum LoopEvent {
    Wayland(DispatchToken),
    /// `launcher` was run again.
    Close,
}

struct Launcher {
    colors: theme::Colors,
    icons: icons::Icons,
    searcher: search::Searcher,
    calc: Option<search::Calculator>,
    apps: Vec<apps::App>,
    windows: Vec<search::Window>,
    usage: Usage,
    /// Snapshots can't wait for the calculator's thread.
    blocking_calc: bool,
    query: String,
    asked: String,
    selected: usize,
    set_up: bool,
    close: bool,
    chosen: Option<Action>,
}

impl Launcher {
    fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let c = self.colors;
        if !self.set_up {
            ctx.set_fonts(theme::fonts());
            let mut visuals = egui::Visuals::dark();
            visuals.selection.bg_fill = c.accent.linear_multiply(0.4);
            visuals.text_cursor.stroke = egui::Stroke::new(2.0, c.accent);
            ctx.set_visuals(visuals);
            self.calc = Some(search::Calculator::new(ctx.clone(), self.blocking_calc));
            self.set_up = true;
        }
        let calc = self.calc.as_ref().unwrap();

        // Keys the list handles, taken before the text field sees them.
        let (escape, down, up, tab, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });

        let answer = search::looks_like_math(&self.query).then(|| calc.answer_for(&self.query)).flatten();
        let results = self.searcher.results(&self.query, answer.as_deref(), &self.windows, &self.apps, &self.usage);
        let count = results.len();
        self.selected = self.selected.min(count.saturating_sub(1));
        if down {
            self.selected = (self.selected + 1).min(count.saturating_sub(1));
        }
        if up {
            self.selected = self.selected.saturating_sub(1);
        }
        if tab && count > 0 {
            self.selected = (self.selected + 1) % count;
        }
        if escape {
            self.close = true;
        }
        if enter {
            self.activate(&results);
        }

        // ---- Layout -------------------------------------------------------
        let screen = ui.max_rect();
        let list_height = if count == 0 { 20.0 } else { count as f32 * (ROW_HEIGHT + SPACING) };
        let card = Rect::from_min_size(
            pos2(screen.center().x - CARD_WIDTH / 2.0, screen.top() + screen.height() * 0.22),
            vec2(CARD_WIDTH, PADDING + SEARCH_HEIGHT + list_height + PADDING),
        );
        let painter = ui.painter().clone();
        painter.rect(card, 12.0, c.bg_popup, egui::Stroke::new(1.0, c.border), StrokeKind::Inside);

        // Search field.
        let field = Rect::from_min_size(card.min + vec2(PADDING, PADDING), vec2(CARD_WIDTH - 2.0 * PADDING, SEARCH_HEIGHT));
        painter.rect_filled(field, 8.0, c.hover);
        let icon = painter.text(pos2(field.left() + 12.0, field.center().y), Align2::LEFT_CENTER, "󰍉", FontId::proportional(pt(14.0)), c.accent);
        let text_rect = Rect::from_min_max(pos2(icon.right() + 10.0, field.top()), pos2(field.right() - 12.0, field.bottom()));
        let edit = egui::TextEdit::singleline(&mut self.query)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(pt(12.0)))
            .text_color(c.text)
            .hint_text(egui::RichText::new("Apps, windows, or 2*15% …").color(c.disabled))
            .align(Align2::LEFT_CENTER);
        let response = ui.put(text_rect, edit);
        response.request_focus();
        if self.query != self.asked {
            self.asked = self.query.clone();
            self.selected = 0;
            if search::looks_like_math(&self.query) {
                self.calc.as_ref().unwrap().ask(&self.query);
            }
        }

        // Results.
        let mut y = field.bottom() + SPACING;
        if count == 0 {
            painter.text(pos2(field.left() + 8.0, y), Align2::LEFT_TOP, "No results", FontId::proportional(pt(8.0)), c.disabled);
        }
        let mut clicked = None;
        for (i, item) in results.iter().enumerate() {
            let row = Rect::from_min_size(pos2(field.left(), y), vec2(field.width(), ROW_HEIGHT));
            y += ROW_HEIGHT + SPACING;
            let hit = ui.interact(row, ui.scope_id().with(("row", i)), Sense::click());
            if hit.clicked() {
                clicked = Some(i);
            }
            let fill = if i == self.selected {
                c.hover_strong
            } else if hit.hovered() {
                c.hover
            } else {
                Color32::TRANSPARENT
            };
            painter.rect_filled(row, 8.0, fill);
            self.paint_row(&ctx, &painter, row, item);
        }
        if let Some(i) = clicked {
            self.selected = i;
            self.activate(&results);
        }

        // A click outside the card closes it.
        let outside = ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| !card.contains(p)));
        if outside {
            self.close = true;
        }
    }

    fn paint_row(&mut self, ctx: &egui::Context, painter: &egui::Painter, row: Rect, item: &Item) {
        let c = self.colors;
        let icon_rect = Rect::from_center_size(pos2(row.left() + 10.0 + 15.0, row.center().y), vec2(30.0, 30.0));
        let texture = self.icons.get(ctx, &item.icon).or_else(|| self.icons.get(ctx, "application-x-executable"));
        if let Some(texture) = texture {
            painter.image(texture.id(), icon_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }

        let mut right = row.right() - 12.0;
        if !item.tag.is_empty() {
            let tag = painter.text(pos2(right, row.center().y), Align2::RIGHT_CENTER, item.tag, FontId::proportional(pt(7.0)), c.pink);
            right = tag.left() - 12.0;
        }
        let left = icon_rect.right() + 12.0;
        let width = right - left;
        let title = elided(painter, &item.title, FontId::proportional(pt(9.0)), c.text, width);
        let subtitle = (!item.subtitle.is_empty()).then(|| elided(painter, &item.subtitle, FontId::proportional(pt(7.0)), c.muted, width));
        let height = title.size().y + subtitle.as_ref().map_or(0.0, |s| s.size().y + 1.0);
        let top = row.center().y - height / 2.0;
        let title_height = title.size().y;
        painter.galley(pos2(left, top), title, c.text);
        if let Some(subtitle) = subtitle {
            painter.galley(pos2(left, top + title_height + 1.0), subtitle, c.muted);
        }
    }

    fn activate(&mut self, results: &[Item]) {
        if let Some(item) = results.get(self.selected) {
            if let Action::Launch(id) = &item.action {
                Usage::record(id);
            }
            self.chosen = Some(item.action.clone());
            self.close = true;
        }
    }
}

/// One line, cut with "…" to fit `width`.
fn elided(painter: &egui::Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: width.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    painter.layout_job(job)
}

/// Runs what was picked, after the launcher is gone.
fn run(action: Action) {
    let mut command = match action {
        // Through uwsm, like the rest of the session's apps.
        Action::Launch(id) => {
            let mut c = std::process::Command::new("uwsm");
            c.args(["app", "--", &format!("{id}.desktop")]);
            c
        }
        Action::Focus(address) => {
            let mut c = std::process::Command::new("hyprctl");
            c.args(["dispatch", &format!("hl.dsp.focus({{ window = \"address:{address}\" }})")]);
            c
        }
        Action::Copy(text) => {
            let mut c = std::process::Command::new("wl-copy");
            c.arg(text);
            c
        }
    };
    if let Err(e) = command.spawn() {
        eprintln!("launcher: {e}");
    }
}

impl Launcher {
    fn new(apps: Vec<apps::App>, windows: Vec<search::Window>, query: String, blocking_calc: bool) -> Self {
        Launcher {
            colors: theme::load(),
            icons: icons::Icons::new(),
            searcher: search::Searcher::new(),
            calc: None,
            apps,
            windows,
            usage: Usage::load(),
            blocking_calc,
            query,
            asked: String::new(),
            selected: 0,
            set_up: false,
            close: false,
            chosen: None,
        }
    }
}

fn main() {
    let started = Instant::now();
    // usvg warns about every SVG attribute it skips: not useful here.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,usvg=error")).init();
    let env = |k: &str| std::env::var(k).unwrap_or_default();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => {}
        ["--snapshot", file, query @ ..] if query.len() <= 1 => {
            let mut launcher = Launcher::new(apps::load(), search::windows(), query.first().unwrap_or(&"").to_string(), true);
            if let Err(e) = snapshot::save(std::path::Path::new(file), 1000, 720, true, |ui| launcher.ui(ui)) {
                eprintln!("launcher: {e}");
                std::process::exit(1);
            }
            return;
        }
        ["-h" | "--help"] => {
            println!("{USAGE}");
            return;
        }
        ["-V" | "--version"] => {
            println!("launcher {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {
            eprintln!("launcher: invalid arguments\n\n{USAGE}");
            std::process::exit(2);
        }
    }

    // Open already: this run closes it.
    if ipc::close_running() {
        return;
    }
    let test = env("LAUNCHER_TEST") == "1";
    let timing = env("LAUNCHER_TIMING") == "1";
    let deadline = test.then(|| started + Duration::from_millis(env("LAUNCHER_EXIT_AFTER").parse().unwrap_or(4000)));

    // Apps and windows load while Wayland and the GPU start.
    let apps_thread = std::thread::spawn(apps::load);
    let windows_thread = std::thread::spawn(search::windows);

    let (tx, rx) = std::sync::mpsc::channel();
    let close_tx = tx.clone();
    let _server = match ipc::serve(move || {
        let _ = close_tx.send(LoopEvent::Close);
    }) {
        Ok(server) => Some(server),
        Err(e) => {
            log::warn!("no single-instance socket: {e}");
            None
        }
    };
    let mut app = Application::new(move |token| {
        let _ = tx.send(LoopEvent::Wayland(token));
    });
    app.run_dispatcher();

    let layer = app.layer_shell.create_layer_surface(
        &app.qh,
        app.compositor_state.create_surface(&app.qh),
        Layer::Overlay,
        Some("launcher"),
        None,
    );
    // The whole monitor, transparent: the card is drawn in it, and a click
    // anywhere else closes it.
    layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_size(0, 0);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(if test { KeyboardInteractivity::None } else { KeyboardInteractivity::Exclusive });
    layer.commit();
    let mut surface = EguiSurfaceState::new(&app, layer, 1920, 1080);

    let mut launcher = Launcher::new(
        apps_thread.join().unwrap_or_default(),
        windows_thread.join().unwrap_or_default(),
        if test { env("LAUNCHER_QUERY") } else { String::new() },
        false,
    );
    if timing {
        eprintln!("data + wayland ready: {:?} ({} apps, {} windows)", started.elapsed(), launcher.apps.len(), launcher.windows.len());
    }

    let mut first_frame = true;
    loop {
        // Waits for events; only a test run has a deadline to check.
        let wait = if deadline.is_some() { Duration::from_millis(100) } else { Duration::from_secs(3600) };
        let token = match rx.recv_timeout(wait) {
            Ok(LoopEvent::Wayland(token)) => token,
            Ok(LoopEvent::Close) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if deadline.is_some_and(|d| Instant::now() > d) {
                    break;
                }
                continue;
            }
            Err(_) => break,
        };
        if app.is_disconnected() {
            break;
        }
        let events = app.dispatch_pending(token);
        if events.iter().any(|e| matches!(e, WaylandEvent::LayerShellClosed(_))) {
            break;
        }
        surface.handle_events(&mut app, &events, &mut |ui| launcher.ui(ui));
        if first_frame && events.iter().any(|e| matches!(e, WaylandEvent::LayerShellConfigure(..))) {
            first_frame = false;
            if timing {
                eprintln!("first frame: {:?}", started.elapsed());
            }
        }
        if launcher.close || deadline.is_some_and(|d| Instant::now() > d) {
            break;
        }
    }

    drop(surface);
    if let Some(action) = launcher.chosen.take() {
        run(action);
    }
    // The Wayland reader thread is blocked in a read; leave without joining it.
    std::process::exit(0);
}

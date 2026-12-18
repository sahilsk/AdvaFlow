//! App state and the dictation flow: record → Mac speech recognition →
//! cleanup, dictionary, style, snippets → paste into the app you were in.

use crate::audio::Recorder;
use crate::hotkeys::{Action, Hotkeys};
use crate::model::{data_dir, HistoryEntry, Store};
use crate::platform::{self, FrontApp, SpeechAuth};
use crate::text;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

/// DICTATION_DEBOUNCE_DELAY = 500 ms (main/index.js, dictation constants module).
pub const DEBOUNCE: Duration = Duration::from_millis(500);
/// DICTATION_DURATION_WARNING_TIMEOUT = 19 min, DICTATION_DURATION_TIMEOUT = 20 min.
pub const WARNING_SECONDS: f32 = 19.0 * 60.0;
pub const MAX_SECONDS: f32 = 20.0 * 60.0;
/// Extra listening after you let go (estimated; people release before the last word ends).
pub const TAIL: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Dictionary,
    Snippets,
    Style,
    Settings,
}

pub struct Session {
    pub rec: Recorder,
    /// Locked into hands-free ("POPO") mode: releasing the key doesn't stop it.
    pub hands_free: bool,
    pub target: Option<FrontApp>,
    /// Push to talk was let go before 500 ms: wait that long for a second press.
    pub released_early: Option<Instant>,
    pub warned: bool,
    /// Set when you let go: keep listening a moment so the last word isn't cut off.
    pub stop_at: Option<Instant>,
}

pub enum Phase {
    Idle,
    Recording(Session),
    Working,
}

struct WorkDone {
    raw: Result<String, String>,
    seconds: f32,
    target: Option<FrontApp>,
    auth: SpeechAuth,
}

pub struct Toast {
    pub text: String,
    pub until: Instant,
    pub error: bool,
}

pub struct AdvaFlow {
    pub store: Store,
    pub page: Page,
    pub phase: Phase,
    pub levels: Vec<f32>,
    pub toast: Option<Toast>,
    pub hotkeys: Option<Hotkeys>,
    pub hotkey_error: Option<String>,
    pub speech: SpeechAuth,
    pub mics: Vec<String>,
    pub last_other_app: Option<FrontApp>,
    last_app_check: Instant,
    pub try_text: String,
    last_busy_note: Instant,
    work_rx: Receiver<WorkDone>,
    work_tx: Sender<WorkDone>,
    hk_rx: Option<Receiver<GlobalHotKeyEvent>>,
    pub screenshot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    pub ui: crate::ui::UiState,
    dirty: bool,
    window_solid: bool,
    tray: Option<crate::tray::Tray>,
    quitting: bool,
    pub window_hidden: bool,
}

impl AdvaFlow {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        let first_run = !Store::exists();
        let demo = std::env::var_os("ADVA_FLOW_DEMO").is_some();
        let mut store = if demo { crate::model::demo_store() } else { Store::load() };
        if first_run && !demo {
            // Start in the Mac's own language (an Indian-English Mac gets en-IN, and so on).
            if let Some(loc) = platform::system_locale() {
                if platform::LANGUAGES.iter().any(|(id, _)| *id == loc) {
                    store.settings.language = loc;
                }
            }
        }
        crate::ui::apply_theme(&cc.egui_ctx, store.settings.dark);
        let (work_tx, work_rx) = channel();
        let mut hotkeys = None;
        let mut hotkey_error = None;
        let mut hk_rx = None;
        if screenshot.is_none() {
            std::thread::spawn(platform::ask_typing_at_start);
            match Hotkeys::new() {
                Ok(mut h) => {
                    h.bind(&store.settings.shortcuts);
                    let (tx, rx) = channel();
                    let ctx = cc.egui_ctx.clone();
                    GlobalHotKeyEvent::set_event_handler(Some(move |e| {
                        let _ = tx.send(e);
                        ctx.request_repaint();
                    }));
                    hk_rx = Some(rx);
                    hotkeys = Some(h);
                }
                Err(e) => hotkey_error = Some(e),
            }
        }
        let tray = if screenshot.is_none() { crate::tray::Tray::new(cc.egui_ctx.clone()) } else { None };
        if std::env::var_os("ADVA_FLOW_DEBUG").is_some() {
            eprintln!("menu bar icon: {}", if tray.is_some() { "created" } else { "not created" });
        }
        Self {
            speech: if store.settings.new_engine && platform::new_engine_available() { SpeechAuth::Allowed } else { platform::speech_status() },
            mics: crate::audio::input_devices(),
            store,
            page: match std::env::var("ADVA_FLOW_PAGE").as_deref() {
                Ok("dictionary") => Page::Dictionary,
                Ok("snippets") => Page::Snippets,
                Ok("style") => Page::Style,
                Ok("settings") => Page::Settings,
                _ => Page::Home,
            },
            phase: Phase::Idle,
            levels: vec![0.0; 28],
            toast: None,
            hotkeys,
            hotkey_error,
            last_other_app: None,
            last_app_check: Instant::now() - Duration::from_secs(5),
            try_text: String::new(),
            last_busy_note: Instant::now() - Duration::from_secs(5),
            work_rx,
            work_tx,
            hk_rx,
            screenshot,
            frames: 0,
            shot_requested: false,
            ui: Default::default(),
            dirty: false,
            window_solid: false,
            tray,
            quitting: false,
            window_hidden: false,
        }
    }

    pub fn save(&mut self) {
        self.dirty = true;
    }

    pub fn notify(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some(Toast { text: text.into(), until: Instant::now() + Duration::from_secs(4), error });
    }

    pub fn rebind_hotkeys(&mut self) {
        if let Some(h) = self.hotkeys.as_mut() {
            h.bind(&self.store.settings.shortcuts);
        }
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.phase, Phase::Recording(_))
    }

    /// macOS pop-ups that briefly take focus but are never where text should go.
    fn is_system_popup(name: &str) -> bool {
        ["UserNotificationCenter", "NotificationCenter", "loginwindow", "Dock", "SystemUIServer", "Control Centre", "Control Center", "universalAccessAuthWarn", "coreautha", "SecurityAgent"]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n))
    }

    fn own_pid() -> i32 {
        std::process::id() as i32
    }

    /// The app text should go into: the frontmost one, or the last other app when Adva-Flow is in front.
    fn current_target(&self, from_hub: bool) -> Option<FrontApp> {
        if from_hub {
            return None;
        }
        match platform::frontmost() {
            Some(f) if f.pid != Self::own_pid() && !Self::is_system_popup(&f.name) => Some(f),
            Some(_) => self.last_other_app.clone(),
            None => None,
        }
    }

    pub fn start(&mut self, hands_free: bool, from_hub: bool) {
        if !matches!(self.phase, Phase::Idle) {
            return;
        }
        let target = self.current_target(from_hub);
        match Recorder::start(self.store.settings.microphone.as_deref()) {
            Ok(rec) => {
                if self.store.settings.sounds {
                    platform::play_sound("Tink");
                }
                self.levels.iter_mut().for_each(|l| *l = 0.0);
                self.phase = Phase::Recording(Session { rec, hands_free, target, released_early: None, warned: false, stop_at: None });
                if let Some(h) = self.hotkeys.as_mut() {
                    h.set_cancel(true);
                }
            }
            Err(e) => self.notify(e, true),
        }
    }

    pub fn cancel(&mut self) {
        if let Phase::Recording(s) = std::mem::replace(&mut self.phase, Phase::Idle) {
            drop(s.rec);
            if self.store.settings.sounds {
                platform::play_sound("Pop");
            }
            self.notify("Dictation cancelled", false);
        }
        if let Some(h) = self.hotkeys.as_mut() {
            h.set_cancel(false);
        }
    }

    /// Drops a dictation that was only a tap (no paste), like the original's debounce.
    fn dismiss_tap(&mut self) {
        if let Phase::Recording(s) = std::mem::replace(&mut self.phase, Phase::Idle) {
            drop(s.rec);
        }
        if let Some(h) = self.hotkeys.as_mut() {
            h.set_cancel(false);
        }
        let ptt = self.store.settings.shortcuts.push_to_talk.label();
        self.notify(format!("Hold {ptt} while you speak, then let go (press it twice quickly for hands-free)"), false);
    }

    fn busy_note(&mut self) {
        if self.last_busy_note.elapsed() > DEBOUNCE {
            self.last_busy_note = Instant::now();
            self.notify("Still working on your last dictation", false);
        }
    }

    /// Stops after a short tail so the last word is captured.
    pub fn finish(&mut self) {
        if let Phase::Recording(s) = &mut self.phase {
            if s.stop_at.is_none() {
                s.stop_at = Some(Instant::now() + TAIL);
                if self.store.settings.sounds {
                    platform::play_sound("Pop");
                }
            }
        }
    }

    fn finish_now(&mut self) {
        let Phase::Recording(s) = std::mem::replace(&mut self.phase, Phase::Idle) else { return };
        if let Some(h) = self.hotkeys.as_mut() {
            h.set_cancel(false);
        }
        let (path, seconds) = match s.rec.finish(&data_dir()) {
            Ok(v) => v,
            Err(e) => return self.notify(e, true),
        };
        self.phase = Phase::Working;
        let tx = self.work_tx.clone();
        let lang = self.store.settings.language.clone();
        let on_device = self.store.settings.on_device_only;
        let new_engine = self.store.settings.new_engine;
        let mut hints: Vec<String> = self.store.dictionary.iter().map(|d| d.word.clone()).collect();
        hints.extend(self.store.snippets.iter().map(|s| s.trigger.clone()));
        if self.store.settings.enter_mode() != crate::model::EnterMode::Off {
            // Without this hint Apple's engine hears "press enter" as "present".
            hints.extend(["press enter", "hit enter", "press return"].map(String::from));
        }
        let target = s.target;
        std::thread::spawn(move || {
            let (raw, auth) = platform::transcribe_best(&path.to_string_lossy(), &lang, new_engine, on_device, &hints);
            let _ = tx.send(WorkDone { raw, seconds, target, auth });
        });
    }

    fn on_work_done(&mut self, w: WorkDone) {
        self.phase = Phase::Idle;
        self.speech = w.auth;
        let raw = match w.raw {
            Ok(r) => r,
            Err(e) => return self.notify(e, true),
        };
        if raw.trim().is_empty() {
            return self.notify("Didn't catch that — try speaking a little closer to the mic", false);
        }
        let set = self.store.settings.clone();
        let app = w.target.as_ref().map(|t| t.name.clone()).unwrap_or_else(|| "Adva-Flow".into());
        let group = set.group_for_app(&app);
        let mut t = text::apply_cleanup(&raw, set.cleanup);
        t = text::apply_dictionary(&t, &self.store.dictionary);
        t = text::apply_style(&t, set.style_for(group), group);
        t = text::apply_snippets(&t, &self.store.snippets);
        let (t, enter) = match set.enter_mode() {
            crate::model::EnterMode::Off => (t, false),
            crate::model::EnterMode::WhenSaid => text::press_enter(&t),
            // Enter every time; a spoken "press enter" is just taken out of the text.
            crate::model::EnterMode::Always => (text::press_enter(&t).0, true),
        };
        let raw_kept = text::press_enter(&raw).0;
        let entry = HistoryEntry {
            id: 0,
            time: chrono::Local::now(),
            raw: raw_kept,
            text: t.clone(),
            app: app.clone(),
            duration_s: w.seconds,
            words: text::word_count(&t),
            show_raw: false,
            pressed_enter: enter,
        };
        if set.keep_history {
            self.store.add_history(entry);
        } else {
            self.store.history.clear();
            self.store.add_history(entry); // kept only until the next dictation
            self.store.history.truncate(1);
        }
        self.save();
        match w.target {
            Some(started_in) => {
                // Type into whatever window is selected *now*. Only when Adva-Flow itself is
                // in front (you clicked its bar) does the text go back to the app you were in.
                let now = platform::frontmost().filter(|f| f.pid != Self::own_pid() && !Self::is_system_popup(&f.name));
                let bring_back = match &now {
                    Some(_) => None,
                    None => self.last_other_app.clone().or(Some(started_in)),
                };
                if !platform::accessibility_trusted() {
                    let _ = platform::copy_text(&t);
                    platform::request_typing_permission();
                    self.notify(
                        "Copied — press Cmd+V to paste. To type for you, turn on \"adva-flow-keys\" in System Settings > Privacy & Security > Accessibility.",
                        true,
                    );
                } else {
                    let restore = set.restore_clipboard;
                    let v_key = platform::v_key_code();
                    std::thread::spawn(move || {
                        let _ = platform::paste_into(bring_back.as_ref(), &t, enter, restore, v_key);
                    });
                }
            }
            None => {
                if !self.try_text.is_empty() && !self.try_text.ends_with(['\n', ' ']) {
                    self.try_text.push(' ');
                }
                self.try_text.push_str(&t);
            }
        }
    }

    /// Pastes the last dictation into whichever window is selected.
    pub fn paste_last(&mut self) {
        if let Some(t) = self.last_text() {
            let restore = self.store.settings.restore_clipboard;
            let v_key = platform::v_key_code();
            std::thread::spawn(move || {
                let _ = platform::paste_into(None, &t, false, restore, v_key);
            });
        }
    }

    /// Hides the window: Adva-Flow keeps running from the menu bar (no Dock icon).
    pub fn hide_to_menu_bar(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        crate::tray::set_dock_icon(false);
        self.window_hidden = true;
    }

    pub fn show_window(&mut self, ctx: &egui::Context) {
        crate::tray::set_dock_icon(true);
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.window_hidden = false;
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        let actions = self.tray.as_ref().map(|t| t.poll()).unwrap_or_default();
        for a in actions {
            match a {
                crate::tray::TrayAction::Open => self.show_window(ctx),
                crate::tray::TrayAction::Dictate => match self.phase {
                    Phase::Idle => self.start(true, false),
                    Phase::Recording(_) => self.finish(),
                    Phase::Working => self.busy_note(),
                },
                crate::tray::TrayAction::PasteLast => self.paste_last(),
                crate::tray::TrayAction::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let recording = self.is_recording();
        if let Some(t) = self.tray.as_mut() {
            t.set_recording(recording);
        }
        // The red button hides the window instead of quitting (when the menu bar icon exists).
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.tray.is_some() && self.store.settings.close_to_menu_bar {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_menu_bar(ctx);
        }
    }

    pub fn last_text(&self) -> Option<String> {
        self.store.history.first().map(|h| if h.show_raw { h.raw.clone() } else { h.text.clone() })
    }

    fn on_hotkey(&mut self, e: GlobalHotKeyEvent) {
        let Some(action) = self.hotkeys.as_ref().and_then(|h| h.action(e.id)) else { return };
        let pressed = e.state == HotKeyState::Pressed;
        match (action, pressed) {
            (Action::PushToTalk, true) => match &mut self.phase {
                Phase::Idle => self.start(false, false),
                // second press inside 500 ms: lock into hands-free
                Phase::Recording(s) if !s.hands_free && s.released_early.is_some() => {
                    s.hands_free = true;
                    s.released_early = None;
                }
                Phase::Recording(s) if s.hands_free => {
                    if s.rec.elapsed() < DEBOUNCE.as_secs_f32() {
                        self.dismiss_tap();
                    } else {
                        self.finish();
                    }
                }
                Phase::Working => self.busy_note(),
                _ => {}
            },
            (Action::PushToTalk, false) => {
                if let Phase::Recording(s) = &mut self.phase {
                    if !s.hands_free && s.released_early.is_none() {
                        if s.rec.elapsed() < DEBOUNCE.as_secs_f32() {
                            s.released_early = Some(Instant::now());
                        } else {
                            self.finish();
                        }
                    }
                }
            }
            (Action::HandsFree, true) => match &mut self.phase {
                Phase::Idle => self.start(true, false),
                Phase::Recording(s) if !s.hands_free => {
                    s.hands_free = true;
                    s.released_early = None;
                }
                Phase::Recording(s) => {
                    // quick double press dismisses; a later press stops and pastes
                    if s.rec.elapsed() < DEBOUNCE.as_secs_f32() {
                        self.dismiss_tap();
                    } else {
                        self.finish();
                    }
                }
                Phase::Working => self.busy_note(),
            },
            (Action::PasteLast, true) => self.paste_last(),
            (Action::CopyLast, true) => {
                if let Some(t) = self.last_text() {
                    let _ = platform::copy_text(&t);
                    self.notify("Last transcript copied", false);
                }
            }
            (Action::Cancel, true) => self.cancel(),
            _ => {}
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        while let Some(e) = self.hk_rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.on_hotkey(e);
        }
        while let Ok(w) = self.work_rx.try_recv() {
            self.on_work_done(w);
        }
        if let Phase::Recording(s) = &mut self.phase {
            let l = (s.rec.level() * 9.0).sqrt().min(1.0);
            self.levels.remove(0);
            self.levels.push(l);
            let elapsed = s.rec.elapsed();
            let tap_timed_out = s.released_early.map(|t| t.elapsed() >= DEBOUNCE).unwrap_or(false) && !s.hands_free;
            let warn = elapsed > WARNING_SECONDS && !s.warned;
            if warn {
                s.warned = true;
            }
            let stop_due = s.stop_at.map(|t| Instant::now() >= t).unwrap_or(false);
            if stop_due {
                self.finish_now();
            } else if tap_timed_out {
                self.dismiss_tap();
            } else if elapsed > MAX_SECONDS {
                self.finish_now();
                self.notify("Reached the 20 minute limit, so that dictation was finished", false);
            } else if warn {
                self.notify("Dictation will stop after one more minute", false);
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if matches!(self.phase, Phase::Working) {
            ctx.request_repaint_after(Duration::from_millis(60));
        } else if self.screenshot.is_none() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.screenshot.is_none() && self.last_app_check.elapsed() > Duration::from_millis(400) {
            self.last_app_check = Instant::now();
            if let Some(f) = platform::frontmost() {
                if f.pid != Self::own_pid() && !Self::is_system_popup(&f.name) {
                    self.last_other_app = Some(f);
                }
            }
        }
        if self.toast.as_ref().map(|t| t.until < Instant::now()).unwrap_or(false) {
            self.toast = None;
        }
        if self.dirty && self.screenshot.is_none() && std::env::var_os("ADVA_FLOW_DEMO").is_none() {
            self.store.save();
            self.dirty = false;
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.frames >= 120 && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                Some(buf) => {
                    if let Err(e) = buf.save(&path) {
                        eprintln!("could not save screenshot: {e}");
                    }
                }
                None => eprintln!("could not build screenshot image"),
            }
            std::process::exit(0);
        }
    }
}

impl eframe::App for AdvaFlow {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.window_solid {
            platform::make_window_solid(frame);
            self.window_solid = true;
        }
        self.tick(ctx);
        self.handle_tray(ctx);
        self.draw(ctx);
        if self.screenshot.is_none() && self.store.settings.show_bar {
            self.draw_flow_bar(ctx);
        }
        if self.screenshot.is_some() && std::env::var_os("ADVA_FLOW_BAR_PREVIEW").is_some() {
            crate::ui::bar_preview(ctx);
        }
        self.handle_screenshot(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.screenshot.is_none() && std::env::var_os("ADVA_FLOW_DEMO").is_none() {
            self.store.save();
        }
    }
}

//! Settings, history and word lists, saved as JSON on this computer.

use crate::text::{AppGroup, Cleanup, DictEntry, Snippet, Style};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    pub key: String,
}

impl Shortcut {
    pub fn new(ctrl: bool, alt: bool, shift: bool, cmd: bool, key: &str) -> Self {
        Self { ctrl, alt, shift, cmd, key: key.to_string() }
    }
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        let mac = cfg!(target_os = "macos");
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push(if mac { "Option" } else { "Alt" }.to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.cmd {
            parts.push(if mac { "Cmd" } else { "Win" }.to_string());
        }
        parts.push(self.key.clone());
        parts.join(" + ")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shortcuts {
    pub push_to_talk: Shortcut,
    pub hands_free: Shortcut,
    pub paste_last: Shortcut,
    pub copy_last: Shortcut,
}

impl Default for Shortcuts {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self {
                push_to_talk: Shortcut::new(true, true, false, false, "Space"),
                hands_free: Shortcut::new(true, true, true, false, "Space"),
                paste_last: Shortcut::new(true, false, false, true, "V"),
                copy_last: Shortcut::new(true, false, false, true, "C"),
            }
        } else {
            Self {
                push_to_talk: Shortcut::new(true, false, false, false, "Space"),
                hands_free: Shortcut::new(true, false, true, false, "Space"),
                paste_last: Shortcut::new(false, true, true, false, "Z"),
                copy_last: Shortcut::new(false, true, true, false, "X"),
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub first_name: String,
    pub shortcuts: Shortcuts,
    pub microphone: Option<String>,
    pub language: String,
    pub on_device_only: bool,
    /// Apple's newer dictation engine (SpeechAnalyzer) instead of the classic recogniser.
    pub new_engine: bool,
    pub cleanup: Cleanup,
    pub styles: HashMap<AppGroup, Style>,
    pub extra_apps: HashMap<AppGroup, Vec<String>>,
    pub sounds: bool,
    pub show_bar: bool,
    /// The red close button hides the window; Adva-Flow keeps running in the menu bar.
    pub close_to_menu_bar: bool,
    /// Where the floating bar was dragged to (screen points, top-left); None = bottom centre.
    pub bar_pos: Option<[f32; 2]>,
    /// Old on/off switch for the "press enter" command; read only to carry it over.
    pub press_enter_command: bool,
    /// When to press Enter after typing (None = not chosen yet: follow the old switch).
    pub enter_mode: Option<EnterMode>,
    pub keep_history: bool,
    pub restore_clipboard: bool,
    pub dark: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            first_name: String::new(),
            shortcuts: Shortcuts::default(),
            microphone: None,
            language: "en-US".into(),
            on_device_only: true,
            new_engine: true,
            cleanup: Cleanup::Light,
            styles: AppGroup::ALL.iter().map(|g| (*g, Style::Formal)).collect(),
            extra_apps: HashMap::new(),
            sounds: true,
            show_bar: true,
            close_to_menu_bar: true,
            bar_pos: None,
            press_enter_command: false,
            enter_mode: None,
            keep_history: true,
            restore_clipboard: true,
            dark: false,
        }
    }
}

/// When Adva-Flow presses Enter after typing into another app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnterMode {
    /// Never.
    Off,
    /// Only when the dictation ends with "press enter" / "hit enter".
    WhenSaid,
    /// After every dictation (saying "press enter" is then simply removed).
    Always,
}

impl EnterMode {
    pub const ALL: [EnterMode; 3] = [EnterMode::Off, EnterMode::WhenSaid, EnterMode::Always];
    pub fn label(self) -> &'static str {
        match self {
            EnterMode::Off => "Never",
            EnterMode::WhenSaid => "When I end with \"press enter\"",
            EnterMode::Always => "After every dictation",
        }
    }
}

impl Settings {
    /// The Enter choice. People who had the old "press enter" box ticked expected Enter
    /// after every dictation, so that becomes "after every dictation".
    pub fn enter_mode(&self) -> EnterMode {
        self.enter_mode.unwrap_or(if self.press_enter_command { EnterMode::Always } else { EnterMode::Off })
    }

    pub fn style_for(&self, g: AppGroup) -> Style {
        self.styles.get(&g).copied().unwrap_or(Style::Formal)
    }
    pub fn group_for_app(&self, app: &str) -> AppGroup {
        let a = app.to_lowercase();
        for g in [AppGroup::Personal, AppGroup::Work, AppGroup::Email] {
            let defaults = g.default_apps().iter().map(|s| s.to_string());
            let extra = self.extra_apps.get(&g).cloned().unwrap_or_default();
            if defaults.chain(extra).any(|n| !n.is_empty() && a.contains(&n.to_lowercase())) {
                return g;
            }
        }
        AppGroup::Other
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: u64,
    pub time: DateTime<Local>,
    pub raw: String,
    pub text: String,
    pub app: String,
    pub duration_s: f32,
    pub words: usize,
    #[serde(default)]
    pub show_raw: bool,
    /// The dictation ended with "press enter", so Enter was pressed after pasting.
    #[serde(default)]
    pub pressed_enter: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub settings: Settings,
    pub history: Vec<HistoryEntry>,
    pub dictionary: Vec<DictEntry>,
    pub snippets: Vec<Snippet>,
    pub next_id: u64,
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("Adva-Flow")
}

impl Store {
    fn path() -> PathBuf {
        data_dir().join("store.json")
    }
    pub fn exists() -> bool {
        Self::path().exists()
    }
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = dir.join("store.json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, Self::path());
            }
        }
    }
    pub fn add_history(&mut self, mut e: HistoryEntry) {
        self.next_id += 1;
        e.id = self.next_id;
        self.history.insert(0, e);
    }
}

pub struct Stats {
    pub total_words: usize,
    pub words_today: usize,
    pub wpm: u32,
    pub day_streak: u32,
    pub apps: usize,
}

/// WPM over the newest 100 dictations with words > 0 and duration < 400 s.
pub fn stats(history: &[HistoryEntry]) -> Stats {
    let today = Local::now().date_naive();
    let total_words = history.iter().map(|h| h.words).sum();
    let words_today = history.iter().filter(|h| h.time.date_naive() == today).map(|h| h.words).sum();
    let mut secs = 0.0f64;
    let mut words = 0usize;
    for h in history.iter().filter(|h| h.words > 0 && h.duration_s < 400.0).take(100) {
        secs += h.duration_s as f64;
        words += h.words;
    }
    let wpm = if secs > 0.0 { (words as f64 / (secs / 60.0)).round() as u32 } else { 0 };
    let mut days: Vec<_> = history.iter().map(|h| h.time.date_naive()).collect();
    days.sort();
    days.dedup();
    let mut streak = 0;
    let mut day = today;
    if !days.contains(&day) {
        day = day.pred_opt().unwrap_or(day);
    }
    while days.contains(&day) {
        streak += 1;
        day = day.pred_opt().unwrap_or(day);
    }
    let mut apps: Vec<&str> = history.iter().map(|h| h.app.as_str()).filter(|a| !a.is_empty()).collect();
    apps.sort();
    apps.dedup();
    Stats { total_words, words_today, wpm, day_streak: streak, apps: apps.len() }
}

/// How many times faster than typing at 50 wpm, one decimal.
pub fn times_faster(wpm: u32) -> f32 {
    (wpm as f32 / 50.0 * 10.0).round() / 10.0
}

/// Made-up sample data for screenshots and demos (`ADVA_FLOW_DEMO=1`): never saved.
pub fn demo_store() -> Store {
    use crate::text::{DictEntry, Snippet};
    let now = Local::now();
    let mut st = Store::default();
    st.settings.first_name = "Alex".into();
    let items: [(&str, &str, &str, i64, f32, bool); 6] = [
        ("um so the launch is moved to thursday", "So the launch is moved to Thursday.", "Slack", 4, 3.1, false),
        ("hi sam thanks for the notes i'll send the draft tonight", "Hi Sam, thanks for the notes. I'll send the draft tonight.", "Mail", 22, 4.6, false),
        ("can you check the build press enter", "Can you check the build?", "Messages", 47, 2.4, true),
        ("let's meet at 3 no wait 4 tomorrow", "Let's meet at 4 tomorrow.", "Calendar", 95, 2.9, false),
        ("add a section about the new floating bar", "Add a section about the new floating bar.", "Notes", 60 * 26, 3.4, false),
        ("the quarterly numbers look great", "The quarterly numbers look great!", "WhatsApp", 60 * 27, 2.2, false),
    ];
    for (raw, text, app, mins_ago, secs, enter) in items {
        st.add_history(HistoryEntry {
            id: 0,
            time: now - chrono::Duration::minutes(mins_ago),
            raw: raw.into(),
            text: text.into(),
            app: app.into(),
            duration_s: secs,
            words: crate::text::word_count(text),
            show_raw: false,
            pressed_enter: enter,
        });
    }
    st.history.reverse();
    st.history.sort_by(|a, b| b.time.cmp(&a.time));
    st.dictionary = vec![
        DictEntry { word: "Adva-Flow".into(), misspelling: Some("adva flow".into()) },
        DictEntry { word: "Kubernetes".into(), misspelling: None },
        DictEntry { word: "Priya".into(), misspelling: None },
    ];
    st.snippets = vec![
        Snippet { trigger: "my calendar link".into(), expansion: "https://cal.example.com/alex".into() },
        Snippet { trigger: "sign off".into(), expansion: "Thanks,\nAlex".into() },
    ];
    st
}

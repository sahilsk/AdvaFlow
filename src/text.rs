//! Text pipeline: cleanup levels, styles, dictionary rules, snippets and the
//! "press enter" command. Rules come from MECHANICS.md.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cleanup {
    None,
    Light,
    Medium,
    High,
}

impl Cleanup {
    pub const ALL: [Cleanup; 4] = [Cleanup::None, Cleanup::Light, Cleanup::Medium, Cleanup::High];
    pub fn label(self) -> &'static str {
        match self {
            Cleanup::None => "None",
            Cleanup::Light => "Light",
            Cleanup::Medium => "Medium",
            Cleanup::High => "High",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Cleanup::None => "Keeps exactly what you said, mistakes included",
            Cleanup::Light => "Removes filler words and fixes small grammar slips",
            Cleanup::Medium => "Tidies sentences for clarity and keeps them short",
            Cleanup::High => "Trims hard for brevity and polish",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    Formal,
    Casual,
    VeryCasual,
    Excited,
}

impl Style {
    pub const ALL: [Style; 4] = [Style::Formal, Style::Casual, Style::VeryCasual, Style::Excited];
    pub fn title(self) -> &'static str {
        match self {
            Style::Formal => "Formal.",
            Style::Casual => "Casual",
            Style::VeryCasual => "very casual",
            Style::Excited => "Excited!",
        }
    }
    pub fn subtitle(self) -> &'static str {
        match self {
            Style::Formal => "Caps + Punctuation",
            Style::Casual => "Caps + Less punctuation",
            Style::VeryCasual => "No Caps + Less punctuation",
            Style::Excited => "More exclamations",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AppGroup {
    Personal,
    Work,
    Email,
    Other,
}

impl AppGroup {
    pub const ALL: [AppGroup; 4] = [AppGroup::Personal, AppGroup::Work, AppGroup::Email, AppGroup::Other];
    pub fn label(self) -> &'static str {
        match self {
            AppGroup::Personal => "Personal messages",
            AppGroup::Work => "Work messages",
            AppGroup::Email => "Email",
            AppGroup::Other => "Other",
        }
    }
    pub fn default_apps(self) -> &'static [&'static str] {
        match self {
            AppGroup::Work => &["Slack", "Microsoft Teams"],
            AppGroup::Email => &["Gmail", "Microsoft Outlook", "Superhuman", "Mail"],
            AppGroup::Personal => &["Messages", "WhatsApp", "WeChat", "Messenger"],
            AppGroup::Other => &[],
        }
    }
    pub fn is_messaging(self) -> bool {
        matches!(self, AppGroup::Personal | AppGroup::Work)
    }
    pub fn sample(self) -> &'static str {
        match self {
            AppGroup::Personal => "hey, are you free for lunch tomorrow? let's do 12 if that works for you.",
            AppGroup::Work => "hey, if you're free, let's chat about the great results.",
            AppGroup::Email => "hi sam, it was great talking with you today. looking forward to our next chat.",
            AppGroup::Other => "so far, i am enjoying the new reading plan. i am excited for tomorrow, especially after a full night of rest.",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DictEntry {
    /// The correct spelling (what should appear).
    pub word: String,
    /// Optional misspelling that is replaced by `word`.
    #[serde(default)]
    pub misspelling: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Snippet {
    pub trigger: String,
    pub expansion: String,
}

pub const SNIPPET_MAX_CHARS: usize = 4000;

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("valid regex"))
}

/// Whole-phrase, case-insensitive pattern with flexible spaces.
fn phrase_regex(phrase: &str) -> Option<Regex> {
    let words: Vec<String> = phrase.split_whitespace().map(regex::escape).collect();
    if words.is_empty() {
        return None;
    }
    let first_word = phrase.trim_start().chars().next().map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false);
    let last_word = phrase.trim_end().chars().last().map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false);
    let pat = format!(
        "(?i){}{}{}",
        if first_word { r"\b" } else { "" },
        words.join(r"\s+"),
        if last_word { r"\b" } else { "" }
    );
    Regex::new(&pat).ok()
}

/// Voice commands that work at every level: "new line", "new paragraph".
fn spoken_breaks(text: &str) -> String {
    static P: OnceLock<Regex> = OnceLock::new();
    static L: OnceLock<Regex> = OnceLock::new();
    let t = re(&P, r"(?i)[,.]?\s*\bnew paragraph\b[,.]?\s*").replace_all(text, "\n\n");
    re(&L, r"(?i)[,.]?\s*\bnew line\b[,.]?\s*").replace_all(&t, "\n").to_string()
}

fn remove_fillers(text: &str) -> String {
    static F: OnceLock<Regex> = OnceLock::new();
    let t = re(&F, r"(?i),?\s*\b(?:um+|uh+|uhm+|erm+|er|ah+|hmm+|mm+)\b,?").replace_all(text, " ");
    t.to_string()
}

fn remove_repeats(text: &str) -> String {
    // "the the" -> "the" (regex crate has no back-references, so walk words)
    let mut out: Vec<&str> = Vec::new();
    for w in text.split(' ') {
        if let Some(prev) = out.last() {
            let a = prev.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            let b = w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            if !a.is_empty() && a == b && prev.chars().all(|c| c.is_alphanumeric() || c == '\'') {
                out.pop();
            }
        }
        out.push(w);
    }
    out.join(" ")
}

/// "at 3, no wait, 4" -> "at 4": the word just before a spoken correction is dropped.
fn self_corrections(text: &str) -> String {
    static C: OnceLock<Regex> = OnceLock::new();
    let r = re(&C, r"(?i)[^\s.!?]+[,]?\s+\b(?:no wait|scratch that|sorry i meant|i mean)\b[,]?\s*");
    r.replace_all(text, "").to_string()
}

fn remove_hedges(text: &str, strong: bool) -> String {
    static M: OnceLock<Regex> = OnceLock::new();
    static H: OnceLock<Regex> = OnceLock::new();
    let t = re(&M, r"(?i),?\s*\b(?:you know|basically|kind of|sort of|i guess)\b,?|,\s*like,").replace_all(text, " ");
    if !strong {
        return t.to_string();
    }
    re(&H, r"(?i)\b(?:i think|maybe|just|really|very|actually|literally|totally|honestly|probably)\b ?")
        .replace_all(&t, "")
        .to_string()
}

fn tidy_spaces(text: &str) -> String {
    static S: OnceLock<Regex> = OnceLock::new();
    static P: OnceLock<Regex> = OnceLock::new();
    static C: OnceLock<Regex> = OnceLock::new();
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| re(&S, r"[ \t]+").replace_all(l.trim(), " ").to_string())
        .collect();
    let t = lines.join("\n");
    let t = re(&P, r"\s+([,.!?;:])").replace_all(&t, "$1").to_string();
    re(&C, r"([,.!?;:]){2,}").replace_all(&t, "$1").to_string().trim_start_matches([',', ' ']).to_string()
}

fn capitalize_sentences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cap = true;
    for c in text.chars() {
        if cap && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            cap = false;
        } else if c.is_numeric() {
            cap = false;
            out.push(c);
        } else {
            out.push(c);
        }
        if matches!(c, '.' | '!' | '?' | '\n') {
            cap = true;
        }
    }
    // standalone i -> I
    static I: OnceLock<Regex> = OnceLock::new();
    re(&I, r"\bi\b(?:'(m|ve|ll|d))?").replace_all(&out, |c: &regex::Captures| {
        format!("I{}", c.get(1).map(|m| format!("'{}", m.as_str())).unwrap_or_default())
    }).to_string()
}

fn ensure_final_mark(text: &str) -> String {
    let t = text.trim_end();
    match t.chars().last() {
        Some(c) if c.is_alphanumeric() || c == '"' || c == ')' => format!("{t}."),
        _ => t.to_string(),
    }
}

pub fn apply_cleanup(text: &str, level: Cleanup) -> String {
    let t = spoken_breaks(text);
    if level == Cleanup::None {
        return tidy_spaces(&t);
    }
    let mut t = remove_fillers(&t);
    t = remove_repeats(&t);
    if matches!(level, Cleanup::Medium | Cleanup::High) {
        t = self_corrections(&t);
        t = remove_hedges(&t, level == Cleanup::High);
    }
    let t = tidy_spaces(&t);
    if t.is_empty() {
        return t;
    }
    ensure_final_mark(&capitalize_sentences(&t))
}

pub fn apply_style(text: &str, style: Style, group: AppGroup) -> String {
    match style {
        Style::Formal => text.to_string(),
        Style::Casual | Style::VeryCasual => {
            let mut t = text.replace(',', "");
            if group.is_messaging() {
                if t.ends_with('.') && !t.ends_with("..") {
                    t.pop();
                }
            }
            if style == Style::VeryCasual {
                t = t.to_lowercase();
            }
            t
        }
        Style::Excited => {
            let mut t = text.to_string();
            if t.ends_with('.') && !t.ends_with("..") {
                t.pop();
                t.push('!');
            }
            // greeting comma -> "!"
            static G: OnceLock<Regex> = OnceLock::new();
            re(&G, r"^(?i)(hey|hi|hello|yay|wow)(\s+\w+)?,").replace(&t, "$1$2!").to_string()
        }
    }
}

/// Misspelling rules: replace whole words, case-insensitive, with the correct spelling.
pub fn apply_dictionary(text: &str, entries: &[DictEntry]) -> String {
    let mut t = text.to_string();
    for e in entries {
        if let Some(miss) = e.misspelling.as_deref().filter(|m| !m.trim().is_empty()) {
            if let Some(r) = phrase_regex(miss) {
                t = r.replace_all(&t, regex::NoExpand(&e.word)).to_string();
            }
        } else if let Some(r) = phrase_regex(&e.word) {
            // A plain word fixes the capitalisation the recogniser chose.
            t = r.replace_all(&t, regex::NoExpand(&e.word)).to_string();
        }
    }
    t
}

pub fn apply_snippets(text: &str, snippets: &[Snippet]) -> String {
    let stripped = text.trim().trim_end_matches(['.', '!', '?']).trim();
    for s in snippets {
        if !s.trigger.trim().is_empty() && stripped.eq_ignore_ascii_case(s.trigger.trim()) {
            return s.expansion.clone();
        }
    }
    let mut t = text.to_string();
    for s in snippets {
        if let Some(r) = phrase_regex(&s.trigger) {
            t = r.replace_all(&t, regex::NoExpand(&s.expansion)).to_string();
        }
    }
    t
}

/// Returns the text without a trailing "press enter" and whether Enter should be pressed.
pub fn press_enter(text: &str) -> (String, bool) {
    static R: OnceLock<Regex> = OnceLock::new();
    // The original's rule is "press enter" at the very end (main/index.js `Sn`);
    // Adva-Flow also accepts "hit enter", "press return" and a trailing "key".
    let r = re(&R, r"(?i)([.!?;])?\s*\b(?:press|hit)\s+(?:enter|return)(?:\s+key)?\s*([.!?,;:-]*)\s*$");
    let Some(c) = r.captures(text) else { return (text.to_string(), false) };
    let m = c.get(0).unwrap();
    // "today, press enter" -> "today" (no dangling comma)
    let before = text[..m.start()].trim_end().trim_end_matches([',', ';', ':', '-']).trim_end();
    let end_mark = c.get(2).map(|m| m.as_str().trim_matches(|ch: char| !".!?".contains(ch))).unwrap_or("");
    let mark = c.get(1).map(|m| m.as_str()).filter(|s| !s.is_empty()).unwrap_or(end_mark);
    let mut out = format!("{before}{mark}");
    if out.chars().all(|c| c.is_whitespace() || ".!?,;:-".contains(c)) {
        out.clear();
    }
    (out, true)
}

pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_removes_fillers() {
        let t = apply_cleanup("um so i think we we should leave uh earlier", Cleanup::Light);
        assert_eq!(t, "So I think we should leave earlier.");
    }

    #[test]
    fn none_keeps_words() {
        assert_eq!(apply_cleanup("um hello", Cleanup::None), "um hello");
    }

    #[test]
    fn medium_self_correction() {
        let t = apply_cleanup("let's meet at 3 no wait 4 tomorrow", Cleanup::Medium);
        assert_eq!(t, "Let's meet at 4 tomorrow.");
    }

    #[test]
    fn press_enter_cmd() {
        assert_eq!(press_enter("Ship it. Press enter."), ("Ship it.".to_string(), true));
        assert_eq!(press_enter("hello"), ("hello".to_string(), false));
        assert_eq!(press_enter("press enter"), (String::new(), true));
        assert_eq!(press_enter("Ship the update today, press enter"), ("Ship the update today".to_string(), true));
        assert_eq!(press_enter("Send the report hit enter."), ("Send the report.".to_string(), true));
        assert_eq!(press_enter("Everyone was present"), ("Everyone was present".to_string(), false));
    }

    #[test]
    fn dictionary_and_snippets() {
        let d = vec![DictEntry { word: "Adva".into(), misspelling: Some("adva flow".into()) }];
        assert_eq!(apply_dictionary("I love adva flow", &d), "I love Adva");
        let s = vec![Snippet { trigger: "my address".into(), expansion: "1 Main St".into() }];
        assert_eq!(apply_snippets("My address.", &s), "1 Main St");
        assert_eq!(apply_snippets("send it to my address please", &s), "send it to 1 Main St please");
    }

    #[test]
    fn styles() {
        let t = "Hey, are you free for lunch? Let's do 12.";
        assert_eq!(apply_style(t, Style::Casual, AppGroup::Personal), "Hey are you free for lunch? Let's do 12");
        assert_eq!(apply_style(t, Style::VeryCasual, AppGroup::Personal), "hey are you free for lunch? let's do 12");
        assert_eq!(apply_style(t, Style::Excited, AppGroup::Personal), "Hey! are you free for lunch? Let's do 12!");
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;
    #[test]
    fn caps_i() {
        let t = apply_cleanup("um so we're still on right? i think we should uh leave", Cleanup::Light);
        assert_eq!(t, "So we're still on right? I think we should leave.");
    }
}

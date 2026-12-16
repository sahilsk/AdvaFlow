//! System-wide shortcuts with the global-hotkey crate.

use crate::model::{Shortcut, Shortcuts};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::GlobalHotKeyManager;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PushToTalk,
    HandsFree,
    PasteLast,
    CopyLast,
    Cancel,
}

pub const KEYS: &[&str] = &[
    "Space", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V",
    "W", "X", "Y", "Z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8",
    "F9", "F10", "F11", "F12", "Enter", "Tab", "`",
];

fn code(key: &str) -> Option<Code> {
    use Code::*;
    Some(match key {
        "Space" => Space,
        "Enter" => Enter,
        "Tab" => Tab,
        "`" => Backquote,
        "Esc" => Escape,
        "F1" => F1, "F2" => F2, "F3" => F3, "F4" => F4, "F5" => F5, "F6" => F6,
        "F7" => F7, "F8" => F8, "F9" => F9, "F10" => F10, "F11" => F11, "F12" => F12,
        "0" => Digit0, "1" => Digit1, "2" => Digit2, "3" => Digit3, "4" => Digit4,
        "5" => Digit5, "6" => Digit6, "7" => Digit7, "8" => Digit8, "9" => Digit9,
        k if k.len() == 1 => {
            let c = k.chars().next()?.to_ascii_uppercase();
            let all = [KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ];
            *all.get((c as u8).checked_sub(b'A')? as usize)?
        }
        _ => return None,
    })
}

pub fn hotkey(s: &Shortcut) -> Option<HotKey> {
    let mut m = Modifiers::empty();
    if s.ctrl { m |= Modifiers::CONTROL; }
    if s.alt { m |= Modifiers::ALT; }
    if s.shift { m |= Modifiers::SHIFT; }
    if s.cmd { m |= Modifiers::SUPER; }
    Some(HotKey::new(if m.is_empty() { None } else { Some(m) }, code(&s.key)?))
}

pub struct Hotkeys {
    manager: GlobalHotKeyManager,
    bound: Vec<(u32, Action, HotKey)>,
    esc: Option<HotKey>,
    pub problems: Vec<String>,
}

impl Hotkeys {
    pub fn new() -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        Ok(Self { manager, bound: Vec::new(), esc: None, problems: Vec::new() })
    }

    pub fn bind(&mut self, s: &Shortcuts) {
        for (_, _, hk) in self.bound.drain(..) {
            let _ = self.manager.unregister(hk);
        }
        self.problems.clear();
        let list = [
            (Action::PushToTalk, &s.push_to_talk, "Push to talk"),
            (Action::HandsFree, &s.hands_free, "Hands-free"),
            (Action::PasteLast, &s.paste_last, "Paste last"),
            (Action::CopyLast, &s.copy_last, "Copy last"),
        ];
        for (a, sc, name) in list {
            match hotkey(sc) {
                Some(hk) => match self.manager.register(hk) {
                    Ok(()) => self.bound.push((hk.id(), a, hk)),
                    Err(e) => self.problems.push(format!("{name} ({}) couldn't be set: {e}", sc.label())),
                },
                None => self.problems.push(format!("{name}: unknown key {}", sc.key)),
            }
        }
    }

    /// Esc only belongs to Adva-Flow while dictating, so other apps keep it.
    pub fn set_cancel(&mut self, on: bool) {
        match (on, self.esc) {
            (true, None) => {
                let hk = HotKey::new(None, Code::Escape);
                if self.manager.register(hk).is_ok() {
                    self.esc = Some(hk);
                }
            }
            (false, Some(hk)) => {
                let _ = self.manager.unregister(hk);
                self.esc = None;
            }
            _ => {}
        }
    }

    pub fn action(&self, id: u32) -> Option<Action> {
        if self.esc.map(|h| h.id()) == Some(id) {
            return Some(Action::Cancel);
        }
        self.bound.iter().find(|(i, _, _)| *i == id).map(|(_, a, _)| *a)
    }
}

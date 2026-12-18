//! Everything drawn on screen: sidebar, pages and the floating flow bar.

use crate::app::{AdvaFlow, Page, Phase};
use crate::hotkeys::KEYS;
use crate::model::{stats, times_faster, Shortcut, Shortcuts};
use crate::platform::{self, SpeechAuth, LANGUAGES};
use crate::text::{self, AppGroup, Cleanup, DictEntry, Snippet, Style};
use egui::{vec2, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Ui};

pub const ACCENT: Color32 = Color32::from_rgb(0x5b, 0x4b, 0xdb);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xec, 0xe9, 0xfc);
const INK: Color32 = Color32::from_rgb(0x1c, 0x1b, 0x19);
const MUTED: Color32 = Color32::from_rgb(0x77, 0x75, 0x70);
const RED: Color32 = Color32::from_rgb(0xd6, 0x45, 0x45);

#[derive(Default)]
pub struct UiState {
    /// The floating bar was dragged this session, so its new position is tracked.
    pub bar_moved: bool,
    pub dict_search: String,
    pub dict_new: String,
    pub dict_miss: String,
    pub dict_is_rule: bool,
    pub dict_adding: bool,
    pub dict_edit: Option<(usize, DictEntry)>,
    pub snip_search: String,
    pub snip_new: Snippet2,
    pub snip_adding: bool,
    pub snip_edit: Option<(usize, Snippet)>,
    pub confirm: Option<Confirm>,
    pub style_tab: usize,
    pub new_app: String,
    pub editing_shortcut: Option<usize>,
    pub shortcut_draft: Option<Shortcut>,
}

#[derive(Default)]
pub struct Snippet2 {
    pub trigger: String,
    pub expansion: String,
}

pub enum Confirm {
    DeleteWord(usize),
    DeleteSnippet(usize),
    DeleteHistory,
}

struct Palette {
    bg: Color32,
    card: Color32,
    ink: Color32,
    muted: Color32,
    line: Color32,
}

fn pal(ui: &Ui) -> Palette {
    if ui.visuals().dark_mode {
        Palette {
            bg: Color32::from_rgb(0x1a, 0x1a, 0x1a),
            card: Color32::from_rgb(0x26, 0x26, 0x25),
            ink: Color32::from_rgb(0xec, 0xeb, 0xe6),
            muted: Color32::from_rgb(0x9d, 0x9c, 0x98),
            line: Color32::from_rgb(0x3a, 0x3a, 0x38),
        }
    } else {
        Palette {
            bg: Color32::from_rgb(0xf3, 0xf2, 0xee),
            card: Color32::WHITE,
            ink: INK,
            muted: MUTED,
            line: Color32::from_rgb(0xe4, 0xe2, 0xdc),
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = ACCENT;
    v.hyperlink_color = ACCENT;
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    if !dark {
        v.panel_fill = Color32::from_rgb(0xf3, 0xf2, 0xee);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xec, 0xeb, 0xe6);
        v.widgets.inactive.bg_fill = Color32::from_rgb(0xe6, 0xe4, 0xde);
        v.extreme_bg_color = Color32::from_rgb(0xf4, 0xf3, 0xef);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0xdc, 0xda, 0xd3));
        v.override_text_color = Some(INK);
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(26.0));
    });
}

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui);
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn primary(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(ACCENT)
            .corner_radius(CornerRadius::same(10))
            .min_size(vec2(0.0, 34.0)),
    )
}

fn page_title(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).size(26.0).strong());
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).color(pal(ui).muted));
    }
    ui.add_space(10.0);
}

/// The round "wave" mark used as the app logo (an original shape).
fn logo(ui: &mut Ui, size: f32) {
    let (r, p) = ui.allocate_painter(vec2(size, size), Sense::hover());
    let c = r.rect.center();
    p.circle_filled(c, size / 2.0, ACCENT);
    let hs = [0.35, 0.7, 1.0, 0.6, 0.3];
    for (i, h) in hs.iter().enumerate() {
        let x = c.x + (i as f32 - 2.0) * size * 0.14;
        let half = size * 0.28 * h;
        p.line_segment([egui::pos2(x, c.y - half), egui::pos2(x, c.y + half)], Stroke::new(size * 0.07, Color32::WHITE));
    }
}

fn waveform(ui: &mut Ui, levels: &[f32], width: f32, height: f32, color: Color32) {
    let (r, p) = ui.allocate_painter(vec2(width, height), Sense::hover());
    let n = levels.len().max(1) as f32;
    let step = width / n;
    for (i, l) in levels.iter().enumerate() {
        let x = r.rect.left() + step * (i as f32 + 0.5);
        let half = (height * 0.5 * l.max(0.06)).min(height * 0.5);
        p.line_segment([egui::pos2(x, r.rect.center().y - half), egui::pos2(x, r.rect.center().y + half)], Stroke::new((step * 0.55).max(2.0), color));
    }
}

impl AdvaFlow {
    pub fn draw(&mut self, ctx: &egui::Context) {
        let dark = ctx.style().visuals.dark_mode;
        let side_fill = if dark { Color32::from_rgb(0x20, 0x20, 0x20) } else { Color32::from_rgb(0xeb, 0xea, 0xe4) };
        egui::SidePanel::left("nav")
            .exact_width(218.0)
            .resizable(false)
            .frame(Frame::new().fill(side_fill).inner_margin(Margin::symmetric(14, 18)))
            .show(ctx, |ui| self.sidebar(ui));
        let bg = if dark { Color32::from_rgb(0x1a, 0x1a, 0x1a) } else { Color32::from_rgb(0xf6, 0xf5, 0xf1) };
        egui::CentralPanel::default().frame(Frame::new().fill(bg).inner_margin(Margin { left: 32, right: 32, top: if cfg!(target_os = "macos") { 34 } else { 22 }, bottom: 22 })).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(900.0));
                match self.page {
                    Page::Home => self.home(ui),
                    Page::Dictionary => self.dictionary(ui),
                    Page::Snippets => self.snippets(ui),
                    Page::Style => self.style_page(ui),
                    Page::Settings => self.settings(ui),
                }
            });
        });
        self.confirm_dialog(ctx);
        if let Some(t) = &self.toast {
            let (text, error) = (t.text.clone(), t.error);
            egui::Area::new(egui::Id::new("toast"))
                .anchor(egui::Align2::CENTER_BOTTOM, vec2(100.0, -24.0))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(if error { RED } else { INK })
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(16, 10))
                        .show(ui, |ui| ui.label(RichText::new(text).color(Color32::WHITE)));
                });
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = pal(ui);
        // room for the window's red/yellow/green buttons
        if cfg!(target_os = "macos") {
            ui.add_space(26.0);
        }
        ui.horizontal(|ui| {
            logo(ui, 30.0);
            ui.label(RichText::new("Adva-Flow").size(20.0).strong());
        });
        ui.add_space(18.0);
        let items = [
            (Page::Home, "🏠", "Home"),
            (Page::Dictionary, "📖", "Dictionary"),
            (Page::Snippets, "✂", "Snippets"),
            (Page::Style, "🎨", "Style"),
            (Page::Settings, "⚙", "Settings"),
        ];
        for (page, icon, label) in items {
            let selected = self.page == page;
            let fill = if selected { p.card } else { Color32::TRANSPARENT };
            let resp = Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon).size(15.0));
                        ui.label(RichText::new(label).size(15.0).color(if selected { p.ink } else { p.muted }).strong());
                    });
                })
                .response
                .interact(Sense::click());
            if resp.clicked() {
                self.page = page;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        let speech_line = self.speech != SpeechAuth::Allowed;
        let reserve = if speech_line { 150.0 } else { 124.0 };
        ui.add_space((ui.available_height() - reserve).max(8.0));
        if speech_line {
            ui.label(RichText::new(format!("🎤 Speech: {}", self.speech.label())).size(12.0).color(p.muted));
        }
        Frame::new().fill(p.card).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Dictate anywhere").strong());
            ui.label(RichText::new(format!("Hold {} and speak, then let go.", self.store.settings.shortcuts.push_to_talk.label())).color(p.muted).size(12.5));
            ui.label(RichText::new(format!("Hands-free: {}", self.store.settings.shortcuts.hands_free.label())).color(p.muted).size(12.5));
        });
    }

    fn dictate_button(&mut self, ui: &mut Ui) {
        match &self.phase {
            Phase::Recording(s) => {
                let secs = s.rec.elapsed();
                ui.horizontal(|ui| {
                    waveform(ui, &self.levels.clone(), 180.0, 34.0, ACCENT);
                    ui.label(RichText::new(format!("{:01}:{:02}", secs as u32 / 60, secs as u32 % 60)).monospace());
                    if primary(ui, "■  Finish").clicked() {
                        self.finish();
                    }
                    if ui.button("Cancel").clicked() {
                        self.cancel();
                    }
                });
            }
            Phase::Working => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Turning your voice into text…");
                });
            }
            Phase::Idle => {
                if primary(ui, "🎤  Try dictation").clicked() {
                    self.start(true, true);
                }
            }
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        let p = pal(ui);
        let name = self.store.settings.first_name.trim().to_string();
        let title = if name.is_empty() { "Welcome back!".to_string() } else { format!("Welcome back, {name}") };
        page_title(ui, &title, &format!("Get into the flow: hold {} in any app and talk.", self.store.settings.shortcuts.push_to_talk.label()));

        let needs_speech = self.speech != SpeechAuth::Allowed && self.speech != SpeechAuth::Unsupported;
        let needs_typing = !platform::accessibility_trusted();
        if needs_speech || needs_typing {
            Frame::new().fill(ACCENT_SOFT).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let msg = match (needs_speech, needs_typing) {
                        (true, true) => "Finish setup: allow speech recognition, and Accessibility so Adva-Flow can type into the selected window.",
                        (true, false) => "Finish setup to dictate: allow the microphone and Mac speech recognition.",
                        _ => "Turn on \"adva-flow-keys\" under Accessibility so Adva-Flow can type into the selected window (until then it copies the text).",
                    };
                    ui.label(RichText::new(msg).color(INK));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary(ui, "Open settings").clicked() {
                            self.page = Page::Settings;
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }

        let st = stats(&self.store.history);
        ui.columns(4, |cols| {
            let items = [
                ("Total words", format!("{}", st.total_words)),
                ("Words per minute", if st.wpm > 0 { st.wpm.to_string() } else { "—".into() }),
                ("Dictation streak", format!("{} {}", st.day_streak, if st.day_streak == 1 { "day" } else { "days" })),
                ("Faster than typing", if st.wpm > 0 { format!("{:.1}×", times_faster(st.wpm)) } else { "—".into() }),
            ];
            for (c, (label, value)) in cols.iter_mut().zip(items) {
                card(c, |ui| {
                    ui.label(RichText::new(label).size(12.5).color(p.muted));
                    ui.label(RichText::new(value).size(24.0).strong());
                });
            }
        });
        ui.add_space(8.0);

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Try it here").strong().size(16.0));
                    ui.label(RichText::new("Dictate into this box to test your microphone, words and style.").color(p.muted));
                });
            });
            ui.add_space(6.0);
            ui.add(egui::TextEdit::multiline(&mut self.try_text).desired_rows(3).desired_width(f32::INFINITY).hint_text("Your words will appear here…"));
            ui.add_space(4.0);
            self.dictate_button(ui);
        });
        ui.add_space(14.0);

        if self.store.history.is_empty() {
            card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(14.0);
                    logo(ui, 46.0);
                    ui.label(RichText::new("No dictations yet").strong().size(17.0));
                    ui.label(RichText::new("Skip the keyboard and just talk. Your dictations will be listed here.").color(p.muted));
                    ui.add_space(14.0);
                });
            });
            return;
        }

        let today = chrono::Local::now().date_naive();
        let mut current_day = None;
        let mut action: Option<(usize, &'static str)> = None;
        for (i, h) in self.store.history.iter().enumerate().take(200) {
            let d = h.time.date_naive();
            if current_day != Some(d) {
                current_day = Some(d);
                let head = if d == today {
                    "Today's dictations".to_string()
                } else if Some(d) == today.pred_opt() {
                    "Yesterday's dictations".to_string()
                } else {
                    format!("{} dictations", h.time.format("%B %-d"))
                };
                ui.add_space(8.0);
                ui.label(RichText::new(head).strong().size(15.0));
            }
            Frame::new().fill(p.card).stroke(Stroke::new(1.0_f32, p.line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.add_sized([70.0, 18.0], egui::Label::new(RichText::new(h.time.format("%-I:%M %p").to_string()).color(p.muted).size(12.5)));
                    let shown = if h.show_raw { &h.raw } else { &h.text };
                    // the words take the middle, wrapping; app name and menu sit on the right
                    let text_w = (ui.available_width() - 150.0).max(120.0);
                    ui.allocate_ui_with_layout(vec2(text_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(text_w);
                        ui.add(egui::Label::new(RichText::new(shown).color(p.ink).size(14.5)).wrap());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        ui.menu_button("•••", |ui| {
                            if ui.button("Copy").clicked() {
                                action = Some((i, "copy"));
                                ui.close_menu();
                            }
                            let label = if h.show_raw { "Redo cleanup" } else { "Undo cleanup" };
                            if h.raw != h.text && ui.button(label).clicked() {
                                action = Some((i, "toggle"));
                                ui.close_menu();
                            }
                            if ui.button("Delete").clicked() {
                                action = Some((i, "delete"));
                                ui.close_menu();
                            }
                        });
                        ui.label(RichText::new(&h.app).size(11.5).color(p.muted));
                        if h.pressed_enter {
                            ui.label(RichText::new("+ Enter").size(11.0).color(ACCENT)).on_hover_text("You said \"press enter\", so Enter was pressed after pasting");
                        }
                    });
                });
            });
        }
        if let Some((i, what)) = action {
            match what {
                "copy" => {
                    let h = &self.store.history[i];
                    let t = if h.show_raw { h.raw.clone() } else { h.text.clone() };
                    let _ = platform::copy_text(&t);
                    self.notify("Copied", false);
                }
                "toggle" => {
                    let h = &mut self.store.history[i];
                    h.show_raw = !h.show_raw;
                    self.save();
                }
                _ => {
                    self.store.history.remove(i);
                    self.save();
                }
            }
        }
    }

    fn dictionary(&mut self, ui: &mut Ui) {
        let p = pal(ui);
        page_title(ui, "Dictionary", "Names, terms and spellings Adva-Flow should get right every time.");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.ui.dict_search).hint_text("🔍 Search your words").desired_width(320.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary(ui, "+ Add new").clicked() {
                    self.ui.dict_adding = !self.ui.dict_adding;
                }
            });
        });
        if self.ui.dict_adding {
            card(ui, |ui| {
                ui.label(RichText::new("Add to your words").strong().size(16.0));
                ui.add(egui::TextEdit::singleline(&mut self.ui.dict_new).hint_text("Word, as it should be written").desired_width(f32::INFINITY));
                ui.checkbox(&mut self.ui.dict_is_rule, "Fix a misspelling")
                    .on_hover_text("Turns the word into a fix: whenever the misspelt version is heard, it's replaced.");
                if self.ui.dict_is_rule {
                    ui.add(egui::TextEdit::singleline(&mut self.ui.dict_miss).hint_text("Misspelling, as it comes out").desired_width(f32::INFINITY));
                }
                ui.horizontal(|ui| {
                    let ok = !self.ui.dict_new.trim().is_empty() && (!self.ui.dict_is_rule || !self.ui.dict_miss.trim().is_empty());
                    if ui.add_enabled(ok, egui::Button::new(RichText::new("Add word").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        let word = self.ui.dict_new.trim().to_string();
                        let miss = self.ui.dict_is_rule.then(|| self.ui.dict_miss.trim().to_string());
                        if self.store.dictionary.iter().any(|d| d.word.eq_ignore_ascii_case(&word) && d.misspelling == miss) {
                            self.notify("That word is already in your dictionary", true);
                        } else {
                            self.store.dictionary.insert(0, DictEntry { word, misspelling: miss });
                            self.ui.dict_new.clear();
                            self.ui.dict_miss.clear();
                            self.ui.dict_adding = false;
                            self.save();
                            self.notify("Word added", false);
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.ui.dict_adding = false;
                    }
                });
            });
        }
        ui.add_space(6.0);
        let q = self.ui.dict_search.to_lowercase();
        let rows: Vec<usize> = (0..self.store.dictionary.len())
            .filter(|&i| {
                let d = &self.store.dictionary[i];
                q.is_empty() || d.word.to_lowercase().contains(&q) || d.misspelling.as_deref().unwrap_or("").to_lowercase().contains(&q)
            })
            .collect();
        if rows.is_empty() {
            card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if self.store.dictionary.is_empty() {
                        ui.label(RichText::new("No words yet").strong());
                        ui.label(RichText::new("Add names, product terms or anything that keeps coming out wrong.").color(p.muted));
                    } else {
                        ui.label(RichText::new("No results found").strong());
                        ui.label(RichText::new("No words match your search").color(p.muted));
                    }
                });
            });
        }
        let mut edit_req = None;
        for i in rows {
            let d = self.store.dictionary[i].clone();
            Frame::new().fill(p.card).stroke(Stroke::new(1.0_f32, p.line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if let Some(m) = &d.misspelling {
                        ui.label(RichText::new(m).color(p.muted).strikethrough());
                        ui.label(RichText::new("»").color(p.muted));
                    }
                    ui.label(RichText::new(&d.word).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                            self.ui.confirm = Some(super::ui::Confirm::DeleteWord(i));
                        }
                        if ui.small_button("✏").on_hover_text("Edit").clicked() {
                            edit_req = Some((i, d.clone()));
                        }
                    });
                });
            });
        }
        if edit_req.is_some() {
            self.ui.dict_edit = edit_req;
        }
        let mut close = false;
        if let Some((i, e)) = self.ui.dict_edit.as_mut() {
            let mut save = false;
            egui::Modal::new(egui::Id::new("dict_edit")).show(ui.ctx(), |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new("Edit word").strong().size(17.0));
                ui.add(egui::TextEdit::singleline(&mut e.word).hint_text("Word").desired_width(f32::INFINITY));
                let mut rule = e.misspelling.is_some();
                if ui.checkbox(&mut rule, "Fix a misspelling").changed() {
                    e.misspelling = rule.then(String::new);
                }
                if let Some(m) = e.misspelling.as_mut() {
                    ui.add(egui::TextEdit::singleline(m).hint_text("Misspelling").desired_width(f32::INFINITY));
                }
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Save changes").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            if save && !e.word.trim().is_empty() {
                if let Some(slot) = self.store.dictionary.get_mut(*i) {
                    *slot = e.clone();
                }
                close = true;
                self.dirty_flag();
            }
        }
        if close {
            self.ui.dict_edit = None;
        }
    }

    fn dirty_flag(&mut self) {
        self.save();
    }

    fn snippets(&mut self, ui: &mut Ui) {
        let p = pal(ui);
        page_title(ui, "Snippets", "Say a short cue and Adva-Flow types the full text, like an address or a booking link.");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.ui.snip_search).hint_text("🔍 Search your snippets").desired_width(320.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary(ui, "+ Add new").clicked() {
                    self.ui.snip_adding = !self.ui.snip_adding;
                }
            });
        });
        if self.ui.snip_adding {
            card(ui, |ui| {
                ui.label(RichText::new("Add snippet").strong().size(16.0));
                ui.add(egui::TextEdit::singleline(&mut self.ui.snip_new.trigger).hint_text("What you say, e.g. \"my calendar link\"").desired_width(f32::INFINITY));
                ui.add(egui::TextEdit::multiline(&mut self.ui.snip_new.expansion).hint_text("What gets typed").desired_rows(3).desired_width(f32::INFINITY));
                let too_long = self.ui.snip_new.expansion.chars().count() > text::SNIPPET_MAX_CHARS;
                if too_long {
                    ui.label(RichText::new("This text is too long. Please shorten it.").color(RED));
                }
                ui.horizontal(|ui| {
                    let ok = !self.ui.snip_new.trigger.trim().is_empty() && !self.ui.snip_new.expansion.trim().is_empty() && !too_long;
                    if ui.add_enabled(ok, egui::Button::new(RichText::new("Add snippet").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        let s = Snippet { trigger: self.ui.snip_new.trigger.trim().to_string(), expansion: self.ui.snip_new.expansion.clone() };
                        if self.store.snippets.iter().any(|x| x.trigger.eq_ignore_ascii_case(&s.trigger)) {
                            self.notify("You already have a snippet with that cue", true);
                        } else {
                            self.store.snippets.insert(0, s);
                            self.ui.snip_new = Default::default();
                            self.ui.snip_adding = false;
                            self.save();
                            self.notify("Snippet added", false);
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.ui.snip_adding = false;
                    }
                });
            });
        }
        ui.add_space(6.0);
        let q = self.ui.snip_search.to_lowercase();
        let rows: Vec<usize> = (0..self.store.snippets.len())
            .filter(|&i| {
                let s = &self.store.snippets[i];
                q.is_empty() || s.trigger.to_lowercase().contains(&q) || s.expansion.to_lowercase().contains(&q)
            })
            .collect();
        if rows.is_empty() {
            card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if self.store.snippets.is_empty() {
                        ui.label(RichText::new("No snippets yet").strong());
                        ui.label(RichText::new("Try one for your email sign-off or a link you share often.").color(p.muted));
                    } else {
                        ui.label(RichText::new("No results found").strong());
                        ui.label(RichText::new("No snippets match your search").color(p.muted));
                    }
                });
            });
        }
        let mut edit_req = None;
        for i in rows {
            let s = self.store.snippets[i].clone();
            Frame::new().fill(p.card).stroke(Stroke::new(1.0_f32, p.line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&s.trigger).strong());
                    ui.label(RichText::new("»").color(p.muted));
                    let preview: String = s.expansion.chars().take(90).collect::<String>().replace('\n', " ");
                    ui.label(RichText::new(preview).color(p.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                            self.ui.confirm = Some(Confirm::DeleteSnippet(i));
                        }
                        if ui.small_button("✏").on_hover_text("Edit").clicked() {
                            edit_req = Some((i, s.clone()));
                        }
                    });
                });
            });
        }
        if edit_req.is_some() {
            self.ui.snip_edit = edit_req;
        }
        let mut close = false;
        let mut save = false;
        if let Some((_, s)) = self.ui.snip_edit.as_mut() {
            egui::Modal::new(egui::Id::new("snip_edit")).show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new("Edit snippet").strong().size(17.0));
                ui.add(egui::TextEdit::singleline(&mut s.trigger).hint_text("Snippet").desired_width(f32::INFINITY));
                ui.add(egui::TextEdit::multiline(&mut s.expansion).hint_text("Expansion").desired_rows(4).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Save changes").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        if save {
            if let Some((i, s)) = self.ui.snip_edit.take() {
                if !s.trigger.trim().is_empty() && s.expansion.chars().count() <= text::SNIPPET_MAX_CHARS {
                    if let Some(slot) = self.store.snippets.get_mut(i) {
                        *slot = s;
                    }
                    self.save();
                } else {
                    self.notify("A snippet needs a cue and a text under 4000 characters", true);
                }
            }
        }
        if close {
            self.ui.snip_edit = None;
        }
    }

    fn style_page(&mut self, ui: &mut Ui) {
        let p = pal(ui);
        page_title(ui, "Style", "Choose how much Adva-Flow tidies your words, and how they sound in each kind of app.");
        let tabs = ["Auto cleanup", "Personal messages", "Work messages", "Email", "Other"];
        ui.horizontal(|ui| {
            for (i, t) in tabs.iter().enumerate() {
                let sel = self.ui.style_tab == i;
                let b = egui::Button::new(RichText::new(*t).color(if sel { Color32::WHITE } else { p.ink }))
                    .fill(if sel { ACCENT } else { p.card })
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .corner_radius(CornerRadius::same(18));
                if ui.add(b).clicked() {
                    self.ui.style_tab = i;
                }
            }
        });
        ui.add_space(8.0);
        if self.ui.style_tab == 0 {
            Frame::new().fill(ACCENT_SOFT).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Cleanup applies to every dictation").strong().color(INK));
                ui.label(RichText::new("Your original words are always kept: open the ••• menu next to a dictation on Home and choose \"Undo cleanup\".").color(INK));
            });
            ui.add_space(8.0);
            let sample = "um so we're we're still on for coffee right? i think we should uh leave earlier you know there might be traffic at 5 no wait 6";
            for lvl in Cleanup::ALL {
                let sel = self.store.settings.cleanup == lvl;
                let resp = Frame::new()
                    .fill(p.card)
                    .stroke(Stroke::new(if sel { 2.0_f32 } else { 1.0 }, if sel { ACCENT } else { p.line }))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let _ = ui.radio(sel, "");
                            ui.label(RichText::new(lvl.label()).strong().size(16.0));
                            ui.label(RichText::new(lvl.description()).color(p.muted));
                        });
                        ui.label(RichText::new(format!("“{}”", text::apply_cleanup(sample, lvl))).color(p.muted));
                    })
                    .response
                    .interact(Sense::click());
                if resp.clicked() {
                    self.store.settings.cleanup = lvl;
                    self.save();
                }
            }
            return;
        }
        let group = AppGroup::ALL[self.ui.style_tab - 1];
        Frame::new().fill(ACCENT_SOFT).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let msg = match group {
                AppGroup::Other => "This style applies in every app not listed in the other tabs".to_string(),
                g => format!("This style applies in {}", g.label().to_lowercase()),
            };
            ui.label(RichText::new(msg).strong().color(INK));
            if group != AppGroup::Other {
                let mut apps: Vec<String> = group.default_apps().iter().map(|s| s.to_string()).collect();
                let extra = self.store.settings.extra_apps.get(&group).cloned().unwrap_or_default();
                apps.extend(extra.iter().cloned());
                ui.label(RichText::new(apps.join(" · ")).color(INK));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.ui.new_app).hint_text("Add an app by name").desired_width(220.0));
                    if ui.button("+ Add app").clicked() && !self.ui.new_app.trim().is_empty() {
                        let name = self.ui.new_app.trim().to_string();
                        self.store.settings.extra_apps.entry(group).or_default().push(name);
                        self.ui.new_app.clear();
                        self.save();
                    }
                    if !extra.is_empty() && ui.button("Remove added apps").clicked() {
                        self.store.settings.extra_apps.remove(&group);
                        self.save();
                    }
                });
            }
        });
        ui.add_space(8.0);
        let base = text::apply_cleanup(group.sample(), Cleanup::Light);
        let current = self.store.settings.style_for(group);
        ui.columns(2, |cols| {
            for (i, s) in Style::ALL.iter().enumerate() {
                let ui = &mut cols[i % 2];
                let sel = current == *s;
                let resp = Frame::new()
                    .fill(p.card)
                    .stroke(Stroke::new(if sel { 2.0_f32 } else { 1.0 }, if sel { ACCENT } else { p.line }))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(130.0);
                        ui.label(RichText::new(s.title()).strong().size(20.0));
                        ui.label(RichText::new(s.subtitle()).color(p.muted).size(12.5));
                        ui.add_space(6.0);
                        ui.label(text::apply_style(&base, *s, group));
                    })
                    .response
                    .interact(Sense::click());
                if resp.clicked() {
                    self.store.settings.styles.insert(group, *s);
                    self.save();
                }
                ui.add_space(6.0);
            }
        });
    }

    fn shortcut_row(&mut self, ui: &mut Ui, idx: usize, title: &str, desc: &str) {
        let p = pal(ui);
        let get = |s: &Shortcuts| match idx {
            0 => s.push_to_talk.clone(),
            1 => s.hands_free.clone(),
            2 => s.paste_last.clone(),
            _ => s.copy_last.clone(),
        };
        let current = get(&self.store.settings.shortcuts);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).strong());
                ui.label(RichText::new(desc).color(p.muted).size(12.5));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(RichText::new(current.label()).monospace()).on_hover_text("Change").clicked() {
                    self.ui.editing_shortcut = Some(idx);
                    self.ui.shortcut_draft = Some(current.clone());
                }
            });
        });
        if self.ui.editing_shortcut == Some(idx) {
            let mut done = None;
            if let Some(d) = self.ui.shortcut_draft.as_mut() {
                Frame::new().fill(p.bg).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut d.ctrl, "Ctrl");
                        ui.checkbox(&mut d.alt, if cfg!(target_os = "macos") { "Option" } else { "Alt" });
                        ui.checkbox(&mut d.shift, "Shift");
                        ui.checkbox(&mut d.cmd, if cfg!(target_os = "macos") { "Cmd" } else { "Win" });
                        egui::ComboBox::from_id_salt(("key", idx)).selected_text(d.key.clone()).show_ui(ui, |ui| {
                            for k in KEYS {
                                ui.selectable_value(&mut d.key, k.to_string(), *k);
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        let has_mod = d.ctrl || d.alt || d.shift || d.cmd;
                        if ui.add_enabled(has_mod, egui::Button::new(RichText::new("Save").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                            done = Some(Some(d.clone()));
                        }
                        if ui.button("Reset to default").clicked() {
                            done = Some(Some(get(&Shortcuts::default())));
                        }
                        if ui.button("Cancel").clicked() {
                            done = Some(None);
                        }
                        if !has_mod {
                            ui.label(RichText::new("Add at least one of Ctrl, Option, Shift or Cmd").color(RED).size(12.0));
                        }
                    });
                });
            }
            if let Some(res) = done {
                if let Some(sc) = res {
                    let s = &mut self.store.settings.shortcuts;
                    match idx {
                        0 => s.push_to_talk = sc,
                        1 => s.hands_free = sc,
                        2 => s.paste_last = sc,
                        _ => s.copy_last = sc,
                    }
                    if s.push_to_talk == s.hands_free {
                        self.notify("Push to talk and Hands-free need different shortcuts", true);
                    }
                    self.rebind_hotkeys();
                    self.save();
                }
                self.ui.editing_shortcut = None;
                self.ui.shortcut_draft = None;
            }
        }
        ui.separator();
    }

    fn settings(&mut self, ui: &mut Ui) {
        let p = pal(ui);
        page_title(ui, "Settings", "");
        ui.label(RichText::new("General").strong().size(17.0));
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("First name");
                if ui.add(egui::TextEdit::singleline(&mut self.store.settings.first_name).desired_width(220.0)).changed() {
                    self.save();
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Microphone");
                let sel = self.store.settings.microphone.clone().unwrap_or_else(|| "System default".into());
                let mut choice = self.store.settings.microphone.clone();
                egui::ComboBox::from_id_salt("mic").selected_text(sel).width(300.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut choice, None, "System default");
                    for m in &self.mics {
                        ui.selectable_value(&mut choice, Some(m.clone()), m);
                    }
                });
                if choice != self.store.settings.microphone {
                    self.store.settings.microphone = choice;
                    self.save();
                }
                if ui.small_button("↻").on_hover_text("Look for microphones again").clicked() {
                    self.mics = crate::audio::input_devices();
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Language");
                let cur = self.store.settings.language.clone();
                let label = LANGUAGES.iter().find(|(id, _)| *id == cur).map(|(_, l)| l.to_string()).unwrap_or(cur.clone());
                let mut choice = cur.clone();
                egui::ComboBox::from_id_salt("lang").selected_text(label).width(220.0).show_ui(ui, |ui| {
                    for (id, l) in LANGUAGES {
                        ui.selectable_value(&mut choice, id.to_string(), *l);
                    }
                });
                if choice != cur {
                    self.store.settings.language = choice;
                    self.save();
                }
            });
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Shortcuts").strong().size(17.0));
        card(ui, |ui| {
            self.shortcut_row(ui, 0, "Push to talk", "Hold to say something short");
            self.shortcut_row(ui, 1, "Hands-free mode", "Press once to start and again to stop");
            self.shortcut_row(ui, 2, "Paste last transcript", "Paste the last thing you dictated");
            self.shortcut_row(ui, 3, "Copy last transcript", "Copy the last thing you dictated");
            ui.label(RichText::new("Esc cancels while you're dictating.").color(p.muted).size(12.5));
            if let Some(e) = &self.hotkey_error {
                ui.label(RichText::new(format!("Shortcuts are off: {e}")).color(RED));
            }
            if let Some(h) = &self.hotkeys {
                for pr in &h.problems {
                    ui.label(RichText::new(pr).color(RED));
                }
            }
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Dictation").strong().size(17.0));
        card(ui, |ui| {
            let s = &mut self.store.settings;
            let mut changed = false;
            if platform::new_engine_available() {
                changed |= ui.checkbox(&mut s.new_engine, "Use Apple's newest dictation engine (most accurate, works on this Mac)").changed();
                ui.label(RichText::new("The same engine as keyboard dictation, with punctuation. The first dictation may take a little longer while macOS fetches the language.").color(p.muted).size(12.5));
            }
            changed |= ui.checkbox(&mut s.on_device_only, "Classic recogniser: keep speech on this Mac").changed();
            ui.label(RichText::new("Used for languages the new engine doesn't know, or when it's turned off. When this is off, Apple's servers may help.").color(p.muted).size(12.5));
            ui.add_space(4.0);
            ui.label(RichText::new("Press Enter after typing").strong());
            let current = s.enter_mode();
            ui.horizontal_wrapped(|ui| {
                for m in crate::model::EnterMode::ALL {
                    if ui.radio(current == m, m.label()).clicked() && current != m {
                        s.enter_mode = Some(m);
                        changed = true;
                    }
                }
            });
            ui.label(RichText::new(match current {
                crate::model::EnterMode::Off => "Your words are typed and nothing else is pressed.",
                crate::model::EnterMode::WhenSaid => "End with \"press enter\" (or \"hit enter\") to send: the phrase isn't typed, then Enter is pressed.",
                crate::model::EnterMode::Always => "Enter is pressed right after your words are typed, so chat messages send by themselves.",
            }).color(p.muted).size(12.5));
            ui.add_space(4.0);
            changed |= ui.checkbox(&mut s.sounds, "Play sounds when dictation starts and stops").changed();
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut s.show_bar, "Show the floating bar (drag it anywhere)").changed();
                if s.bar_pos.is_some() && ui.small_button("Put it back at the bottom").clicked() {
                    s.bar_pos = None;
                    self.ui.bar_moved = false;
                    changed = true;
                }
            });
            changed |= ui.checkbox(&mut s.close_to_menu_bar, "Keep running in the menu bar when I close the window").changed();
            ui.label(RichText::new("The red button then just hides the window. Use the Adva-Flow icon at the top of the screen to open it again or quit.").color(p.muted).size(12.5));
            changed |= ui.checkbox(&mut s.restore_clipboard, "Put back what was on the clipboard after pasting").changed();
            let before = s.dark;
            changed |= ui.checkbox(&mut s.dark, "Dark theme").changed();
            if s.dark != before {
                apply_theme(ui.ctx(), s.dark);
            }
            if changed {
                self.save();
            }
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Permissions").strong().size(17.0));
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Speech recognition").strong());
                ui.label(RichText::new(self.speech.label()).color(p.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.speech == SpeechAuth::NotAsked && primary(ui, "Allow").clicked() {
                        self.speech = platform::request_speech();
                    }
                    if ui.button("Check again").clicked() {
                        self.speech = platform::speech_status();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Typing into the selected window").strong());
                let ok = platform::accessibility_trusted();
                ui.label(RichText::new(if ok { "Allowed" } else { "Needs Accessibility" }).color(p.muted));
                if !ok {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary(ui, "Allow").clicked() {
                            platform::request_typing_permission();
                        }
                    });
                }
            });
            ui.label(RichText::new("Adva-Flow types by pasting into whichever window is selected when you finish speaking. Key presses come from a small helper called \"adva-flow-keys\": turn it on once under Privacy & Security > Accessibility and it stays allowed, even when Adva-Flow is updated.").color(p.muted).size(12.5));
            if ui.link("Show the helper in Finder").clicked() {
                if let Some(path) = platform::typing_helper_path() {
                    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
                }
            }
            ui.label(RichText::new("The microphone is asked for the first time you dictate.").color(p.muted).size(12.5));
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Data").strong().size(17.0));
        card(ui, |ui| {
            if ui.checkbox(&mut self.store.settings.keep_history, "Keep a history of dictations on this Mac").changed() {
                self.save();
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} dictations saved", self.store.history.len())).color(p.muted));
                if ui.add(egui::Button::new(RichText::new("Delete history…").color(RED))).clicked() {
                    self.ui.confirm = Some(Confirm::DeleteHistory);
                }
            });
            ui.label(RichText::new("Nothing leaves this computer: words, snippets and history are stored locally.").color(p.muted).size(12.5));
        });
        ui.add_space(20.0);
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.ui.confirm else { return };
        let (title, body) = match c {
            Confirm::DeleteWord(i) => ("Delete this word?", format!("'{}' will be deleted for good.", self.store.dictionary.get(*i).map(|d| d.word.as_str()).unwrap_or(""))),
            Confirm::DeleteSnippet(i) => ("Delete this snippet?", format!("'{}' will be deleted for good.", self.store.snippets.get(*i).map(|d| d.trigger.as_str()).unwrap_or(""))),
            Confirm::DeleteHistory => ("Delete all dictations?", "Your whole dictation history will be deleted.".to_string()),
        };
        let mut yes = false;
        let mut no = false;
        egui::Modal::new(egui::Id::new("confirm")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new(title).strong().size(17.0));
            ui.label(body);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Yes, delete it").color(Color32::WHITE)).fill(RED)).clicked() {
                    yes = true;
                }
                if ui.button("Cancel").clicked() {
                    no = true;
                }
            });
        });
        if yes {
            match self.ui.confirm.take() {
                Some(Confirm::DeleteWord(i)) if i < self.store.dictionary.len() => {
                    self.store.dictionary.remove(i);
                }
                Some(Confirm::DeleteSnippet(i)) if i < self.store.snippets.len() => {
                    self.store.snippets.remove(i);
                }
                Some(Confirm::DeleteHistory) => self.store.history.clear(),
                _ => {}
            }
            self.save();
        }
        if no {
            self.ui.confirm = None;
        }
    }

    /// Floating "glass" pill near the bottom of the screen: a slim translucent bar when
    /// idle (it grows with a hint when you point at it), live voice bars while you
    /// dictate, and soft pulsing dots while the words are being worked out.
    pub fn draw_flow_bar(&mut self, ctx: &egui::Context) {
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1440.0, 900.0));
        let size = vec2(320.0, 86.0);
        let default_pos = egui::pos2((monitor.x - size.x) / 2.0, monitor.y - size.y - 64.0);
        // Where you last dragged it (kept on screen), else bottom centre.
        let pos = match self.store.settings.bar_pos {
            Some([x, y]) => egui::pos2(x.clamp(0.0, (monitor.x - size.x).max(0.0)), y.clamp(0.0, (monitor.y - size.y).max(0.0))),
            None => default_pos,
        };
        let builder = egui::ViewportBuilder::default()
            .with_title("Adva-Flow bar")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size)
            .with_position(pos);
        let mut act: Option<&'static str> = None;
        let levels = self.levels.clone();
        let (recording, hands_free, working, secs) = match &self.phase {
            Phase::Recording(s) => (true, s.hands_free, false, s.rec.elapsed()),
            Phase::Working => (false, false, true, 0.0),
            Phase::Idle => (false, false, false, 0.0),
        };
        let hint = format!("Hold {} to dictate · drag to move", self.store.settings.shortcuts.push_to_talk.label());
        let mut outer: Option<egui::Pos2> = None;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("flow-bar"), builder, |ctx, _| {
            egui::CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                paint_bar(ui, ctx, &BarState { recording, hands_free, working, secs, levels: &levels, hint: &hint }, &mut act);
            });
            outer = ctx.input(|i| i.viewport().outer_rect.map(|r| r.min));
        });
        if act == Some("drag") {
            self.ui.bar_moved = true;
        }
        // After a drag, remember where the bar ended up (saved with the settings).
        if self.ui.bar_moved {
            if let Some(p) = outer {
                let changed = self.store.settings.bar_pos.map(|[x, y]| (x - p.x).abs() > 1.0 || (y - p.y).abs() > 1.0).unwrap_or(true);
                if changed {
                    self.store.settings.bar_pos = Some([p.x, p.y]);
                    self.save();
                }
            }
        }
        match act {
            Some("start") => self.start(true, false),
            Some("cancel") => self.cancel(),
            Some("finish") => self.finish(),
            _ => {}
        }
    }
}

pub struct BarState<'a> {
    pub recording: bool,
    pub hands_free: bool,
    pub working: bool,
    pub secs: f32,
    pub levels: &'a [f32],
    pub hint: &'a str,
}

/// Paints the floating glass pill into `ui` (its own window, or a preview).
pub fn paint_bar(ui: &mut Ui, ctx: &egui::Context, st: &BarState, act: &mut Option<&'static str>) {
    let (recording, hands_free, working, secs, levels, hint) = (st.recording, st.hands_free, st.working, st.secs, st.levels, st.hint);
        let full = ui.max_rect();
        let base_y = full.bottom() - 14.0;
        let hover_zone = egui::Rect::from_center_size(egui::pos2(full.center().x, base_y - 12.0), vec2(200.0, 40.0));
        let hovered = !recording && !working && ui.rect_contains_pointer(hover_zone);
        let target = if recording {
            vec2(if hands_free { 230.0 } else { 196.0 }, 44.0)
        } else if working {
            vec2(108.0, 34.0)
        } else if hovered {
            vec2(196.0, 32.0)
        } else {
            vec2(58.0, 9.0)
        };
        let w = ctx.animate_value_with_time(ui.id().with("bar-w"), target.x, 0.18);
        let h = ctx.animate_value_with_time(ui.id().with("bar-h"), target.y, 0.18);
        let rect = egui::Rect::from_center_size(egui::pos2(full.center().x, base_y - h / 2.0), vec2(w, h));
        let radius = CornerRadius::same((h / 2.0).min(127.0) as u8);
        let painter = ui.painter().clone();
        // soft drop shadow, then frosted glass body with a light rim
        let shadow = egui::epaint::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(70) };
        painter.add(shadow.as_shape(rect, radius));
        painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(22, 22, 30, 150));
        if h > 14.0 {
        // thin light edge along the top, like light catching glass
        let y = rect.top() + 1.5;
        let inset = h * 0.5;
        painter.line_segment([egui::pos2(rect.left() + inset, y), egui::pos2(rect.right() - inset, y)], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)));
    }
        painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 70)), egui::StrokeKind::Inside);
        let resp = ui.interact(rect, ui.id().with("pill"), Sense::click_and_drag());
        // Grab the pill to move the whole bar window anywhere (the OS does the moving).
        if resp.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            *act = Some("drag");
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        let t = ui.input(|i| i.time) as f32;
        if recording && w > 120.0 {
            let pad = if hands_free { 40.0 } else { 58.0 };
            let wave = egui::Rect::from_min_max(rect.left_top() + vec2(pad, 10.0), rect.right_bottom() - vec2(if hands_free { 40.0 } else { 18.0 }, 10.0));
            let n = levels.len().max(1) as f32;
            let step = wave.width() / n;
            for (i, l) in levels.iter().enumerate() {
                let x = wave.left() + step * (i as f32 + 0.5);
                let idle = 0.10 + 0.05 * ((t * 6.0 + i as f32 * 0.7).sin() * 0.5 + 0.5);
                let half = (wave.height() * 0.5 * l.max(idle)).min(wave.height() * 0.5);
                let k = i as f32 / n;
                let c = Color32::from_rgb((200.0 + 55.0 * k) as u8, (190.0 + 40.0 * (1.0 - k)) as u8, 255);
                painter.line_segment([egui::pos2(x, wave.center().y - half), egui::pos2(x, wave.center().y + half)], Stroke::new((step * 0.5).clamp(2.0, 3.5), c));
            }
            if hands_free {
                let x_c = egui::pos2(rect.left() + 21.0, rect.center().y);
                let s_c = egui::pos2(rect.right() - 21.0, rect.center().y);
                painter.circle_filled(x_c, 12.0, Color32::from_rgba_unmultiplied(255, 255, 255, 34));
                let d = 3.6;
                for (a, b) in [(vec2(-d, -d), vec2(d, d)), (vec2(-d, d), vec2(d, -d))] {
                    painter.line_segment([x_c + a, x_c + b], Stroke::new(1.6_f32, Color32::WHITE));
                }
                painter.circle_filled(s_c, 12.0, Color32::from_rgb(0xe5, 0x48, 0x4d));
                painter.rect_filled(egui::Rect::from_center_size(s_c, vec2(8.0, 8.0)), CornerRadius::same(2), Color32::WHITE);
                let xr = egui::Rect::from_center_size(x_c, vec2(26.0, 26.0));
                let sr = egui::Rect::from_center_size(s_c, vec2(26.0, 26.0));
                if ui.interact(xr, ui.id().with("bar-x"), Sense::click()).on_hover_text("Cancel").clicked() {
                    *act = Some("cancel");
                }
                if ui.interact(sr, ui.id().with("bar-stop"), Sense::click()).on_hover_text("Finish and paste").clicked() {
                    *act = Some("finish");
                }
            } else {
                // pulsing red "listening" dot and the time
                let dot = egui::pos2(rect.left() + 16.0, rect.center().y);
                let pulse = (t * 3.0).sin() * 0.5 + 0.5;
                painter.circle_filled(dot, 4.0 + 2.5 * pulse, Color32::from_rgba_unmultiplied(229, 72, 77, (60.0 * pulse) as u8));
                painter.circle_filled(dot, 3.6, Color32::from_rgb(0xe5, 0x48, 0x4d));
                painter.text(egui::pos2(rect.left() + 26.0, rect.center().y), egui::Align2::LEFT_CENTER, format!("{}:{:02}", secs as u32 / 60, secs as u32 % 60), egui::FontId::monospace(10.5), Color32::from_white_alpha(200));
            }
        } else if working && w > 70.0 {
            for k in 0..3 {
                let ph = ((t * 5.0 - k as f32 * 0.8).sin() * 0.5 + 0.5).powf(1.5);
                let c = egui::pos2(rect.center().x + (k as f32 - 1.0) * 15.0, rect.center().y - 3.0 * ph);
                painter.circle_filled(c, 3.4 + 1.2 * ph, Color32::from_rgb(0xc9, 0xc0, 0xff).gamma_multiply(0.45 + 0.55 * ph));
            }
        } else if hovered && w > 150.0 {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, &hint, egui::FontId::proportional(12.0), Color32::from_white_alpha(230));
        }
        if !recording && !working && resp.clicked() {
            *act = Some("start");
        }
        if recording || working || (w - target.x).abs() > 0.5 {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
}

/// Debug only (ADVA_FLOW_BAR_PREVIEW): the bar's states over a colourful backdrop,
/// so a screenshot shows how the see-through glass looks.
pub fn bar_preview(ctx: &egui::Context) {
    egui::Area::new(egui::Id::new("bar-preview")).fixed_pos(egui::pos2(0.0, 0.0)).show(ctx, |ui| {
        let screen = ctx.screen_rect();
        let p = ui.painter().clone();
        let stripes = [Color32::from_rgb(70, 140, 200), Color32::from_rgb(230, 120, 70), Color32::from_rgb(240, 240, 235), Color32::from_rgb(40, 40, 60), Color32::from_rgb(120, 190, 120)];
        let sw = screen.width() / stripes.len() as f32;
        for (i, c) in stripes.iter().enumerate() {
            p.rect_filled(egui::Rect::from_min_size(egui::pos2(i as f32 * sw, 0.0), vec2(sw, screen.height())), CornerRadius::ZERO, *c);
        }
        let levels: Vec<f32> = (0..28).map(|i| ((i as f32 * 0.55).sin() * 0.5 + 0.5) * 0.9).collect();
        let states = [(false, false, false), (true, false, false), (true, true, false), (false, false, true)];
        for (k, (rec, hf, work)) in states.iter().enumerate() {
            let rect = egui::Rect::from_min_size(egui::pos2(60.0 + (k % 2) as f32 * 520.0, 120.0 + (k / 2) as f32 * 220.0), vec2(320.0, 86.0));
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(k).max_rect(rect));
            let mut act = None;
            paint_bar(&mut child, ctx, &BarState { recording: *rec, hands_free: *hf, working: *work, secs: 4.0, levels: &levels, hint: "Hold Ctrl + Option + Space to dictate" }, &mut act);
        }
    });
}

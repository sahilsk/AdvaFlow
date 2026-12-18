//! The Adva-Flow icon in the Mac menu bar (top of the screen): open the window, start or
//! stop dictation, paste the last transcript, quit. Closing the window with the red
//! button only hides it; the app keeps running here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    Dictate,
    PasteLast,
    Quit,
}

#[cfg(target_os = "macos")]
mod imp {
    use super::TrayAction;
    use std::sync::mpsc::{channel, Receiver};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct Tray {
        _icon: TrayIcon,
        dictate: MenuItem,
        rx: Receiver<MenuEvent>,
        recording: bool,
    }

    /// A small waveform drawn in black; macOS tints it to match the menu bar.
    fn icon_rgba(size: u32) -> Vec<u8> {
        let mut px = vec![0u8; (size * size * 4) as usize];
        let heights = [0.34f32, 0.62, 0.9, 0.56, 0.3];
        let bar_w = size as f32 * 0.11;
        let gap = size as f32 * 0.075;
        let total = heights.len() as f32 * bar_w + (heights.len() - 1) as f32 * gap;
        let x0 = (size as f32 - total) / 2.0;
        for (i, h) in heights.iter().enumerate() {
            let bx = x0 + i as f32 * (bar_w + gap);
            let bh = size as f32 * h;
            let by = (size as f32 - bh) / 2.0;
            let r = bar_w / 2.0;
            for y in 0..size {
                for x in 0..size {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    if fx < bx || fx > bx + bar_w || fy < by || fy > by + bh {
                        continue;
                    }
                    // rounded ends
                    let cy = fy.clamp(by + r, by + bh - r);
                    let d = ((fx - (bx + r)).powi(2) + (fy - cy).powi(2)).sqrt();
                    let a = (r + 0.5 - d).clamp(0.0, 1.0);
                    let o = ((y * size + x) * 4) as usize;
                    px[o + 3] = px[o + 3].max((a * 255.0) as u8);
                }
            }
        }
        px
    }

    impl Tray {
        pub fn new(ctx: egui::Context) -> Option<Self> {
            let open = MenuItem::with_id("open", "Open Adva-Flow", true, None);
            let dictate = MenuItem::with_id("dictate", "Start dictation", true, None);
            let paste = MenuItem::with_id("paste", "Paste last transcript", true, None);
            let quit = MenuItem::with_id("quit", "Quit Adva-Flow", true, None);
            let menu = Menu::new();
            menu.append_items(&[
                &open,
                &PredefinedMenuItem::separator(),
                &dictate,
                &paste,
                &PredefinedMenuItem::separator(),
                &quit,
            ])
            .ok()?;
            let (tx, rx) = channel();
            MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
                let _ = tx.send(e);
                ctx.request_repaint();
            }));
            let icon = Icon::from_rgba(icon_rgba(44), 44, 44).ok()?;
            let tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_icon(icon)
                .with_icon_as_template(true)
                .with_tooltip("Adva-Flow")
                .build()
                .ok()?;
            Some(Self { _icon: tray, dictate, rx, recording: false })
        }

        pub fn poll(&self) -> Vec<TrayAction> {
            let mut out = Vec::new();
            while let Ok(e) = self.rx.try_recv() {
                out.push(match e.id.as_ref() {
                    "open" => TrayAction::Open,
                    "dictate" => TrayAction::Dictate,
                    "paste" => TrayAction::PasteLast,
                    "quit" => TrayAction::Quit,
                    _ => continue,
                });
            }
            out
        }

        /// Keeps the menu's dictation item in step: "Start dictation" / "Stop dictation".
        pub fn set_recording(&mut self, on: bool) {
            if on != self.recording {
                self.recording = on;
                self.dictate.set_text(if on { "Stop dictation" } else { "Start dictation" });
            }
        }
    }

    /// Shows or hides the Dock icon (hidden while the window is closed to the menu bar).
    pub fn set_dock_icon(visible: bool) {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(if visible { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory });
        if visible {
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::TrayAction;
    pub struct Tray;
    impl Tray {
        pub fn new(_ctx: egui::Context) -> Option<Self> {
            None
        }
        pub fn poll(&self) -> Vec<TrayAction> {
            Vec::new()
        }
        pub fn set_recording(&mut self, _on: bool) {}
    }
    pub fn set_dock_icon(_visible: bool) {}
}

pub use imp::{set_dock_icon, Tray};

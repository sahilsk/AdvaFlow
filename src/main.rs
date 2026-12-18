mod app;
mod audio;
mod hotkeys;
mod model;
mod platform;
mod responsible;
mod text;
mod tray;
mod ui;

fn main() -> eframe::Result<()> {
    // Must come first: makes macOS read our own speech/microphone usage notes.
    responsible::become_responsible_for_self();
    if std::env::var_os("ADVA_FLOW_DEBUG").is_some() {
        eprintln!("adva-flow pid {} self-responsible: {} typing-allowed: {}", std::process::id(), std::env::var_os("ADVA_FLOW_SELF_RESPONSIBLE").is_some(), platform::accessibility_trusted());
    }
    let args: Vec<String> = std::env::args().collect();
    let screenshot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Adva-Flow")
        .with_inner_size([1120.0, 760.0])
        .with_min_inner_size([860.0, 560.0])
        // Mac-style unified top: our solid sidebar and page run under the window
        // buttons instead of a separate grey title strip.
        .with_fullsize_content_view(true)
        .with_title_shown(false)
        .with_titlebar_shown(false)
        // Lets the floating bar's window be see-through (the GL setup follows the first window).
        .with_transparent(true);
    if screenshot.is_some() {
        // A check must never take focus away from what the person is doing.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions { viewport, persist_window: screenshot.is_none(), ..Default::default() };
    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    eframe::run_native("Adva-Flow", options, Box::new(move |cc| Ok(Box::new(app::AdvaFlow::new(cc, screenshot)))))
}

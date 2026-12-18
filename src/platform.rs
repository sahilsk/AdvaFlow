//! Mac-native helpers: Apple speech recognition (like the Vocalis project),
//! the frontmost app, pasting with the clipboard + Cmd+V, and system sounds.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechAuth {
    NotAsked,
    Denied,
    Restricted,
    Allowed,
    Unsupported,
}

impl SpeechAuth {
    pub fn label(self) -> &'static str {
        match self {
            SpeechAuth::NotAsked => "Not asked yet",
            SpeechAuth::Denied => "Turned off in System Settings",
            SpeechAuth::Restricted => "Restricted on this Mac",
            SpeechAuth::Allowed => "Allowed",
            SpeechAuth::Unsupported => "Needs macOS",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FrontApp {
    pub name: String,
    pub pid: i32,
}

/// Languages offered by Apple's recogniser on most Macs (identifier, label).
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en-US", "English (US)"),
    ("en-GB", "English (UK)"),
    ("en-IN", "English (India)"),
    ("en-AU", "English (Australia)"),
    ("es-ES", "Spanish (Spain)"),
    ("es-MX", "Spanish (Mexico)"),
    ("fr-FR", "French"),
    ("de-DE", "German"),
    ("it-IT", "Italian"),
    ("pt-BR", "Portuguese (Brazil)"),
    ("nl-NL", "Dutch"),
    ("ja-JP", "Japanese"),
    ("ko-KR", "Korean"),
    ("zh-CN", "Chinese (Mandarin)"),
    ("hi-IN", "Hindi"),
    ("ar-SA", "Arabic"),
    ("ru-RU", "Russian"),
    ("tr-TR", "Turkish"),
];

pub fn play_sound(name: &str) {
    #[cfg(target_os = "macos")]
    {
        let path = format!("/System/Library/Sounds/{name}.aiff");
        let _ = std::process::Command::new("afplay").arg(path).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = name;
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::AnyThread;
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};
    use objc2_foundation::{NSArray, NSError, NSLocale, NSOperationQueue, NSString, NSURL};
    use objc2_speech::{
        SFSpeechRecognitionResult, SFSpeechRecognitionTaskHint, SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
        SFSpeechURLRecognitionRequest,
    };
    use std::ffi::c_void;
    use std::sync::mpsc;
    use std::sync::Mutex;
    use std::time::Duration;

    fn map(s: SFSpeechRecognizerAuthorizationStatus) -> SpeechAuth {
        if s == SFSpeechRecognizerAuthorizationStatus::Authorized {
            SpeechAuth::Allowed
        } else if s == SFSpeechRecognizerAuthorizationStatus::Denied {
            SpeechAuth::Denied
        } else if s == SFSpeechRecognizerAuthorizationStatus::Restricted {
            SpeechAuth::Restricted
        } else {
            SpeechAuth::NotAsked
        }
    }

    pub fn speech_status() -> SpeechAuth {
        map(unsafe { SFSpeechRecognizer::authorizationStatus() })
    }

    /// Shows the system prompt (first time only) and waits for the answer.
    pub fn request_speech() -> SpeechAuth {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(Some(tx));
        let block = RcBlock::new(move |s: SFSpeechRecognizerAuthorizationStatus| {
            if let Some(tx) = tx.lock().unwrap().take() {
                let _ = tx.send(map(s));
            }
        });
        unsafe { SFSpeechRecognizer::requestAuthorization(&block) };
        rx.recv_timeout(Duration::from_secs(120)).unwrap_or_else(|_| speech_status())
    }

    fn recognize(path: &str, locale: &str, on_device: bool, hints: &[String]) -> Result<String, (String, bool)> {
        unsafe {
            let loc = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(locale));
            let rec = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &loc)
                .ok_or((format!("This Mac can't recognise {locale}"), false))?;
            if !rec.isAvailable() {
                return Err(("Speech recognition isn't available right now".into(), false));
            }
            let queue = NSOperationQueue::new();
            rec.setQueue(&queue);
            let url = NSURL::fileURLWithPath(&NSString::from_str(path));
            let req = SFSpeechURLRecognitionRequest::initWithURL(SFSpeechURLRecognitionRequest::alloc(), &url);
            req.setShouldReportPartialResults(false);
            req.setTaskHint(SFSpeechRecognitionTaskHint::Dictation);
            req.setAddsPunctuation(true);
            let local = on_device && rec.supportsOnDeviceRecognition();
            req.setRequiresOnDeviceRecognition(local);
            if !hints.is_empty() {
                let strs: Vec<Retained<NSString>> = hints.iter().take(100).map(|h| NSString::from_str(h)).collect();
                req.setContextualStrings(&NSArray::from_retained_slice(&strs));
            }
            let (tx, rx) = mpsc::channel::<Result<String, (String, bool)>>();
            let tx = Mutex::new(Some(tx));
            let block = RcBlock::new(move |res: *mut SFSpeechRecognitionResult, err: *mut NSError| {
                let out = if let Some(r) = res.as_ref() {
                    if !r.isFinal() {
                        return;
                    }
                    Ok(r.bestTranscription().formattedString().to_string())
                } else if let Some(e) = err.as_ref() {
                    // 1110 / 203: nothing was said
                    if e.code() == 1110 || e.code() == 203 {
                        Ok(String::new())
                    } else {
                        Err((e.localizedDescription().to_string(), true))
                    }
                } else {
                    return;
                };
                if let Some(tx) = tx.lock().unwrap().take() {
                    let _ = tx.send(out);
                }
            });
            let task = rec.recognitionTaskWithRequest_resultHandler(&req, &block);
            let out = rx
                .recv_timeout(Duration::from_secs(90))
                .unwrap_or_else(|_| Err(("Speech recognition took too long".into(), true)));
            drop(task);
            out
        }
    }

    pub fn transcribe(path: &str, locale: &str, on_device_only: bool, hints: &[String]) -> Result<String, String> {
        match recognize(path, locale, true, hints) {
            Ok(t) => Ok(t),
            Err((e, retry)) if retry && !on_device_only => recognize(path, locale, false, hints).map_err(|(e2, _)| format!("{e2} ({e})")),
            Err((e, _)) => Err(e),
        }
    }

    pub fn frontmost() -> Option<FrontApp> {
        unsafe {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            let pid = app.processIdentifier();
            let name = app.localizedName().map(|n| n.to_string()).unwrap_or_default();
            Some(FrontApp { name, pid })
        }
    }

    pub fn activate(pid: i32) {
        unsafe {
            if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
                #[allow(deprecated)]
                app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
            }
        }
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreateKeyboardEvent(source: *const c_void, keycode: u16, down: bool) -> *mut c_void;
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    }
    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn TISCopyCurrentKeyboardInputSource() -> *mut c_void;
        fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut c_void;
        fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *const c_void;
        static kTISPropertyUnicodeKeyLayoutData: *const c_void;
        fn LMGetKbdType() -> u8;
        fn UCKeyTranslate(
            layout: *const u8, code: u16, action: u16, modifiers: u32, kbd_type: u32, options: u32,
            dead_key_state: *mut u32, max_len: usize, actual_len: *mut usize, out: *mut u16,
        ) -> i32;
    }

    const SESSION_TAP: u32 = 1; // kCGSessionEventTap, as the helper posts (sub_1003a6450)
    const FLAG_COMMAND: u64 = 0x100000; // kCGEventFlagMaskCommand
    const KEY_GAP_US: u64 = 5_000; // usleep(0x1388) between key down and key up

    /// Key down, 5 ms, key up — no event source, posted to the session tap.
    pub fn key(code: u16, cmd: bool) {
        unsafe {
            for down in [true, false] {
                let ev = CGEventCreateKeyboardEvent(std::ptr::null(), code, down);
                if !ev.is_null() {
                    CGEventSetFlags(ev, if cmd { FLAG_COMMAND } else { 0 });
                    CGEventPost(SESSION_TAP, ev);
                    CFRelease(ev);
                }
                if down {
                    std::thread::sleep(Duration::from_micros(KEY_GAP_US));
                }
            }
        }
    }

    unsafe fn find_key(source: *mut c_void, want: u16) -> Option<u16> {
        if source.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let found = if data.is_null() {
            None
        } else {
            let layout = CFDataGetBytePtr(data);
            let kbd = LMGetKbdType() as u32;
            (0u16..128).find(|&code| {
                let mut dead = 0u32;
                let mut len = 0usize;
                let mut buf = [0u16; 4];
                // kUCKeyActionDisplay = 3, kUCKeyTranslateNoDeadKeysMask = 1
                let st = UCKeyTranslate(layout, code, 3, 0, kbd, 1, &mut dead, 4, &mut len, buf.as_mut_ptr());
                st == 0 && len == 1 && buf[0] == want
            })
        };
        CFRelease(source);
        found
    }

    /// Which key types "v" on the current layout, then the ASCII-capable layout,
    /// else key code 9 (sub_1003a126c / sub_1003a1ec0). Call on the main thread.
    pub fn v_key_code() -> u16 {
        unsafe {
            find_key(TISCopyCurrentKeyboardInputSource(), 'v' as u16)
                .or_else(|| find_key(TISCopyCurrentASCIICapableKeyboardLayoutInputSource(), 'v' as u16))
                .unwrap_or(9)
        }
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn CGPreflightPostEventAccess() -> bool;
        fn CGRequestPostEventAccess() -> bool;
    }

    /// The typing helper (helper/keys.c, built once and kept unchanged): macOS
    /// remembers Accessibility for one exact copy of a program, and Adva-Flow itself
    /// changes with every rebuild, so key presses go through this stable helper.
    const TYPING: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/helper/bin/adva-flow-keys"));

    pub fn typing_helper() -> Option<std::path::PathBuf> {
        let dir = crate::model::data_dir().join("bin");
        let path = dir.join("adva-flow-keys");
        let same = std::fs::read(&path).map(|b| b == TYPING).unwrap_or(false);
        if !same {
            use std::os::unix::fs::PermissionsExt;
            std::fs::create_dir_all(&dir).ok()?;
            let tmp = dir.join("adva-flow-keys.tmp");
            std::fs::write(&tmp, TYPING).ok()?;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).ok()?;
            std::fs::rename(&tmp, &path).ok()?;
        }
        Some(path)
    }

    fn run_typing(args: &[&str]) -> Option<i32> {
        crate::responsible::run_disclaimed(&typing_helper()?, args)
    }

    static TRUST: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);

    /// Whether macOS lets Adva-Flow press keys in other apps (asked of the typing
    /// helper, at most every 2 seconds).
    pub fn accessibility_trusted() -> bool {
        let mut t = TRUST.lock().unwrap();
        if let Some((at, ok)) = *t {
            if at.elapsed() < Duration::from_secs(2) {
                return ok;
            }
        }
        let ok = match run_typing(&["check"]) {
            Some(code) => code == 0,
            None => unsafe { CGPreflightPostEventAccess() || AXIsProcessTrusted() },
        };
        *t = Some((std::time::Instant::now(), ok));
        ok
    }

    /// Shows macOS's own request for "Adva-Flow Typing" and opens the Accessibility
    /// list so the switch can be turned on.
    pub fn request_typing_permission() {
        request_typing(true)
    }

    /// Asks macOS (its own dialog); with `open_settings`, also opens the Accessibility list.
    pub fn request_typing(open_settings: bool) {
        *TRUST.lock().unwrap() = None;
        let granted = match run_typing(&["request"]) {
            Some(code) => code == 0,
            None => unsafe { CGRequestPostEventAccess() },
        };
        if !granted && open_settings {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
                .spawn();
        }
    }

    /// Cmd+V (and Return) through the typing helper; in-process as a fallback.
    pub fn press_paste(v_key: u16, enter: bool) {
        let code = v_key.to_string();
        let mut args = vec!["paste", code.as_str()];
        if enter {
            // Wait before Return so the paste lands first (web editors in Chrome
            // handle a paste a moment later; an instant Return was lost).
            args.extend(["enter", "120"]);
        }
        if run_typing(&args) != Some(0) {
            key(v_key, true);
            if enter {
                std::thread::sleep(Duration::from_millis(120));
                key(super::RETURN_KEY, false);
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::{accessibility_trusted, frontmost, request_speech, request_typing_permission, speech_status, transcribe, v_key_code};

#[cfg(not(target_os = "macos"))]
mod other {
    use super::*;
    pub fn speech_status() -> SpeechAuth {
        SpeechAuth::Unsupported
    }
    pub fn request_speech() -> SpeechAuth {
        SpeechAuth::Unsupported
    }
    pub fn transcribe(_: &str, _: &str, _: bool, _: &[String]) -> Result<String, String> {
        Err("Speech recognition uses the Mac's own recogniser and needs macOS".into())
    }
    pub fn frontmost() -> Option<FrontApp> {
        None
    }
    pub fn accessibility_trusted() -> bool {
        true
    }
    pub fn request_typing_permission() {}
    pub fn v_key_code() -> u16 {
        9
    }
}

#[cfg(not(target_os = "macos"))]
pub use other::{accessibility_trusted, frontmost, request_speech, request_typing_permission, speech_status, transcribe, v_key_code};

/// The Swift helper built by build.rs (Apple's SpeechAnalyzer dictation engine).
const HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/adva-speech"));

pub fn new_engine_available() -> bool {
    !HELPER.is_empty()
}

/// Writes the helper next to the app's data (only when it changed) and returns its path.
fn helper_path() -> Option<std::path::PathBuf> {
    if HELPER.is_empty() {
        return None;
    }
    let dir = crate::model::data_dir().join("bin");
    let path = dir.join("adva-speech");
    let same = std::fs::read(&path).map(|b| b == HELPER).unwrap_or(false);
    if !same {
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join("adva-speech.tmp");
        std::fs::write(&tmp, HELPER).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).ok()?;
        }
        std::fs::rename(&tmp, &path).ok()?;
    }
    Some(path)
}

enum HelperOutcome {
    Text(String),
    Unsupported,
    Failed(String),
}

fn run_helper(path: &str, locale: &str, hints: &[String]) -> HelperOutcome {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Some(exe) = helper_path() else { return HelperOutcome::Unsupported };
    let child = Command::new(exe)
        .arg(path)
        .arg(locale)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return HelperOutcome::Failed(e.to_string()),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(hints.join("\n").as_bytes());
    }
    // The first run may download Apple's language model, so allow a few minutes.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(240);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                return HelperOutcome::Failed("Speech engine took too long".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(30)),
            Err(e) => return HelperOutcome::Failed(e.to_string()),
        }
    }
    match child.wait_with_output() {
        Ok(o) if o.status.success() => HelperOutcome::Text(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Ok(o) if o.status.code() == Some(3) => HelperOutcome::Unsupported,
        Ok(o) => HelperOutcome::Failed(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => HelperOutcome::Failed(e.to_string()),
    }
}

/// Apple's newer dictation engine first (best accuracy, on this Mac); the classic
/// recogniser when that engine is off, missing, or doesn't know the language.
/// The speech-recognition permission is only needed by the classic recogniser, so it
/// is checked (and asked for) only when that one is actually used. Returns the text
/// and the permission state it found (Allowed when the new engine did the work).
pub fn transcribe_best(path: &str, locale: &str, use_new_engine: bool, on_device_only: bool, hints: &[String]) -> (Result<String, String>, SpeechAuth) {
    if use_new_engine {
        match run_helper(path, locale, hints) {
            HelperOutcome::Text(t) => return (Ok(t), SpeechAuth::Allowed),
            HelperOutcome::Unsupported => {}
            HelperOutcome::Failed(e) => eprintln!("new speech engine failed, using classic: {e}"),
        }
    }
    let mut auth = speech_status();
    if auth == SpeechAuth::NotAsked {
        auth = request_speech();
    }
    let raw = match auth {
        SpeechAuth::Allowed => transcribe(path, locale, on_device_only, hints),
        SpeechAuth::Unsupported => Err("Speech recognition uses the Mac's own recogniser and needs macOS".into()),
        _ => Err("Allow Speech Recognition for Adva-Flow in System Settings > Privacy & Security".into()),
    };
    (raw, auth)
}

/// The Mac's language as an identifier like "en-IN".
pub fn system_locale() -> Option<String> {
    #[cfg(target_os = "macos")]
    unsafe {
        let id = objc2_foundation::NSLocale::currentLocale().localeIdentifier().to_string();
        return Some(id.split('@').next().unwrap_or(&id).replace('_', "-"));
    }
    #[allow(unreachable_code)]
    None
}

/// At start-up: if typing isn't allowed yet, show macOS's request once (no Settings window).
pub fn ask_typing_at_start() {
    #[cfg(target_os = "macos")]
    if !accessibility_trusted() {
        mac::request_typing(false);
    }
}

/// The GL setup has to allow see-through windows for the floating bar, which also
/// made the main window (and its title bar) see-through. This turns the main window
/// back into a normal solid one.
pub fn make_window_solid(frame: &eframe::Frame) {
    #[cfg(target_os = "macos")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = frame.window_handle() else { return };
        if let RawWindowHandle::AppKit(appkit) = handle.as_raw() {
            unsafe {
                let view: &objc2_app_kit::NSView = appkit.ns_view.cast::<objc2_app_kit::NSView>().as_ref();
                if let Some(window) = view.window() {
                    window.setOpaque(true);
                    window.setBackgroundColor(Some(&objc2_app_kit::NSColor::windowBackgroundColor()));
                    if std::env::var_os("ADVA_FLOW_DEBUG").is_some() {
                        eprintln!("main window opaque: {}", window.isOpaque());
                    }
                }
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = frame;
}

/// Where the typing helper lives (to show it in Finder).
pub fn typing_helper_path() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    return mac::typing_helper();
    #[allow(unreachable_code)]
    None
}

/// Wait after writing the clipboard before pressing keys (usleep(0x249f0), sub_10039fa68).
pub const PASTE_SETTLE_MS: u64 = 150;
/// The old clipboard comes back this long after pasting (sub_1003b4e2c).
pub const CLIPBOARD_RESTORE_MS: u64 = 500;
/// macOS Return key.
pub const RETURN_KEY: u16 = 36;

/// Puts text on the clipboard, brings the target app back, waits 150 ms and presses
/// Cmd+V (with the layout's V key), then Enter if asked. The old clipboard text is
/// put back 500 ms later. `v_key` comes from `v_key_code()` on the main thread.
pub fn paste_into(target: Option<&FrontApp>, text: &str, press_enter: bool, restore: bool, v_key: u16) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let old = if restore { cb.get_text().ok() } else { None };
    cb.set_text(text.to_string()).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        if let Some(t) = target {
            if frontmost().map(|f| f.pid) != Some(t.pid) {
                mac::activate(t.pid);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(PASTE_SETTLE_MS));
        mac::press_paste(v_key, press_enter);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (target, press_enter, v_key);
    if let Some(old) = old {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(CLIPBOARD_RESTORE_MS));
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_text(old);
            }
        });
    }
    Ok(())
}

pub fn copy_text(text: &str) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).map_err(|e| e.to_string())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn finds_v_key() {
        let code = super::v_key_code();
        println!("V_KEY={code}");
        assert!(code < 128);
    }
}

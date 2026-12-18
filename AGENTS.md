# AGENTS.md — how Adva-Flow works and how to extend it

Adva-Flow is a macOS voice-typing app: hold a shortcut, speak, and the words are cleaned
up and typed into whichever window is selected. It's written in Rust with eframe/egui (glow
backend), plus two tiny native helpers: Swift for speech, C for key presses. Everything runs
locally on the Mac; there are no network calls and no AI keys.

Read this before changing anything. It covers the architecture, the dictation flow, the
macOS permission pitfalls (the part most likely to break), and step-by-step recipes.

---

## 1. Quick commands

| Command | What it does |
|---|---|
| `cargo build` / `cargo run` | Debug build / run. |
| `cargo test` | Unit tests (text pipeline, press-enter, V-key lookup). Keep them green. |
| `scripts/make-dmg.sh` | Release build → `dist/Adva-Flow.app` → `dist/Adva-Flow-<version>.dmg`. `VERSION=` and `CODESIGN_IDENTITY=` are optional. |
| `./target/debug/adva-flow --screenshot out.png` | Opens without taking focus, draws ~120 frames, saves a PNG and exits. Checks use this; **keep it working**. |

Environment switches (debug and screenshot helpers; never needed by users):

| Variable | Effect |
|---|---|
| `ADVA_FLOW_DEMO=1` | Uses made-up sample data (`model::demo_store`) and never saves. Use it for screenshots, so real dictations never end up in images. |
| `ADVA_FLOW_PAGE=home\|dictionary\|snippets\|style\|settings` | Start page. |
| `ADVA_FLOW_BAR_PREVIEW=1` | With `--screenshot`: draws the floating bar's four states over coloured stripes. |
| `ADVA_FLOW_DEBUG=1` | Prints pid, whether the process is self-responsible, whether typing is allowed, and whether the main window is opaque. |

To regenerate the README screenshots:

```sh
for p in home dictionary snippets style settings; do
  ADVA_FLOW_DEMO=1 ADVA_FLOW_PAGE=$p ./target/debug/adva-flow --screenshot docs/screenshots/$p.png
done
ADVA_FLOW_DEMO=1 ADVA_FLOW_BAR_PREVIEW=1 ./target/debug/adva-flow --screenshot docs/screenshots/floating-bar.png
```

CI (`.github/workflows/macos-dmg.yml`) runs on `macos-latest`: it selects the newest Xcode,
runs `cargo test --release` and `scripts/make-dmg.sh`, and uploads the DMG as an artifact.
Pushes to `main` then replace the rolling `latest` pre-release (`Adva-Flow-latest.dmg`, made
with the `gh` CLI and `GH_TOKEN`; needs `permissions: contents: write`); `v*` tags create
or update a versioned release. `CODESIGN_IDENTITY` (a repo secret) is used
if set; signing for other Macs also needs the certificate imported into the runner keychain
and notarisation, neither of which is set up yet.

---

## 2. Files

```
src/main.rs        window options, --screenshot, calls responsible::become_responsible_for_self()
src/responsible.rs relaunch as own "responsible" process; run_disclaimed() for helpers
src/app.rs         AdvaFlow state + dictation state machine + hotkey handling + tick loop
src/ui.rs          every pixel: theme, sidebar, pages, dialogs, floating glass bar
src/text.rs        cleanup levels, styles, dictionary rules, snippets, press-enter (pure, tested)
src/model.rs       Settings / Shortcuts / HistoryEntry / Store (JSON), stats, demo data
src/platform.rs    macOS glue: speech engines, frontmost app, paste, V key, permissions, sounds
src/audio.rs       microphone capture (cpal) → normalised mono WAV
src/hotkeys.rs     global shortcuts (global-hotkey crate) → Action
src/tray.rs        menu-bar icon (tray-icon/muda): Open / Start-Stop dictation / Paste last / Quit
helper/speech.swift      Apple SpeechAnalyzer + DictationTranscriber, built by build.rs
helper/keys.c          the only code that presses keys (check / request / paste / key)
helper/bin/adva-flow-keys  PREBUILT typing helper, committed; do not rebuild casually (see §5)
helper/keys-Info.plist     embedded into the typing helper
Info.plist               embedded into the main binary (usage descriptions)
packaging/Info.plist     the .app bundle's Info.plist (__VERSION__ is filled in by make-dmg.sh)
build.rs                 embeds Info.plist, builds the Swift helper, builds the typing helper if missing
MECHANICS.md / mechanics.json  rules and timings and where each came from; keep in sync
docs/screenshots/        README images (made with ADVA_FLOW_DEMO=1)
```

---

## 3. The dictation flow (src/app.rs)

```
hotkey / bar click / "Try dictation"
   │ start(hands_free, from_hub)         Recorder::start(), plays "Tink", registers Esc
   ▼
Phase::Recording(Session { rec, hands_free, target, released_early, warned, stop_at })
   │ finish()   sets stop_at = now + TAIL (300 ms) and plays "Pop"
   │ tick()     when stop_at has passed → finish_now()
   ▼
finish_now()  rec.finish() writes last-dictation.wav, then a worker thread runs
              platform::transcribe_best(...)  →  WorkDone { raw, seconds, target, auth }
   ▼
Phase::Working   (spinner, pulsing dots on the bar)
   ▼
on_work_done()   the text pipeline (in order):
   apply_cleanup(level) → apply_dictionary → apply_style(style for the app's group)
   → apply_snippets → Enter, by `Settings::enter_mode()`: Off / WhenSaid (`press_enter`
     strips a trailing "press enter" and returns true) / Always (strip it, always true).
     The old `press_enter_command: true` carries over as Always.
   then a HistoryEntry is saved, and the text is either
   • pasted into the window selected *now* (platform::paste_into, on a thread), or
   • appended to the "Try it here" box when the dictation started from the hub (target None).
```

Timing rules (from the original app; see MECHANICS.md):
- `DEBOUNCE` = 500 ms. Push to talk released before 500 ms → wait 500 ms for a second press.
  A second press locks into hands-free; otherwise `dismiss_tap()` drops the recording and
  shows a hint.
- Hands-free pressed again within 500 ms of starting → dismissed; later → `finish()`.
- `WARNING_SECONDS` = 19 min (toast) and `MAX_SECONDS` = 20 min (forced `finish_now`).
- Pressing while `Phase::Working` → `busy_note()`, at most once per 500 ms.

Choosing where to paste (`on_work_done`): the frontmost app at paste time, unless it is
Adva-Flow itself or a system pop-up (`is_system_popup`). In that case the text goes to
`last_other_app`, which `tick()` updates every 400 ms. `paste_into` only activates an app
when it's given one.

`tick()` runs every frame: it drains the hotkey and worker channels, updates the level meter,
applies the tail, debounce and limit timers, clears toasts, and saves the store when it's
`dirty` (`save()` only sets the flag; never save in screenshot or demo mode).

Repaints: the app idles at about 2 fps (`request_repaint_after(500 ms)`) and speeds up while
recording or working. Hotkey events call `ctx.request_repaint()` from the global-hotkey
handler.

---

## 4. Speech (src/platform.rs, helper/speech.swift)

`transcribe_best(path, locale, use_new_engine, on_device_only, hints) -> (Result, SpeechAuth)`:
1. New engine (if `Settings::new_engine` is on and the helper was built): writes the
   embedded `adva-speech` to `~/Library/Application Support/Adva-Flow/bin/` (only when the
   bytes changed) and runs `adva-speech <wav> <locale>` with hint phrases on stdin, one per
   line. Exit 0 = text on stdout, 3 = language unsupported (fall back), other = error (fall
   back). The first run may download Apple's model, so the timeout is 240 s.
2. Classic `SFSpeechRecognizer` (URL request, `addsPunctuation`, `contextualStrings`):
   asks for the Speech Recognition permission only here, tries on-device first, then the
   server unless `on_device_only`.

Hints = dictionary words + snippet cues + ("press enter", "hit enter", "press return") when
the Enter mode isn't Off. Without that hint Apple hears "press enter" as "present".

Audio: the microphone's own sample rate (not 16 kHz; downsampling here hurt accuracy),
mono, DC offset removed, quiet recordings boosted up to 8× (`audio::normalize`).

Languages: `platform::LANGUAGES`. On first run the Mac's locale is used if it's in the list
(`system_locale`).

---

## 5. macOS permissions: read before touching main.rs, platform.rs or helper/

These have each caused a real failure. Keep the fixes:

1. **Responsible process.** macOS checks the Info.plist of the *responsible* process,
   usually whoever launched us. Without a fix, `requestAuthorization` aborts the app with a
   TCC crash. `responsible::become_responsible_for_self()` (first line of `main`) re-spawns
   the binary with `responsibility_spawnattrs_setdisclaim`; the parent just waits and
   forwards signals. The main binary embeds `Info.plist` through `build.rs` (`-sectcreate
   __TEXT __info_plist`).
2. **Permissions are tied to exact bytes.** Ad-hoc signed binaries are identified by their
   cdhash, so every rebuild of `adva-flow` loses Accessibility. That's why **key presses go
   through `helper/bin/adva-flow-keys`**: a prebuilt, committed C binary that is copied
   unchanged to Application Support and run with `run_disclaimed`, so macOS checks *its*
   permission, which survives app rebuilds. Do not edit or rebuild it unless behaviour must
   change. If you must: change `helper/keys.c`, delete `helper/bin/adva-flow-keys`, run
   `cargo build` (build.rs recreates it), commit it, and tell users they have to turn on
   "adva-flow-keys" again.
   Its commands: `check` (exit 0 = allowed), `request` (macOS dialog),
   `paste <vkey> [enter [ms]]` (Cmd+V, 5 ms key down/up, session tap; then, after `ms`
   (the app passes 120), Return: an instant Return was lost in Chrome web editors),
   `key <code> [cmd]` (any single key). It replaced the earlier `adva-flow-typing`; the new
   name made macOS list it as a fresh entry instead of an old switch that looked on but
   was stale.
3. **Transparency.** The GL config follows the root viewport, so `main.rs` sets
   `with_transparent(true)` for the floating bar's sake. `platform::make_window_solid` then
   makes the main NSWindow opaque again. The main window uses a full-size content view with
   a hidden title, so the sidebar leaves 26 px at the top for the window buttons.
4. **Esc** is registered only while recording (`Hotkeys::set_cancel`), so other apps keep it.
5. **Fn can't be a global hotkey** with global-hotkey (Carbon); shortcuts need a modifier
   plus a key.

Paste timings (from the original's helper): 150 ms after writing the clipboard, Cmd+V with
the V key found in the current keyboard layout (`v_key_code`, which must run on the main
thread), and the old clipboard restored 500 ms later.

### Menu bar and closing the window
- `tray::Tray::new` (not in screenshot mode) builds the menu-bar icon: a template image
  drawn in code, so macOS tints it. Menu clicks arrive through `MenuEvent::set_event_handler`
  into a channel, and `AdvaFlow::handle_tray` (every frame) acts on them.
- With `Settings::close_to_menu_bar` (default on), the red button's close request is
  cancelled (`ViewportCommand::CancelClose`) and `hide_to_menu_bar` hides the window and
  the Dock icon (`tray::set_dock_icon(false)` → activation policy Accessory). "Open
  Adva-Flow" calls `show_window`. "Quit" sets `quitting` and sends `ViewportCommand::Close`.
- eframe keeps calling `update` while the root window is hidden (tested), so hotkeys, the
  floating bar and dictation keep working with the window closed.

---

## 6. Data model (src/model.rs)

`Store { settings, history, dictionary, snippets, next_id }` is saved as pretty JSON to
`data_dir()/store.json` (written to a temp file, then renamed). `Settings` and `Store` use
`#[serde(default)]`, so **a new field just needs a value in `Default`**: old files keep
loading. Enum keys (`AppGroup`) serialise as strings.

Stats (`stats()`): WPM is computed over the newest 100 entries with words > 0 and duration
< 400 s; streak is consecutive days ending today or yesterday; `times_faster = wpm / 50`.

---

## 7. UI conventions (src/ui.rs)

- Pages are `impl AdvaFlow` methods: `home`, `dictionary`, `snippets`, `style_page`,
  `settings`. Transient UI state (search boxes, edit drafts, dialogs) lives in
  `UiState` (`self.ui`).
- Helpers: `card(ui, |ui| ...)` (white rounded card), `primary(ui, label)` (accent
  button), `page_title(ui, title, subtitle)`, `pal(ui)` (palette for light or dark).
  Colours: `ACCENT`, `ACCENT_SOFT`, `INK`, `MUTED`, `RED`. `apply_theme` sets visuals.
- Dialogs: `egui::Modal`; delete confirmations go through `Confirm` and `confirm_dialog`.
- Toasts: `self.notify(text, is_error)`; they disappear after 4 s.
- **Fonts**: egui's default fonts lack some symbols. "→", "⌃⌥⇧⌘" and "⋯" render as boxes;
  use ">", "»", "•••" or plain words. Check every new symbol in a screenshot.
- Floating bar: `draw_flow_bar` makes the always-on-top, transparent, non-activating
  viewport; `paint_bar(ui, ctx, &BarState, &mut act)` paints it (shared with
  `bar_preview`). Animation and widget ids are salted with `ui.id()`.
  Moving: the pill senses click-and-drag; `drag_started` sends `ViewportCommand::StartDrag`
  (the OS moves the window). After a drag (`UiState::bar_moved`), the window's
  `outer_rect` is saved to `Settings::bar_pos` and used, clamped to the screen, as the
  builder position next time. `None` = bottom centre ("Put it back at the bottom" in
  Settings).

---

## 8. Recipes

### Add a setting
1. `model.rs`: add the field to `Settings` and a value in `Default for Settings`.
2. `ui.rs::settings`: add a control in the right `card`; call `self.save()` when it changes.
3. Use it where needed, for example in `on_work_done` or `finish_now`. Add it to
   MECHANICS.md if it changes behaviour.

### Add a page
1. `app.rs`: add a variant to `Page` (and to `ADVA_FLOW_PAGE` parsing in `new`).
2. `ui.rs`: add `(Page::X, icon, "Label")` to the `items` list in `sidebar`, a match arm in
   `draw`, and `fn x_page(&mut self, ui: &mut Ui)` starting with `page_title`.
3. Take a screenshot with `ADVA_FLOW_DEMO=1 ADVA_FLOW_PAGE=x`.

### Add a global shortcut action
1. `hotkeys.rs`: add a variant to `Action`, then a tuple in `Hotkeys::bind`.
2. `model.rs`: add a `Shortcut` to `Shortcuts` (and both defaults, Mac and other).
3. `app.rs::on_hotkey`: handle `(Action::X, true)` (and `false` for key-up if needed).
4. `ui.rs::settings`: add `self.shortcut_row(ui, idx, title, desc)` and extend the `idx`
   matches in `shortcut_row`.

### Add a voice command or text rule
- Put pure string logic in `text.rs` with a unit test, and call it in the pipeline in
  `on_work_done` (mind the order: cleanup → dictionary → style → snippets → press-enter).
- If the engine mishears the phrase, add it to the hints in `finish_now`. Test with
  `say -o t.aiff "..." && afconvert -f WAVE -d LEI16@48000 t.aiff t.wav`, then
  `adva-speech t.wav en-US`.
- New keys to press: extend `helper/keys.c` (§5.2 applies) or, better, only chain
  existing helper commands.

### Add a language
Add `("xx-YY", "Label")` to `platform::LANGUAGES`. The new engine reports unsupported
languages (exit code 3) and the app falls back to the classic one automatically.

### Change cleanup levels
`text.rs::apply_cleanup` and its helper functions. Every level must keep the person's
meaning, `Cleanup::None` must only tidy spaces and voice line breaks, and the Style page
shows each level's live output on a sample sentence.

### Release
Bump `version` in `Cargo.toml`, commit, `git tag vX.Y.Z && git push --tags`. CI attaches
the DMG to the release.

---

## 9. Rules
- Speech stays on the Mac (Apple's engines). No cloud AI services or keys.
- Never press keys from the main binary while the typing helper is available.
- The main window stays solid; only the floating bar is transparent.
- Don't commit `shots/`, `dist/` or `target/`. Screenshots in `docs/` must come from
  `ADVA_FLOW_DEMO=1`.
- Keep `--screenshot` working and `cargo test` green; don't add dev servers or watchers.
- Write short, plain user-facing text; the app is for people who don't code.

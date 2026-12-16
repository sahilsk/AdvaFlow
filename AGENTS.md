# AGENTS.md — working on Adva-Flow

Adva-Flow is a macOS voice-typing app: hold a shortcut, speak, and the words are
cleaned up and typed into whichever window is selected. Rust + eframe/egui, with two
small native helpers.

## Build, run, test
- `cargo build` / `cargo run` — debug build and run.
- `cargo test` — unit tests (text pipeline, V-key lookup).
- `scripts/make-dmg.sh` — release build → `dist/Adva-Flow.app` → `dist/Adva-Flow-<version>.dmg`.
- `adva-flow --screenshot out.png` — starts without taking focus, draws ~120 frames,
  saves a PNG and exits (used by checks). `ADVA_FLOW_PAGE=style|settings|...` picks the
  start page; `ADVA_FLOW_BAR_PREVIEW=1` (with `--screenshot`) draws the floating bar's
  states; `ADVA_FLOW_DEBUG=1` prints permission state.
- CI: `.github/workflows/macos-dmg.yml` builds the DMG on every push/PR (artifact) and
  attaches it to the GitHub release for `v*` tags. Set the `CODESIGN_IDENTITY` secret
  (and import the certificate into the runner keychain) to sign for other Macs;
  otherwise the app is ad-hoc signed.

## Layout
- `src/main.rs` — window setup, `--screenshot` option.
- `src/responsible.rs` — relaunches the app as its own "responsible" process so macOS
  reads Adva-Flow's privacy notes (without it, speech recognition crashes the app when
  started from a terminal or another app); also `run_disclaimed` for helpers.
- `src/app.rs` — state machine: record → transcribe → clean up → paste. Hotkey rules
  (500 ms tap/double-press, 19/20 min limits, 300 ms tail after release).
- `src/text.rs` — cleanup levels, styles, dictionary, snippets, "press enter".
- `src/platform.rs` — Mac glue: speech engines, frontmost app, clipboard, paste, V-key
  lookup, permissions, sounds.
- `src/audio.rs` — microphone capture (cpal) → WAV.
- `src/hotkeys.rs` — global shortcuts (global-hotkey crate).
- `src/ui.rs` — all drawing: sidebar, pages, glass floating bar.
- `src/model.rs` — settings/history/dictionary/snippets stored as JSON in
  `~/Library/Application Support/Adva-Flow/store.json`.
- `helper/speech.swift` — built by `build.rs` into the binary; runs Apple's
  SpeechAnalyzer + DictationTranscriber (macOS 26+). Falls back to SFSpeechRecognizer.
- `helper/typing.c` + `helper/bin/adva-flow-typing` — the only code that presses keys.
  **The prebuilt binary is committed on purpose and must not change**: macOS ties the
  Accessibility permission to its exact bytes, so rebuilding it makes every user
  re-grant permission. Only rebuild it (delete the file; `build.rs` recreates it) if the
  helper's behaviour must change.
- `MECHANICS.md` / `mechanics.json` — rules and values taken from the original app,
  with where each came from; keep them in sync with the code.

## Rules of thumb
- Speech stays on the Mac (Apple's own engines); no cloud AI keys.
- Never press keys from the main binary when the helper is available.
- The main window is solid; only the floating bar is transparent (`make_window_solid`).
- Don't commit `shots/` (they can contain the user's dictations) or `target/`.

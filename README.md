# Adva-Flow

**Voice typing for the Mac.** Hold a shortcut, speak, let go — your words are cleaned up
and typed into whichever window is selected. Speech recognition runs on your Mac with
Apple's own dictation engine: no accounts, no cloud keys.

![Home](docs/screenshots/home.png)

## Features

- **Dictate anywhere** — *push to talk* (hold `Ctrl + Option + Space`) or *hands-free*
  (`Ctrl + Option + Shift + Space` to start, again to stop). A quick double-press of push to
  talk also locks into hands-free; `Esc` cancels.
- **Types into the selected window** — pasted with `Cmd + V`; your clipboard is put back
  half a second later.
- **Accurate, private speech** — Apple's SpeechAnalyzer / DictationTranscriber (macOS 26+)
  with automatic punctuation, falling back to the classic `SFSpeechRecognizer`.
- **Auto cleanup** — None / Light / Medium / High: removes "um"/"uh", repeated words and
  spoken corrections ("at 3, no wait, 4" → "at 4"), fixes capitals and full stops.
- **Styles per kind of app** — Formal, Casual, very casual or Excited for personal
  messages, work chat, email and everything else.
- **Dictionary** — names and terms to get right, and "misspelling → correct" fixes. They're
  also given to the speech engine as hints.
- **Snippets** — say a short cue ("my calendar link") and the full text is typed.
- **"Press enter" command** — end with "press enter" to send a chat message.
- **History & stats** — today's and earlier dictations (copy, undo cleanup, delete), total
  words, words per minute, streak, and how much faster than typing.
- **Floating glass bar** — a slim pill that shows live voice bars while you talk; drag it
  anywhere.
- **Lives in the menu bar** — closing the window keeps Adva-Flow running; its icon at the
  top of the screen opens the window, starts or stops dictation, pastes the last
  transcript, or quits.

| Style | Dictionary | Snippets |
|---|---|---|
| ![Style](docs/screenshots/style.png) | ![Dictionary](docs/screenshots/dictionary.png) | ![Snippets](docs/screenshots/snippets.png) |

| Settings | Floating bar (idle, listening, hands-free, working) |
|---|---|
| ![Settings](docs/screenshots/settings.png) | ![Floating bar](docs/screenshots/floating-bar.png) |

## Install

Download **[Adva-Flow-latest.dmg](https://github.com/sahilsk/AdvaFlow/releases/download/latest/Adva-Flow-latest.dmg)**
(rebuilt on every change to `main`), or a versioned DMG from the
[Releases](https://github.com/sahilsk/AdvaFlow/releases) page. Open it and drag **Adva-Flow**
to Applications.

The app isn't signed with an Apple Developer ID yet, so the first time, right-click it and
choose **Open**.

### Permissions (one time)

| Permission | Why | Where |
|---|---|---|
| Microphone | to hear you | asked the first time you dictate |
| Accessibility for **adva-flow-keys** | to press `Cmd + V` / Enter in other apps | System Settings > Privacy & Security > Accessibility |
| Speech Recognition | only for the classic backup engine | asked when needed |

Until typing is allowed, Adva-Flow copies the text and asks you to press `Cmd + V`.

## Build from source

Requirements: macOS 13+ (macOS 26+ for the new speech engine), Rust (stable) and Xcode or
the Command Line Tools (for `swiftc`/`clang`).

```sh
cargo run                 # debug build and run
cargo test                # unit tests
scripts/make-dmg.sh       # dist/Adva-Flow.app and dist/Adva-Flow-<version>.dmg
```

Set `CODESIGN_IDENTITY="Developer ID Application: …"` before `make-dmg.sh` to sign for
distribution.

### CI

`.github/workflows/macos-dmg.yml` builds and tests on every push and pull request and
uploads the DMG as a run artifact. Every push to `main` also replaces the **Latest build**
pre-release (tag `latest`, file `Adva-Flow-latest.dmg`). Push a tag like `v0.2.0` to publish a
versioned release with `Adva-Flow-0.2.0.dmg`.

## Where things are stored

`~/Library/Application Support/Adva-Flow/` — `store.json` (settings, history, dictionary,
snippets), `last-dictation.wav`, and `bin/` (the speech and typing helpers). Nothing is sent
anywhere.

## Contributing

See [AGENTS.md](AGENTS.md) for the architecture, how each part works and step-by-step
recipes for extending the app. [MECHANICS.md](MECHANICS.md) lists the timing rules and
values the app follows.

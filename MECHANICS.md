# Adva-Flow — mechanics sheet

Source studied: Wispr Flow 1.6.1850 (Electron). Bundles read: `.webpack/main/index.js`
(main process, sha256 ec1926a2…) and `.webpack/renderer/hub/index.js` (hub window, sha256 c8db0a15…).
The app is JavaScript, so "function addresses" below are file offsets / module ids in those bundles.
Speech-to-text and AI cleanup in the original run on the vendor's servers (not in the app);
at the person's request Adva-Flow uses the Mac's own speech recogniser (SFSpeechRecognizer,
on-device first, like their Vocalis project) and rule-based cleanup instead.

## Programs decompiled
- `Contents/MacOS/Wispr Flow` (sha256 3e6fcc19…, 52 KB): only an Electron launcher. `entry`
  0x100000460 → `sub_1000004c0` reopens closed stdin/stdout/stderr on /dev/null, then calls
  `ElectronMain`. No dictation logic lives here.
- `Resources/swift-helper-app-dist/Wispr Flow Companion.app/Contents/MacOS/Wispr Flow`
  (sha256 7f4becb2…, Swift helper): pasting, key simulation, clipboard restore, Fn/Globe key.
- Hotkey state, cleanup, stats and limits are in the Electron main bundle (`main/index.js`).

## Pasting (Swift helper)
| Rule | Value | Where |
|---|---|---|
| Wait after writing the clipboard before pressing keys | 150 ms (`usleep(0x249f0)`) | `sub_10039fa68` @0x1003a04c8 |
| Cmd+V event | `CGEventCreateKeyboardEvent(NULL source, vKey, down/up)`, flags `0x100000` (Command) | `sub_1003a6450` |
| Where events go | `CGEventPost(1)` = session event tap | `sub_1003a6450`, `sub_1000afca8` |
| Key down → key up gap | 5 ms (`usleep(0x1388)`) | `sub_1003a6450` @0x1003a65a8 |
| Which key is "V" | look up the key that types `v` in the current keyboard layout (`TISCopyCurrentKeyboardInputSource` + key layout data), then the ASCII-capable layout, else key code 9 | `sub_1003a126c`, `sub_1003a1ec0`, `sub_1003a1a70` |
| Restore the old clipboard | 500 ms after paste, once (skipped if already scheduled or not restorable) | `sub_1003b4e2c` ("Scheduling clipboard restoration in 500ms", `fmov d0,#0.5`) |
| Press Enter after paste | `SimulateKeyPress` right after the paste succeeds, same 5 ms down/up | `sub_1000afca8` @0x1000b05e8; main `le()` |
| Special markers | `{{TAB}}` presses Tab (key 48, flags 0); `{{BREAK}}` splits messages (not built) | `sub_10039fa68` @0x1003a04b0 |

Adva-Flow implements every row above except the markers, and (its own addition) first brings
back the app you were in if Adva-Flow's bar took focus.

## Hold, tap and length rules (main/index.js, dictation constants module: `B=500, q=6e4, F=19*q, W=20*q`)
- `DICTATION_DEBOUNCE_DELAY` = **500 ms**. Push to talk let go sooner than that: the
  dictation waits 500 ms for a second press ("PTT stopping after timeout waiting for double
  press" → dismissed as `debounce_ptt`, with a "hold the key" hint). A second press in that
  window locks it into hands-free (derived: the Fn double-tap key `doubleFn` maps to hands-free).
- Hands-free pressed again within 500 ms of starting → dismissed ("POPO dismiss on quick double
  press"); later → stops and pastes (`re_press`).
- Pressing while the last dictation is still processing → ignored with a "still processing"
  note, at most once per 500 ms.
- `DICTATION_DURATION_WARNING_TIMEOUT` = **19 min** ("Dictation will stop after one more
  minute"); `DICTATION_DURATION_TIMEOUT` = **20 min** (forced stop, then pasted).
- Audio sample rate 16 kHz in the original (`O=16e3`, same module). Adva-Flow keeps the
  microphone's own rate (cleaner for Apple's engines), removes DC offset, lifts quiet
  recordings up to 8x, and keeps listening 300 ms after you let go (estimated).

## Speech engine (person's choice: Mac native)
Apple's SpeechAnalyzer + DictationTranscriber (`longDictation` preset, punctuation, on-device,
Dictionary words and snippet cues as contextual strings) via the small Swift helper in
`helper/speech.swift`; falls back to the classic SFSpeechRecognizer (what Vocalis uses).

## Shortcuts (main/index.js @0x2f6e82, enum `ptt/popo/lens/paste_last_text/...`)
| Action | Original macOS | Original Windows | Adva-Flow default |
|---|---|---|---|
| Push to talk (hold) | Fn | Ctrl+Space | Ctrl+Option+Space (Fn can't be registered as a global hotkey) |
| Hands-free (press to start / stop) | Fn+Space | Ctrl+Shift+Space | Ctrl+Option+Shift+Space |
| Command mode | Fn+Ctrl | Ctrl+Win+Space | not built (needs an AI model) |
| Paste last transcript | Cmd+Ctrl+V | Shift+Alt+Z | Cmd+Ctrl+V |
| Copy last transcript | Cmd+Ctrl+C | Shift+Alt+X | Cmd+Ctrl+C |
| Cancel | Esc (only while dictating) | Esc | Esc, registered only while dictating |

While dictating, releasing push-to-talk finishes unless the session was locked into
hands-free (`isLocked ? Popo : Ptt`, same module). The bar shows Cancel and "Finish and paste".

## Stats (main/index.js @0x54149d, `calculateWpm`)
- WPM = round(total words / (total seconds / 60)) over the newest **100** dictations with
  words > 0 and duration < **400 s** (`badDurationThreshold=400`).
- "x faster than typing" (hub `$6`): multiplier = round(wpm / **50** × 10) / 10.
- Totals: total words, words today, words this week, day streak, apps used.

## "Press enter" voice command (main, regex `Sn`)
`/([.!?;])?[\s]*\bpress enter\s*([.!?,;:-]*)\s*$/i` — when a dictation ends with "press enter",
the phrase is removed (keeping a sentence-ending mark) and Enter is pressed after pasting.
Off by default (`pressEnterCommandEnabled:false`).

## Dictionary & snippets (main, `In`/`Nn`)
- Dictionary entry = a word (vocabulary hint) or a misspelling → correct spelling rule.
  Words are given to the recogniser as contextual strings; rules replace whole words, case-insensitive.
- Snippet = trigger phrase → expansion. Matched as a whole-word phrase, case-insensitive, spaces
  flexible; a dictation that is just the trigger (ignoring trailing . ! ?) becomes the expansion.

## Cleanup levels (hub strings `hub_cleanup_level_*`; default `Light`, main module 58616)
None — exactly what you said · Light — filler words and grammar · Medium — clarity and
conciseness · High — rewrites for brevity. Adva-Flow implements these with local rules
(estimated: the original uses a server model).

## Styles per app group (main module 29264; default `formal` everywhere)
Groups: Work messages [Slack, Microsoft Teams], Email [Gmail, Microsoft Outlook, Superhuman],
Personal messages [Messages, WhatsApp, WeChat, Messenger], Other.
Styles: Formal. (caps + punctuation) · Casual (caps + less punctuation) ·
very casual (no caps + less punctuation) · Excited! (more exclamations).
The frontmost app picks the group.

## Data
History of dictations (raw and cleaned text, app, duration, words) kept on this computer;
"Undo AI edit" shows/pastes the raw text. Settings: microphone, language, sounds, flow bar,
press-enter command, history on/off, delete history.

## Estimated (looked for, not found in the app)
- Snippet expansion limit: 4000 characters (the hub only says "too long").
- Cleanup level rules (the original sends text to its servers; Adva-Flow uses local rules).

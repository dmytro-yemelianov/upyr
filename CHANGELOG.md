# Changelog

Notable user-visible changes to Upyr are recorded here. The project follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html); compatibility may
change between minor releases while the version is below 1.0.

## [Unreleased]

### Fixed

- macOS: when a terminal correction is dropped after the layout has already
  switched, the previous layout returns, so the next word is not typed in the
  wrong one.
- macOS: a keyboard layout added or removed in System Settings applies to
  corrections without restarting Upyr.
- Saving settings keeps a symlinked `config.toml` and updates the file it points
  to.
- macOS: an interrupted write no longer leaves a broken login item.

### Planned

- Notarized Developer ID distribution for macOS.
- Broader Windows and Linux desktop validation.
- Browser adapter and npm delivery for `upyr-wasm`.

## [0.7.2] - 2026-12-23

Correction on Enter in macOS terminals, and Linux packages without Wayland code.

### Added

- `nj` becomes `то` in terminals, as it does in other apps.
- macOS: Enter in a terminal corrects the word before it, as in other apps
  (`nfr` → `так`). Lines that run a known command are left alone.

### Changed

- Linux packages no longer contain unused Wayland code, including an
  LGPL-licensed KDE protocol. Upyr continues to use X11 on Linux.

## [0.7.1] - 2026-12-23

Linux packages that start on current Debian and Ubuntu releases.

### Added

- Packages include `THIRD_PARTY_LICENSES.md`, the licenses of the Rust libraries
  in Upyr.

### Changed

- `SHA256SUMS.txt` is signed with a Sigstore bundle,
  `SHA256SUMS.txt.sigstore.json`, in place of the `.sig` and `.pem` files.

### Fixed

- The Linux packages start on Ubuntu 24.04 and Debian 13. Those of 0.6.0 and
  0.7.0 needed glibc 2.43, and the DEB did not name every library it uses.

## [0.7.0] - 2026-12-22

Short words are corrected by default, safer correction in terminals, layout
rules for macOS applications, and working correction in Windows 11 Notepad.

### Added

- macOS application layout rules: choose English or Ukrainian when a specific
  app becomes active. Native/pixel settings include an Applications page and
  a Raycast → English preset. Manual changes remain possible until the next
  activation; global Pause suspends these rules.

- Settings → About: **Check for updates**, in Ukrainian and English, checks
  published GitHub releases only after a click. It compares semantic versions
  with packages for the current platform, labels previews and links to the
  release. No scheduled checks, automatic downloads or installation.

### Privacy

- The manual update check is the only desktop HTTP client: a bounded HTTPS GET
  for public Upyr release metadata. No typed text, clipboard data, configuration,
  account token or device identifier is sent. Text processing and WASM remain
  offline. The privacy guard permits this client only in its settings module.

### Changed

- Automatic correction now handles lone words of two and three letters:
  `yt ` becomes `не `, `ещ ` becomes `to `. The default **Minimum word length**
  drops from 4 to 2, and a stored value of 4 is migrated to 2 because it was
  the previous default; any other stored value is kept. Choose 4 in Settings to
  restore the earlier behaviour.
- Short forms that are plausible exactly as typed are left alone unless the
  next word confirms a correction: tokens such as `db`, `vb`, `ps` and `шт`,
  code punctuation (`]]`, `};`, `f;`), shell flags (`-lt`) and short
  all-capitals abbreviations (`ШІ`).
- Short words are decided by the built-in word lists only. The language model
  no longer corrects a single word shorter than four letters at any minimum or
  sensitivity. With a minimum of 2 or 3 it used to, most broadly with
  Aggressive sensitivity, where tokens such as `pdf` were rewritten.
- In terminals and before Enter, words outside the built-in short-word list
  need four letters whatever the minimum. With an explicit minimum of 2 or 3
  they used to follow that minimum.
- `oj,` is read as `щоб`, not `що,`: a known whole word keeps its final
  punctuation-key letter.

### Fixed

- After a correction in the middle of a word, the rest of that word is no
  longer judged as a separate word.

- Windows: automatic correction works in Windows 11 Notepad. The key listener
  no longer attaches to the foreground window's input queue, which made
  Notepad ignore the Ctrl+C a correction uses to read the word; every
  correction there failed or left the caret displaced. Keys typed while a
  correction edits the text are now held and replayed after the corrected
  word, so fast typing no longer lands inside the edit.

- In terminal-typing apps, and before Enter in every app, a listed short word
  is corrected with closing punctuation too: `nfr?` becomes `так,`, as `nfr`
  already became `так`. This covers keys that are punctuation on both layouts,
  except `/`, `$`, `&` and `^` on the English layout, which belong to paths and
  commands (`wt/`, `nb$`). Forms that are plausible as typed (`nb!`, `шт,`) and
  words outside the list are left alone.

- In terminal-typing apps short words typed on the English layout are left
  alone on a line that runs a known command: `rm -rf yt` and `cd wt` no longer
  become `rm -rf не` and `cd це`. `nfr` at the start of a line and in prose is
  still corrected.

- macOS application rules no longer miss a panel that opens while
  Accessibility cannot yet say who holds keyboard focus, as happened with
  Raycast after Command+Space, also when the app underneath has a rule of its
  own. Focus is read again 60, 180 and 420 ms after the notification.

- Linux/X11: the clipboard is no longer empty after a conversion when no
  clipboard manager is running.

- Windows and Linux: if another app changes the clipboard during an automatic
  correction, the word is no longer left selected for the next key to replace.

- Windows: launch at login no longer flashes a console window. It always starts
  the background program, and Settings shows an entry that starts another copy
  of Upyr as outdated instead of enabled.

- Linux: Upyr and its Settings window are single per user, not per machine, and
  typing while Settings is open no longer uses up file descriptors.

- macOS application rules also follow keyboard focus in nonactivating panels.
  `upyr doctor` reports Secure Input separately from Accessibility permission.

- Windows settings use Direct3D 12 with WARP software rendering available,
  removing the dependency on an OpenGL driver in RDP sessions. Failed startup
  shows a native error dialog, and terminal launches retain diagnostic output.
  Windows package CI also opens and closes both settings interfaces.

## [0.6.0] - 2026-11-13

Mid-word and short-context correction, a faster bounded engine, complete pixel
settings in Ukrainian, and reproducible engineering self-audit reports.

### Security

- Replace the yanked `async-executor` 1.14.0 with 1.14.1.

- Update `rustix` 1.1.4 to 1.1.6 for
  [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html),
  fixing zero-length extended-attribute buffer handling in the dependency.

### Added

- Reproducible self-audit: per-crate coverage, RustSec warnings, dependency
  license/source policy, code checks, engine memory budgets and observed latency,
  with commit-bound evidence and a compact README status badge.
- Ukrainian is the default settings language; English remains selectable. The
  pixel, native and terminal editors share the language preference.
- A shorter bilingual website and README, with the full reference kept separately.

- Complete pixel settings: all seven pages and shared search, physical shortcut
  recording, macOS Globe/terminal/Undo controls, flag gallery, sound previews,
  headphone ceiling and startup actions. Edits share the existing draft and
  merge/save host; failed startup changes stay pending for retry.

- The tray's Settings action opens the pixel-style editor. Repeated activation
  restores its window; Native interface opens the alternative editor after guarding
  unsaved changes.

- `upyr settings --pixel` opens the complete GUI; `--tui` opens a local editor
  for Correction and Exceptions, sharing a staged draft, validation and concurrent-config merge
  with the existing Save flow. Invalid edits remain visible; failed saves keep
  them, and closing or reloading a dirty editor requires explicit discard.
  The GUI uses scalable retro styling with Unicode fields and semantic labels;
  the local TUI accepts line commands without SSH or raw keyboard mode.

- Settings: the Correction tab explains switching during a word and short-word
  context. Search understands queries such as `mid word`, `short context` and
  `контекст`; native macOS and egui share the navigation and descriptions.

- Bounded short-word context correction: `nj vb` → `то ми` and `Ш have` →
  `I have` use a static adjacent-word index. Pending short words can survive a
  layout change between words; early correction waits for the next boundary.
  Terminal edits and undo support this exact conversion of up to three words.
- Protect short Latin identifiers such as `VB` and the English word `vs` from
  statistical correction; previous-token exceptions and Keep rules also stop
  the ordinary context rewrite.

- Automatic correction can switch layouts during a word once at least four
  letters give a clear wrong-layout signal (`сщте` → `cont`, `ghbd` → `прив`).
  It preserves case, honors exceptions and keep rules, and supports opt-in
  terminal correction. Ambiguous prefixes wait for the normal word boundary.
  The early matcher includes all 4,511 triggers and 9,383 exception rules from
  Punto Switcher for Windows 4.4.2.334, with EN/UK guards and a reproducible data import.
  Compact trie storage reduces the matcher’s memory use and lookup allocations.
  The immutable tables are compiled during the build and use packed fields,
  eliminating runtime tree construction and reducing their storage further.
  Physical-key prefix lookup reuses prior automaton states while typing and
  recovers them after Backspace or edits without walking from the root.
  The live engine also reuses prepared policies, layout maps, conversion buffers,
  n-gram evidence, Punto rule states and completed-word context. Sequential
  CPU/allocation benchmarks and reference comparisons cover every stage;
  changing settings, mappings or tracked text invalidates the relevant caches.
  Installed mapping pairs use a cached direct index, and uppercase candidates
  reuse a lowercase buffer while preserving full Unicode casing for custom maps.
  Completed-word scoring reuses normalized tokens, exact aggregate scores and
  context word IDs. A bounded clock cache replaces individual entries instead
  of clearing every cached token when a long typing session reaches capacity.
  Sparse cache storage grows with occupancy. Boundary scoring borrows canonical
  text, keeps token ranges in one context string and processes short n-grams
  on the stack, reducing temporary allocations and cold-cache memory.
  Boundary candidates reuse converted context slices, snapshots own one word
  copy, and Enter/terminal evaluation copies prepared rules only when a
  short-word threshold override needs them.
  Source-prefix trimming walks UTF-8 slices and reuses correction buffers;
  ordinary, Caps Lock, Enter and terminal checks share one rendered visible
  context per decision, reducing repeated conversion and allocation.
  Visible context borrows a single English layout run and appends converted
  Ukrainian runs directly into one buffer, avoiding intermediate strings.
  Custom keyboard mappings reuse a bounded index for boundary conversion:
  ASCII keys use direct lookup and other Unicode keys use binary search.
  Content checks preserve in-place edits and first-pair-wins behavior.
- macOS: "Use F1–F12 as standard function keys" in the menu bar menu switches
  the function keys between standard F1–F12 and the printed brightness, volume
  and media actions, without opening System Settings. The change applies
  immediately, survives a restart, and the checkmark shows the current mode.

### Fixed

- macOS: continuous typing through a correction preserves queued letters in
  the destination layout. Verified selections can be replaced directly without
  waiting for clipboard restoration; a bounded editor check catches up when
  additional letters arrived before the input hold. Manual layout changes
  invalidate the pending translation, and sound playback runs off the input
  thread. Terminal edits verify the original physical key before deleting a
  prefix, so delayed recognition cannot overwrite the wrong characters.

- macOS: automatic correction and undo can skip the ordinary pre-paste delay
  after exact Accessibility selection confirmation and clipboard readback,
  while typing remains held. Copy fallbacks, unheld input and deliberately
  longer paste delays retain their configured waits.

- macOS: automatic correction and undo can proceed after an exact Accessibility
  selection check at 15 ms instead of always waiting 30 ms. The early check is
  limited to held input, uses a short timeout, and keeps the original fallback
  and configured copy/paste delays when the editor is not ready.

- macOS: preserve readable clipboard formats when another advertised format
  has no data (for example iOS pasteboard metadata), instead of falling back
  to a text/HTML-only snapshot after an automatic correction.

- Mid-word correction now recognizes persistent rules inside a word, including
  `dbgh` → `випр` while typing `виправлення`. A generated EN/UK physical-key
  prefix lexicon protects valid and ambiguous continuations.

- macOS: automatic correction no longer runs in remote-desktop and
  virtual-machine apps such as Windows App, Screen Sharing, Parallels Desktop
  and UTM. The remote system reads keys with its own layout, and the editing
  shortcuts a correction posts reached it as the Windows key and Alt+Shift,
  opening the Start menu and switching its layout while you typed. The menu
  bar item shows correction as paused there.

## [0.5.0] - 2026-11-08

Per-layout switch tunes, a caret-side layout indicator, Backspace revert and
learning from your fixes, shell widgets, transliteration, and fixes for keys
typed twice in Gemini and Claude and for corrections reaching clipboard history.

### Security

- Build `wayland-scanner` 0.31.11 from crates.io, which ships the
  `quick-xml` 0.41 fix for RUSTSEC-2026-0194 / RUSTSEC-2026-0195, and drop the
  vendored 0.31.10 backport and its `[patch]`. `cargo install upyr` no longer
  builds against the unpatched scanner, since a `[patch]` never applied to
  installs from crates.io.

### Added

- Each layout has its own switch tune, so you can tell by ear which layout
  you landed on without looking. A tune follows the layout's place in the
  Globe-key cycle, leaving out skipped layouts: the first rises, the second
  falls, then up-up, up-down, down-down and down-up, repeating after six.
  The pack changes only the voice (soft, bright or sparkle), never the tune.
  Anime Reactions now synthesizes these tunes as well; its recorded switch
  cue remains only for a layout outside the cycle. On Linux and Windows,
  English gets the first tune and Ukrainian the second. Previewing the
  layout-switch sound in Settings plays the active layout's tune.
- macOS: the layout indicator appears next to the caret of the text being
  typed, in apps that expose the caret through Accessibility. The letters sit
  just below the caret line. The flag shrinks to the active layout's flag at
  half size, just after the caret and raised off the line like a superscript,
  so it covers neither the text before the caret nor the next line.
  Elsewhere the whole flag row stays near the bottom of the screen and the
  letters follow the pointer. `upyr doctor` reports what the focused app
  exposes.
- `upyr shell-init zsh|bash|fish`: prompt widgets that convert the command
  line (Ctrl+X Ctrl+L) or the word before the cursor (Ctrl+X L; the active
  region in zsh) through `upyr convert`, preferring the installed layouts.
  The script calls the Upyr that printed it. Tested in real interactive
  zsh, bash 4.4–5.2 and fish through a pseudo-terminal
  (`tools/test_shell_widgets.py`), now also in CI.
- macOS: Backspace as the first key after an automatic correction reverts it
  (`backspace_undo`, on by default); the word comes back as typed, without
  the space or punctuation the Backspace deleted. This works in the
  `terminal_typing_apps` too.
- macOS: Upyr learns from your own fixes (`auto_correct_learning`, on by
  default). A correction you revert twice with the undo shortcut becomes an
  exception for that word; a word you convert by hand twice becomes a
  `correct` rule. A Backspace revert teaches nothing, since that Backspace
  is often meant for the space. A revert followed by converting the same
  word back counts as a slip, not a lesson,
  and a learned rule never overrides your own exception or rule.
- Transliterate the selection to Latin by the 2010 national system (`Київ` →
  `Kyiv`, `Згорани` → `Zghorany`) and cycle its case (lower → UPPER → Title),
  with optional `transliterate_hotkey` / `case_hotkey` shortcuts (off by
  default) and `upyr transliterate` / `upyr case` for scripts. Neither
  switches the layout. The system is not reversible, so there is no Latin →
  Ukrainian direction.
- Pause automatic correction in one app from the menu bar (macOS): "Pause
  automatic correction in <app>" names the app you were typing in and keeps it
  in `auto_correct_disabled_apps`; `upyr doctor` lists them.
- Correct the last word before Enter on macOS. While a word that would be
  corrected is being typed, the target app's input tap is armed; Enter is held
  there until the corrected word is pasted, then follows it, so a chat message
  is sent corrected instead of corrected after it has gone. Words that need no
  correction never delay Enter. Terminal-typing apps are unchanged.
- "Correct words in terminals" in Settings → Automatic (macOS). Automatic
  correction stayed silently off in Terminal, iTerm2, Ghostty, kitty, Warp,
  Alacritty, WezTerm, Termius and cmux unless their bundle IDs were added to
  the configuration file by hand; the checkbox now opts them in and out.
- Your own correction rules: `auto_correct_rules` in the configuration file
  takes `pattern correct|keep [english|ukrainian]` entries with `*` wildcards,
  written either as the keys typed (`ghbdsn`) or as the text seen (`руку`).
  The engine supported these rules since 0.4, but only its tests could use
  them. They apply to normal and terminal correction; a matching `keep` wins.
- Caps Lock no longer turns automatic correction off. It inverts the case of
  letters as Shift does (`GHBDSN` → `ПРИВІТ`); a Ukrainian letter on a
  punctuation key (`[ ; , .`) ends the word, since its intended case depends on
  the layout.
- Fix an accidental Caps Lock on macOS: a word typed as `пРИВІТ` or `hELLO`
  while Caps Lock is on becomes `Привіт` / `Hello` (and `gHBDSN` becomes
  `Привіт`), and Caps Lock is turned off for the next words.
- The last word before Enter uses the short-word policy terminals already
  use, since no later word can resolve it: `nfr⏎` → `так⏎`, `zr⏎` → `як⏎`.
- Manual conversion on macOS no longer rewrites typography. The installed
  layout table included the Option layers, so converting a selection turned
  `«`, `»`, `…` and `’` into `±`, `Ú` and `∏`; it now holds only the plain and
  Shift layers the tracker reads (75 pairs on ABC + Ukrainian).
- Saving Settings no longer reverts changes made elsewhere while the window
  was open (CLI, `upyr globe`, the configuration file): the window's edits are
  merged onto the file as it is now, and only the fields it changed win.
- Switching layouts with Ctrl+Space, Ctrl+Option+Space, Cmd+Space or Win+Space
  in the middle of a word no longer drops the word: `g`, switch, `hbdsn` is
  repaired to `привіт`. A bare modifier no longer ends the word either; a
  shortcut key (Cmd+A, Ctrl+K, …) does, as it may edit text or move the caret.
- Linux: British, Irish and Australian XKB layouts count as English, and
  Dvorak, Colemak or Workman variants are unsupported rather than misread as
  QWERTY. The layout notification now follows the configured indicator
  duration and replaces the previous one instead of stacking.

### Fixed

- macOS: every key was typed twice in Gemini and Claude ("tteesstt") from the
  moment Upyr started watching a word it would correct until you typed in
  another app. These apps receive each key-down at their process event tap
  twice; with Upyr's tap in place, both copies reached the app. The tap now
  lets each key event through once and drops a repeated copy, including
  copies of Upyr's own paste and of held keys it releases.
- macOS: words corrected while typing no longer reach clipboard-history apps
  such as Paste, in apps that expose the selection through Accessibility.
  Upyr checked the selected word with a copy, which left it on the clipboard
  unmarked for about 90 ms, until Upyr's own hidden copy replaced it. It now
  reads the selection through Accessibility, which also skips that 90 ms
  wait, and copies only where an app does not expose its selection.
- macOS: a long correction no longer freezes Upyr when it ends. Each
  conversion opened its own keyboard connection, and closing it waits about
  20 ms for every key it sent, so after a 30-character word the Globe key and
  typing waited close to a second. One connection now serves every conversion.
- `ок` typed on the English layout (`jr`) and `ok` typed on the Ukrainian one
  (`щл`) are corrected; the model abstained on `jr` (it reads half-English),
  so both are built-in rules now.
- An unreadable configuration file no longer stops Upyr from starting with no
  message. The background app runs with defaults (on macOS it explains why and
  offers to open Settings), and Settings opens on the defaults, names the
  problem, and replaces the file on Save.
- Linux: key and event sounds no longer leave a finished `canberra-gtk-play`
  process behind per sound (a zombie per keystroke with key clicks on), and at
  most eight players run at once. Opening Settings or a link from Settings no
  longer leaves a zombie either.
- Stop automatic correction from rewriting a correctly typed word that collides
  with a dictionary word on the other layout (`руку` is no longer turned into
  `here`).
- Rewrite only the confident word, not earlier words that clearly belong to the
  typed language: `ok ghbdsn` becomes `ok привіт`, not `щл привіт`. Ambiguous
  earlier words are still corrected together (`nfr f xb ,elt` → `так а чи буде`).
- Keep a final `ю` or `б` as a letter when the whole word reads better than the
  punctuated stem (`hj,k.` → `роблю`, not `робл.`).
- Let words on the Exceptions list override the built-in correction rules, and
  let a `keep` rule win over a broader `correct` rule regardless of order.
- Convert the Ukrainian shifted number row (`"`, `№`, `;`, `:`, `?`) in the
  built-in layout table used by the CLI and as the fallback for conversion.
- Keep typing through an automatic correction on macOS: keys pressed while
  Upyr selects, copies and pastes the corrected word now wait in the target
  app and follow the paste in order, instead of replacing the selected word.
  A click during the edit cancels it and the held keys follow the click.
- Stamp the input counters before the slower focus queries, so a key typed
  during them cancels a terminal edit instead of being backspaced.
- Collapse a selection whose copy arrived late with one arrow instead of
  moving the caret past the word, and release the selection when the selected
  text has nothing to convert.
- Correct words with number-row punctuation and hyphens while typing. The live
  tracker used to drop every digit-row key and `-`, so `ghbdsn!`, `ghbdsn?`
  (Shift+7), `"ghbdsn"`, `(ghbdsn)` and `,elm-zrbq` were never corrected even
  though the engine handled them. Bare digits still end tracking (`h264`,
  `mp3`), and `@handle` and `user@host` stay technical while a quoted `@word@`
  does not. Applies to the desktop app, terminal typing and the web demo.
- Score words with the macOS Ukrainian apostrophe `ʼ` (typed on the backslash
  key of the default Ukrainian layout) and the typographic `’` like ASCII `'`.
  `пʼять` and `мʼясо` typed on the English layout were never corrected.
- Prefer the current macOS default Ukrainian layout (Ukrainian-PC, shown as
  "Ukrainian") over "Ukrainian – Legacy" when switching after a correction.
- Treat a layout as English only when English is its primary language and its
  letters are in QWERTY order. German, Hebrew, Polish and similar layouts that
  merely list English, and Dvorak, Colemak, QWERTZ and AZERTY, used to be read
  as US QWERTY, which could rewrite the wrong text; they are now unsupported.
- Keep the selection aligned with the screen after a double space, which used
  to make a multi-word correction fail its copy check.
- Replay clicks, Enter, Tab and arrows that happen during a correction, so the
  next word is not joined to the previous one (`ok`, click, `ckjdj` → `okckjdj`).
- Unchecking "/commands in Superset" now also removes Superset from terminal
  typing, which checking it had silently enabled.
- An exception typed as "two words" is saved as two exceptions instead of
  blocking every other change in Settings.
- `upyr run --hotkey` survives configuration reloads and Settings saves.
- The modifier gesture no longer converts text while Settings is open.
- Windows and Linux: a conversion shortcut equal to the macOS-only undo
  shortcut no longer blocks saving, and Settings search no longer lists
  controls those platforms do not have.
- The tray item is "Pause Upyr", since pausing stops every action.
- Web demo: on-screen Shift and Caps Lock reach the engine, a real keyboard's
  layout is read from the typed character, and "Corrected" appears only when
  the text was actually replaced.
- Site and README: the Anime pack's six event cues are pre-rendered clips;
  automatic correction happens after Space; the browser adapter and live demo
  already ship; maintainer tools that download data are listed.

### Known limitations

- Windows still treats any English input locale as English, including Dvorak
  and other layouts that move the letters; use a QWERTY English layout there.
- The "Layout switch" sound on Windows and Linux plays only when the
  conversion's own sound is turned off, since there is no Globe-key switcher.

## [0.4.1] - 2026-10-27

### Fixed

- Keep accepted terminal corrections with trailing punctuation reversible,
  validate mapped punctuation against the installed keyboard map, and support
  macOS's backquote position for `ґ` in typing replacement.
- Preserve punctuation runs such as `...` without turning earlier periods into
  `ю`; keep a known word's last letter before the remaining marks.
- Cover custom slash commands containing digits, hyphens and underscores with
  generated editing sequences. Add an offline headless corpus/runner and a
  read-only native macOS layout-map integration check.
- Re-arm freshly typed slash-command prefixes after clicks, Escape, navigation,
  shortcuts and edits, without requiring an extra Return. Discard the previous
  tracked span and keep known inline prose unchanged.
- Recognize three-letter terminal words whose first physical punctuation key
  produces a Ukrainian letter (`[ez` → `хуя`, `;er` → `жук`, `];f` → `їжа`).
  Retain dictionary/model confidence, configured exceptions, technical-token
  guards and explicit minimum lengths above four characters.
- Expand the compact Ukrainian lexicon for common initial-letter and colloquial
  word forms, and cover the reported cases in the opt-in Superset input probe.

### Security

- Update `event-listener` to 5.4.2 for RUSTSEC-2026-0221. Document four
  unmaintained-dependency notices with exact, time-limited OSV exceptions and
  check pull requests with OSV before merging.

## [0.4.0] - 2026-10-27

Integrated GlobeSwitch, guarded terminal correction and output-aware feedback.

### Added

- A dedicated Exceptions tab with an editable table for words that automatic correction must always leave alone, replacing the single comma-separated text field on the Automatic tab in both settings UIs.
- An indicator style setting (letters, flag, or both) for the floating language indicator, in both settings UIs.
- Anime Reactions' six application-event cues (auto-correct, manual
  conversion, layout switch, pause, resume, error), rendered offline with the
  ElevenLabs Sound Effects API by the new `tools/generate_event_sound_pack.py`
  and bundled the same way as the Original pack's event cues.
- macOS undo for the last automatic correction (`Cmd+Alt+Z`, configurable in Shortcuts). Restores the original text and exact input source in the same focused field, including terminal and slash-prefix corrections. Available for 30 seconds before further typing, navigation or pointer activity.
- Separate macOS headphone sound limit in Feedback (12% by default, 0–30%), with current output and effective gain. Speakers retain master volume. Headphone cues have softened edges and peak attenuation, never overlap, and stop on output changes. Unknown outputs also use the quiet limit. Schema 12 preserves existing sound preferences during migration.
- A searchable country-flag picker in macOS Feedback settings, showing all 259 bundled country and region flags with names and codes. Assign flags per keyboard layout with live previews, explicit Save Flags, automatic defaults and Revert. Saving merges only edited layouts and preserves other preferences.
- Opt-in line-start slash-command correction in terminal interfaces, including the leading slash (`.сщььфтв` → `/command`), before Space or submission.
- Live embedded flag preview in macOS Feedback settings, with a preview-layout selector, the actual GlobeSwitch renderer and saved per-layout overrides.
- Opt-in macOS terminal/TUI typing replacement for applications listed in `terminal_typing_apps`. A freshly tracked single word is replaced using exact Backspace counts and Unicode key events, without Copy/Paste or Enter. Input, focus changes, cursor controls and mouse activity cancel pending edits. Configuration schema 10 keeps this backend disabled until selected.
- The original GlobeSwitch pixel-flag row on macOS, including its 259 pixel flags, animated centering, accent glow, pointer-screen placement and fade. Select **GlobeSwitch flags** in indicator settings. Configuration schema 9 adds `[globe_switch.layout_flags]` for region or custom-text overrides.
- Integrated GlobeSwitch on macOS: opt-in listen-only Globe-key taps cycle all enabled layouts directly, with configurable tap duration, skipped input sources and recent-layout order. No separate app or helper is required.
- A native General settings control, `upyr globe` configuration/diagnostic commands, and `upyr globe migrate` to uninstall standalone GlobeSwitch before enabling its replacement. Pause/quit restore macOS handling; `globe restore` recovers the saved preference after an unclean exit.
- Globe switches use Upyr feedback and invalidate pending automatic corrections.

### Changed

- Configuration schema 7 adds `indicator_style`; migrations keep today's combined letters-and-flag presentation.
- Configuration schema 8 adds `[globe_switch]`. Upgrades leave the feature off and preserve all existing correction, shortcut and feedback settings.
- The cross-platform settings UI enables AccessKit again on Windows and Linux.
- Linux/X11 tray support now uses StatusNotifierItem over D-Bus instead of the GTK/AppIndicator stack; layout feedback uses a Freedesktop notification.
- The project MSRV is now Rust 1.87 so AccessKit can use the quick-xml-free `zbus_xml` parser line.
- macOS preview documentation now names the exact Gatekeeper warning users see for the unnotarized build and clarifies that updates are checked manually via GitHub Releases.
- README and upyr.org now document the crates.io Cargo install and Homebrew tap install paths alongside the GitHub Releases preview.
- The install-critical `upyr`, `upyr-core`, and `upyr-audio` crates are now published to crates.io.

### Fixed

- Word and prefix conversion no longer strands the caret when the focused app (notably terminal emulators) drops the Shift modifier from the selection chord instead of extending a selection with it: Upyr now detects the resulting empty copy and moves the caret back to its original position.
- Capture the undo target at the correction itself. Slash-command tracking can outlive a focused editor within the same window; undo now binds to the field actually edited while still refusing changes after focus moves elsewhere.
- Send terminal replacements as single-character keypresses. Multi-character Unicode input can take Chromium's composition path and let a following letter reach the terminal before the replacement. Add an opt-in Superset regression probe covering real terminal input, undo and focus changes.
- Ignore nonactivating windows from other processes when validating terminal focus. A desktop overlay above Superset must not reject a valid word edit.
- Commit terminal layout changes only after the target accepts the word edit; cancelled corrections no longer switch layouts silently. Successful automatic replacements show the active-layout indicator even when that layout was already selected.
- Prefer a known complete Ukrainian word over a punctuation-preserving guess from its shorter stem (`hjpevs.` → `розумію`, retaining the final `ю`).
- Deliver terminal Backspace/typing as one target-process event-stream batch; prevent a following letter from being consumed by a delayed Backspace. Use window identity and native input counters on the terminal edit path.
- Apply the short-word terminal policy in both directions (`nfr` → `так`, `zr` → `як`) and accept physical punctuation keys that form Ukrainian letters (`lj,ht` → `добре`, `[jnskjcz` → `хотілося`) in the typing backend.
- Recognize English contractions such as `it's`, and evaluate terminal words individually rather than rejecting a correction containing an earlier ambiguous phrase. Common short English words (`not`, `so`, `for`, `the`) can establish the English layout under the default terminal policy.
- Preserve terminal target identity by frontmost application/window when an Electron terminal does not expose an Accessibility text element.
- Select the destination macOS layout before sending Paste. Changing it while Cmd+V is queued can make macOS replay the event and insert the text twice.
- Run macOS automatic-correction observation through AppKit's main-thread event monitor. Avoid rdev's background Carbon translation, which terminates the process on macOS versions that enforce the input-source queue contract.
- Keep the macOS event loop responsive during Copy/Paste delays. Conversion phases use scheduled deadlines, cancel before paste if input or focus changes, and resume word tracking before delayed clipboard cleanup. Cleanup failures never move the caret after a committed replacement.
- Restore Rust 1.86 compatibility in the desktop word tracker; its let-chain required a newer compiler than the workspace's declared minimum.
- Ignore punctuation when detecting the dominant script for smart conversion; text such as `a....` now converts from English instead of treating periods as Ukrainian letters.
- Preserve clipboard data copied by another application while Upyr's temporary value or delayed clipboard restoration is pending. Native change counters distinguish even a later copy of identical text.
- Apply the correction engine's exact replacement after verifying a GUI selection; do not recompute it from already rendered, potentially mixed text.
- Skip unverified automatic terminal edits instead of deleting words with Ctrl+W and assuming Ctrl+Y can restore an arbitrary terminal program.
- Replace shortcut registrations transactionally and retain the previous keyboard monitors if a reloaded shortcut is occupied. Pausing, resuming and reloading cancel stale automatic corrections on every desktop platform.
- Replace an unrelated persisted code graph with Upyr's graph; check repository identity and source-file coverage in CI, and normalize indexer JSON escaping.

### Security

- Update `webbrowser` to 1.2.2 for RUSTSEC-2026-0257 and replace yanked `clipboard-win` 5.4.1 with 5.4.3.
- Removed the Linux GTK/glib dependency chain and its accepted advisory entries.
- Kept the compatible `wayland-scanner` backport documented after confirming upstream master's scanner is not compatible with the released `wayland-client` stack used by `winit`/`eframe`.

## [0.3.0] - 2026-07-19

Detection and public-site preview.

### Added

- High-confidence trigger rules can now match exact words, prefixes, suffixes,
  and contains patterns (`word`, `word*`, `*word`, `*word*`). This is Upyr's
  clean-room counterpart to Punto Switcher for Windows consuming its `A` tag as
  an any-position wildcard.
- Recall and performance benchmark coverage for the trigger layer.
- English and Ukrainian reverse-engineering articles for the Punto Switcher
  rule format and the Mac/Windows `A`-tag divergence.
- A multipage product site, live Cloudflare Pages deployment at `upyr.org`, and
  article-level navigation with an English/Ukrainian language selector.

### Changed

- The trigger layer now uses wildcard-aware matching instead of exact-only
  comparisons for built-in high-confidence rules.
- Public project links now point at `https://upyr.org/`.
- Documentation now clearly separates Upyr's clean-room behavior from Punto's
  data files and binary-specific rule semantics.

### Security

- Added OSV, Trivy, SBOM, and Cosign-backed supply-chain checks around release
  and deployment workflows.
- Documented the currently accepted Linux GTK/egui advisory exposure and keeps
  it on a dated revisit path while the gtk3 replacement work remains parked.

## [0.2.0] - 2026-07-17

Sound-pack and keyboard-feedback preview.

### Added

- Upyr Original, Pocket Arcade, and Anime Reactions sound packs with native
  AppKit and cross-platform settings controls.
- Dependency-free `upyr-audio` synthesis with deterministic pfxr-style cue
  variations and locally generated, non-sampled formant reactions for
  non-character keys in the Anime pack.
- Opt-in physical-key feedback for characters, Space, Enter, Escape, Tab,
  modifiers, Caps Lock, Delete, Backspace, navigation, and function keys.

### Changed

- Configuration schema 6 adds `sounds.pack` and `sounds.key_clicks`; migrations
  preserve the original event theme and keep keyboard monitoring disabled.
- Keyboard cues branch from raw physical events before autocorrect filtering,
  are cached by pack/cue/variant, and are rate-limited for comfortable typing.
- Every pack now synthesizes both event and key cues locally. Pre-rendered raw
  audio assets were removed from the source tree and distributable packages.

### Security

- Audio synthesis is local-only and receives physical key categories rather
  than rendered text. It uses no recordings, microphone, network service,
  telemetry, or new third-party runtime dependency.
- Privacy CI and automated review reject pre-rendered audio assets in
  distributable source paths.
- Upyr drops keyboard cues while its own synthetic replacement input is active,
  preventing copy, paste, and correction keystrokes from producing feedback.

## [0.1.0] - 2026-07-17

Initial public preview.

### Added

- English ↔ Ukrainian correction for selected text and the previous word.
- Opt-in automatic correction with physical-key mapping, punctuation and case
  preservation, technical-token guards, and a compact local signed character
  n-gram model.
- Native macOS input-source integration, rich pasteboard snapshot/restore,
  Accessibility permission lifecycle, searchable AppKit settings, About page,
  language indicator, event sounds, and launch-at-login controls.
- Preview Windows, Linux/X11, and DOM-independent WebAssembly targets.
- Reproducible model generation and frozen mixed-language evaluation fixtures.
- Structured issue forms, private vulnerability reporting, CodeQL, RustSec,
  dependency review, privacy/version regression checks, and provenance-ready
  release workflows.

### Security

- Desktop and WASM runtime paths contain no network, telemetry, analytics, or
  remote-inference client.
- macOS and Linux configuration writes are atomic and owner-readable only.
- Tagged macOS and Windows releases fail closed when signing credentials are
  absent; macOS publication also requires successful notarization.

### Known limitations

- macOS is the primary supported target. Windows and Linux/X11 are previews.
- Native Wayland global input is not supported.
- Public preview artifacts may be explicitly marked unnotarized; users should
  check each release's signing status before installing.

[Unreleased]: https://github.com/dmytro-yemelianov/upyr/compare/preview-0.7.0...HEAD
[0.7.0]: https://github.com/dmytro-yemelianov/upyr/releases/tag/preview-0.7.0
[0.6.0]: https://github.com/dmytro-yemelianov/upyr/releases/tag/preview-0.6.0
[0.5.0]: https://github.com/dmytro-yemelianov/upyr/releases/tag/macos-preview-0.5.0
[0.4.1]: https://github.com/dmytro-yemelianov/upyr/releases/tag/macos-preview-0.4.1
[0.4.0]: https://github.com/dmytro-yemelianov/upyr/releases/tag/macos-preview-0.4.0
[0.3.0]: https://github.com/dmytro-yemelianov/upyr/releases/tag/macos-preview-0.3.0
[0.2.0]: https://github.com/dmytro-yemelianov/upyr/releases/tag/macos-preview-0.2.0
[0.1.0]: https://github.com/dmytro-yemelianov/upyr/releases/tag/macos-preview-0.1.0

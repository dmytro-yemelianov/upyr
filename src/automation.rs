use std::{
    borrow::Cow,
    path::PathBuf,
    process, thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use arboard::{Clipboard, ImageData};
use enigo::{Direction as KeyDirection, Enigo, Key, Keyboard, Settings};

use crate::{
    clipboard_guard,
    config::Config,
    input_context::{self, InputContext},
    layout::{Direction, convert, convert_with_mapping},
    system_layout::{SwitchOutcome, SystemLayout},
};
use tracing::{debug, warn};

#[cfg(target_os = "macos")]
thread_local! {
    static TYPING_TIMESTAMP: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

#[cfg(target_os = "macos")]
pub(crate) fn set_typing_timestamp(timestamp: Option<u64>) {
    TYPING_TIMESTAMP.set(timestamp);
}

#[cfg(target_os = "macos")]
pub(crate) fn typing_timestamp() -> Option<u64> {
    TYPING_TIMESTAMP.get()
}

#[cfg(target_os = "macos")]
mod input_guard;
#[cfg(any(target_os = "macos", test))]
mod keyboard;
#[cfg(any(target_os = "macos", test))]
mod pipeline;
#[cfg(any(target_os = "macos", test))]
mod terminal_typing;
#[cfg(target_os = "macos")]
pub(crate) use input_guard::FocusTarget;
#[cfg(target_os = "macos")]
pub(crate) use input_guard::{caps_lock_on, frontmost_pid, modifiers_released, turn_off_caps_lock};

/// Prepare the target's event stream while the first keys are still being
/// recognized, instead of starting its tap after a correction is already due.
#[cfg(target_os = "macos")]
pub(crate) fn warm_typing_target() {
    if let Some(pid) = frontmost_pid() {
        if let Err(error) = terminal_typing::warm_target(pid) {
            tracing::debug!(%error, "could not prepare typing target");
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn input_source_changed() {
    terminal_typing::input_source_changed(
        crate::system_layout::current()
            .ok()
            .flatten()
            .map(|source| source.source_id),
    );
}
#[cfg(target_os = "macos")]
pub(crate) use pipeline::{ConversionTask, Progress, Request};
#[cfg(target_os = "macos")]
pub(crate) use terminal_typing::{
    HeldLineBreak, HoldSignal, arm_line_break, disarm_line_break, release_held,
};

#[cfg(test)]
pub(crate) fn terminal_plan_counts_for_test(
    source: &str,
    replacement: &str,
    mapping: Option<&[(char, char)]>,
) -> Option<(usize, usize)> {
    let forward = terminal_typing::plan_with_mapping(source, replacement, mapping)?;
    let undo = terminal_typing::plan_undo_with_mapping(replacement, source, mapping)?;
    Some((forward.backspaces, undo.backspaces))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionOutcome {
    Converted {
        direction: Direction,
        characters: usize,
        layout_switched: Option<SystemLayout>,
    },
    NoSelection,
    NoConvertibleText,
    /// Automatic correction selected something other than the word observed
    /// by the in-memory tracker, so no text was changed.
    TextMismatch,
    /// Another clipboard writer replaced Upyr's temporary value before Paste.
    ClipboardChanged,
    /// Focus, layout or user input changed before the replacement committed.
    Cancelled,
}

enum SavedClipboard {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Native(clipboard_guard::NativeSnapshot),
    Files(Vec<PathBuf>),
    Html {
        html: String,
        alternative: Option<String>,
    },
    Text(String),
    Image(ImageData<'static>),
    Empty,
}

enum CopyProbe {
    Revision(i64),
    Marker(String),
}

/// Copies the current selection, converts it, and pastes it back into the active app.
pub fn convert_selection(config: &Config) -> Result<SelectionOutcome> {
    convert_selection_with(config, None)
}

fn convert_selection_with(
    config: &Config,
    transform: Option<upyr_core::TextTransform>,
) -> Result<SelectionOutcome> {
    convert_selection_if_matches(config, None, None, None, transform)
}

fn convert_selection_if_matches(
    config: &Config,
    expected_source: Option<&str>,
    replacement: Option<&str>,
    on_text_committed: Option<&mut dyn FnMut()>,
    transform: Option<upyr_core::TextTransform>,
) -> Result<SelectionOutcome> {
    let mut enigo = Enigo::new(&Settings::default()).context(
        "could not connect to desktop input; check Accessibility permissions or DISPLAY",
    )?;
    let mut clipboard = Clipboard::new().context("could not access the system clipboard")?;
    let saved = snapshot(&mut clipboard);
    let probe = arm_copy_probe(&mut clipboard)?;
    if let Err(error) = send_shortcut(&mut enigo, Shortcut::Copy) {
        let _ = restore(&mut clipboard, saved);
        return Err(error).context("could not send the copy shortcut");
    }
    thread::sleep(Duration::from_millis(config.copy_delay_ms));
    #[cfg(target_os = "windows")]
    wait_for_late_copy(&probe);

    let selected = match read_copied_text(&mut clipboard, &probe) {
        Some(text) => text,
        None => {
            restore(&mut clipboard, saved)?;
            return Ok(SelectionOutcome::NoSelection);
        }
    };

    if expected_source
        .is_some_and(|expected| selected != expected && selected.trim() != expected.trim())
    {
        let _ = enigo.key(Key::RightArrow, KeyDirection::Click);
        restore(&mut clipboard, saved)?;
        return Ok(SelectionOutcome::TextMismatch);
    }

    let conversion = match transform {
        Some(transform) => transformed(&selected, transform),
        None => selection_conversion(&selected, config.direction, replacement),
    };
    if !conversion.changed {
        restore(&mut clipboard, saved)?;
        return Ok(SelectionOutcome::NoConvertibleText);
    }

    if let Err(error) = clipboard_guard::set_temporary_text(&mut clipboard, &conversion.text) {
        let _ = restore(&mut clipboard, saved);
        return Err(error).context("could not place converted text on the clipboard");
    }
    let ownership = clipboard_guard::ClipboardOwnership::after_write(&conversion.text);
    thread::sleep(Duration::from_millis(config.paste_delay_ms));

    if !ownership.is_current(&mut clipboard) {
        // Another app or the user copied something during the delay. Neither
        // paste their new value nor overwrite it with our earlier snapshot.
        // An automatic correction selected the word itself: drop the selection
        // or the next key would replace it.
        if expected_source.is_some() {
            let _ = enigo.key(Key::RightArrow, KeyDirection::Click);
        }
        return Ok(SelectionOutcome::ClipboardChanged);
    }

    // TIS may replay a queued Cmd+V if the input source changes immediately
    // afterward. Complete the macOS layout change before posting that key.
    #[cfg(target_os = "macos")]
    let layout_switched = config
        .switch_layout
        .then(|| follow_converted_layout(conversion.direction))
        .flatten();
    if let Err(error) = send_shortcut(&mut enigo, Shortcut::Paste) {
        if ownership.is_current(&mut clipboard) {
            let _ = restore(&mut clipboard, saved);
        }
        return Err(error).context("could not send the paste shortcut");
    }

    #[cfg(not(target_os = "macos"))]
    let layout_switched = config
        .switch_layout
        .then(|| follow_converted_layout(conversion.direction))
        .flatten();
    let outcome = SelectionOutcome::Converted {
        direction: conversion.direction,
        characters: selected.chars().count(),
        layout_switched,
    };

    finish_after_text_commit(on_text_committed, || {
        if config.restore_clipboard {
            thread::sleep(Duration::from_millis(config.restore_delay_ms));
            if ownership.is_current(&mut clipboard) {
                restore(&mut clipboard, saved)?;
            }
        }
        Ok(())
    })?;

    Ok(outcome)
}

fn finish_after_text_commit(
    on_text_committed: Option<&mut dyn FnMut()>,
    post_commit: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if let Some(on_text_committed) = on_text_committed {
        on_text_committed();
    }
    post_commit()
}

fn convert_with_installed_mapping(text: &str, direction: Direction) -> crate::layout::Conversion {
    match crate::system_layout::installed_mapping() {
        Ok(Some(mapping)) => convert_with_mapping(text, direction, &mapping),
        Ok(None) => convert(text, direction),
        Err(error) => {
            warn!(%error, "could not derive the installed layout mapping; using the built-in map");
            convert(text, direction)
        }
    }
}

/// A transform keeps the layout: `Smart` makes every layout follow a no-op.
fn transformed(selected: &str, transform: upyr_core::TextTransform) -> crate::layout::Conversion {
    let text = transform.apply(selected);
    crate::layout::Conversion {
        changed: text != selected,
        text,
        direction: Direction::Smart,
    }
}

/// Transliterates or re-cases the current selection (Windows and Linux; macOS
/// runs the same transform through its guarded pipeline).
#[cfg(not(target_os = "macos"))]
pub fn transform_selection(
    config: &Config,
    transform: upyr_core::TextTransform,
) -> Result<SelectionOutcome> {
    let config = Config {
        switch_layout: false,
        ..config.clone()
    };
    convert_selection_with(&config, Some(transform))
}

fn selection_conversion(
    selected: &str,
    direction: Direction,
    replacement: Option<&str>,
) -> crate::layout::Conversion {
    if let Some(replacement) = replacement {
        return crate::layout::Conversion {
            text: replacement.to_owned(),
            changed: replacement != selected,
            direction: crate::layout::resolve_direction(selected, direction),
        };
    }
    convert_with_installed_mapping(selected, direction)
}

fn arm_copy_probe(clipboard: &mut Clipboard) -> Result<CopyProbe> {
    if let Some(revision) = clipboard_guard::revision() {
        return Ok(CopyProbe::Revision(revision));
    }

    let marker = clipboard_marker();
    clipboard_guard::set_temporary_text(clipboard, &marker)
        .context("could not prepare the clipboard")?;
    Ok(CopyProbe::Marker(marker))
}

/// An application can take longer than the configured copy delay to publish
/// its selection: Windows 11 Notepad sometimes does on the first copy after
/// a pause. Reading too early reports no selection and abandons a correction
/// whose text is still selected, so keep watching the clipboard revision a
/// little longer. Costs nothing when the copy has already landed.
#[cfg(target_os = "windows")]
fn wait_for_late_copy(probe: &CopyProbe) {
    const LATE_COPY_LIMIT: Duration = Duration::from_millis(300);
    const POLL_INTERVAL: Duration = Duration::from_millis(10);
    let CopyProbe::Revision(before) = probe else {
        return;
    };
    let deadline = std::time::Instant::now() + LATE_COPY_LIMIT;
    while clipboard_guard::revision() == Some(*before) && std::time::Instant::now() < deadline {
        thread::sleep(POLL_INTERVAL);
    }
}

fn read_copied_text(clipboard: &mut Clipboard, probe: &CopyProbe) -> Option<String> {
    match probe {
        CopyProbe::Revision(before) if clipboard_guard::revision() == Some(*before) => None,
        CopyProbe::Revision(_) => clipboard.get_text().ok(),
        CopyProbe::Marker(marker) => clipboard.get_text().ok().filter(|text| text != marker),
    }
}

fn follow_converted_layout(direction: Direction) -> Option<SystemLayout> {
    let target = match direction {
        Direction::EnglishToUkrainian => SystemLayout::Ukrainian,
        Direction::UkrainianToEnglish => SystemLayout::English,
        Direction::Smart => return None,
    };

    match crate::system_layout::switch_to(target) {
        Ok(SwitchOutcome::Switched { source_id }) => {
            debug!(
                ?target,
                source_id, "followed converted text with its OS layout"
            );
            Some(target)
        }
        Ok(SwitchOutcome::AlreadyActive { source_id }) => {
            debug!(?target, source_id, "target OS layout was already active");
            None
        }
        Ok(SwitchOutcome::TargetUnavailable) => {
            warn!(?target, "target OS layout is not installed");
            None
        }
        Ok(SwitchOutcome::Unsupported) => {
            debug!("active OS layout switching is not implemented on this platform yet");
            None
        }
        Err(error) => {
            warn!(%error, ?target, "could not switch the active OS layout");
            None
        }
    }
}

/// Selects and converts the word immediately before the active caret.
pub fn convert_previous_word(config: &Config) -> Result<SelectionOutcome> {
    convert_previous_word_if_matches(config, None)
}

/// Selects the previous word and converts it only if the copied text matches
/// the word observed by automatic correction. This protects against races
/// caused by caret movement or applications with unusual selection behavior.
pub fn convert_previous_word_if_matches(
    config: &Config,
    expected_source: Option<&str>,
) -> Result<SelectionOutcome> {
    let mut enigo = Enigo::new(&Settings::default()).context(
        "could not connect to desktop input; check Accessibility permissions or DISPLAY",
    )?;
    select_previous_word(&mut enigo)?;
    thread::sleep(Duration::from_millis(30));
    let outcome = convert_selection_if_matches(config, expected_source, None, None, None);
    if matches!(outcome, Ok(SelectionOutcome::NoSelection)) {
        undo_previous_word_selection(&mut enigo)?;
    }
    outcome
}

/// Selects an exact in-memory prefix immediately before the caret and converts
/// it only when the copied text still matches. Used by contextual automatic
/// correction after the user types a word boundary.
pub fn convert_previous_input_if_matches(
    config: &Config,
    expected_source: &str,
    replacement: &str,
    on_text_committed: &mut dyn FnMut(),
) -> Result<SelectionOutcome> {
    if expected_source.is_empty() {
        return Ok(SelectionOutcome::NoSelection);
    }
    if replacement.is_empty() || replacement == expected_source {
        return Ok(SelectionOutcome::NoConvertibleText);
    }
    if input_context::active() == InputContext::Terminal {
        // Terminal programs often interpret selection arrows as cursor moves.
        // Ctrl+W cannot verify what it is about to delete, and Ctrl+Y cannot
        // reliably undo several kills across arbitrary shells and TUIs.
        // Keep automatic edits fail-closed until a verified terminal adapter
        // exists. Explicit selection conversion remains available.
        return Ok(SelectionOutcome::NoSelection);
    }
    let mut enigo = Enigo::new(&Settings::default()).context(
        "could not connect to desktop input; check Accessibility permissions or DISPLAY",
    )?;
    let characters = expected_source.chars().count();
    select_previous_characters(&mut enigo, characters)?;
    thread::sleep(Duration::from_millis(30));
    let outcome = convert_selection_if_matches(
        config,
        Some(expected_source),
        Some(replacement),
        Some(on_text_committed),
        None,
    );
    if matches!(outcome, Ok(SelectionOutcome::NoSelection)) {
        undo_previous_characters_selection(&mut enigo, characters)?;
    }
    outcome
}

fn select_previous_word(enigo: &mut Enigo) -> Result<()> {
    #[cfg(target_os = "macos")]
    let word_modifier = Key::Alt;
    #[cfg(not(target_os = "macos"))]
    let word_modifier = Key::Control;

    enigo
        .key(word_modifier, KeyDirection::Press)
        .context("failed to press word-selection modifier")?;
    if let Err(error) = enigo.key(Key::Shift, KeyDirection::Press) {
        let _ = enigo.key(word_modifier, KeyDirection::Release);
        return Err(error).context("failed to press Shift for word selection");
    }

    let select_result = enigo.key(Key::LeftArrow, KeyDirection::Click);
    let shift_release = enigo.key(Key::Shift, KeyDirection::Release);
    let modifier_release = enigo.key(word_modifier, KeyDirection::Release);

    select_result.context("failed to select the previous word")?;
    shift_release.context("failed to release Shift after word selection")?;
    modifier_release.context("failed to release word-selection modifier")?;
    Ok(())
}

/// Best-effort caret recovery for apps that drop the Shift modifier from the
/// word-selection chord instead of extending a selection with it (observed in
/// terminal emulators, where the chord collapses to plain backward-word
/// cursor movement). Without this, a failed selection still leaves the caret
/// one word to the left with nothing selected or converted.
fn undo_previous_word_selection(enigo: &mut Enigo) -> Result<()> {
    #[cfg(target_os = "macos")]
    let word_modifier = Key::Alt;
    #[cfg(not(target_os = "macos"))]
    let word_modifier = Key::Control;

    enigo
        .key(word_modifier, KeyDirection::Press)
        .context("failed to press word-selection modifier")?;
    let move_result = enigo.key(Key::RightArrow, KeyDirection::Click);
    let modifier_release = enigo.key(word_modifier, KeyDirection::Release);

    move_result.context("failed to restore the caret after a failed word selection")?;
    modifier_release.context("failed to release word-selection modifier")
}

fn select_previous_characters(enigo: &mut Enigo, characters: usize) -> Result<()> {
    enigo
        .key(Key::Shift, KeyDirection::Press)
        .context("failed to press Shift for prefix selection")?;
    for _ in 0..characters {
        if let Err(error) = enigo.key(Key::LeftArrow, KeyDirection::Click) {
            let _ = enigo.key(Key::Shift, KeyDirection::Release);
            return Err(error).context("failed to extend prefix selection");
        }
    }
    enigo
        .key(Key::Shift, KeyDirection::Release)
        .context("failed to release Shift after prefix selection")
}

/// Best-effort caret recovery mirroring [`undo_previous_word_selection`], for
/// the character-count prefix selection used by contextual automatic
/// correction.
fn undo_previous_characters_selection(enigo: &mut Enigo, characters: usize) -> Result<()> {
    for _ in 0..characters {
        enigo
            .key(Key::RightArrow, KeyDirection::Click)
            .context("failed to restore the caret after a failed prefix selection")?;
    }
    Ok(())
}

fn snapshot(clipboard: &mut Clipboard) -> SavedClipboard {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if let Some(snapshot) = clipboard_guard::snapshot_native() {
        return SavedClipboard::Native(snapshot);
    }

    if let Ok(files) = clipboard.get().file_list() {
        if !files.is_empty() {
            return SavedClipboard::Files(files);
        }
    }
    if let Ok(html) = clipboard.get().html() {
        let alternative = clipboard.get_text().ok();
        return SavedClipboard::Html { html, alternative };
    }
    if let Ok(text) = clipboard.get_text() {
        return SavedClipboard::Text(text);
    }
    if let Ok(image) = clipboard.get_image() {
        return SavedClipboard::Image(ImageData {
            width: image.width,
            height: image.height,
            bytes: Cow::Owned(image.bytes.into_owned()),
        });
    }
    SavedClipboard::Empty
}

fn restore(clipboard: &mut Clipboard, saved: SavedClipboard) -> Result<()> {
    match saved {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        SavedClipboard::Native(snapshot) => clipboard_guard::restore_native(snapshot),
        SavedClipboard::Files(files) => clipboard
            .set()
            .file_list(&files)
            .context("could not restore clipboard files"),
        SavedClipboard::Html { html, alternative } => clipboard
            .set()
            .html(html, alternative)
            .context("could not restore clipboard HTML"),
        SavedClipboard::Text(text) => clipboard
            .set_text(text)
            .context("could not restore clipboard text"),
        SavedClipboard::Image(image) => clipboard
            .set_image(image)
            .context("could not restore clipboard image"),
        SavedClipboard::Empty => clipboard.clear().context("could not clear the clipboard"),
    }
}

fn clipboard_marker() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    format!("__upyr_selection_{}_{}__", process::id(), nanos)
}

#[derive(Debug, Clone, Copy)]
enum Shortcut {
    Copy,
    Paste,
}

fn send_shortcut(enigo: &mut Enigo, shortcut: Shortcut) -> Result<()> {
    #[cfg(target_os = "macos")]
    let modifier = Key::Meta;
    #[cfg(not(target_os = "macos"))]
    let modifier = Key::Control;

    let keycode = match shortcut {
        Shortcut::Copy => physical_keycode::COPY,
        Shortcut::Paste => physical_keycode::PASTE,
    };

    enigo
        .key(modifier, KeyDirection::Press)
        .context("failed to press shortcut modifier")?;
    let key_result = enigo.raw(keycode, KeyDirection::Click);
    let release_result = enigo.key(modifier, KeyDirection::Release);

    key_result.context("failed to click shortcut key")?;
    release_result.context("failed to release shortcut modifier")?;
    Ok(())
}

#[cfg(target_os = "macos")]
mod physical_keycode {
    // Apple virtual key codes for physical shortcut keys.
    pub const COPY: u16 = 8;
    pub const PASTE: u16 = 9;
}

#[cfg(target_os = "windows")]
mod physical_keycode {
    // Set 1 scan codes for physical shortcut keys.
    pub const COPY: u16 = 0x2e;
    pub const PASTE: u16 = 0x2f;
}

#[cfg(all(unix, not(target_os = "macos")))]
mod physical_keycode {
    // X11 keycodes for physical shortcut keys (evdev code + 8).
    pub const COPY: u16 = 54;
    pub const PASTE: u16 = 55;
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn input_monitor_resumes_before_clipboard_post_commit_work() {
        let order = RefCell::new(Vec::new());
        let mut on_text_committed = || order.borrow_mut().push("monitor");

        finish_after_text_commit(Some(&mut on_text_committed), || {
            order.borrow_mut().push("clipboard");
            Ok(())
        })
        .expect("post-commit work");

        assert_eq!(*order.borrow(), ["monitor", "clipboard"]);
    }

    #[test]
    fn automatic_conversion_uses_the_evaluated_replacement_exactly() {
        let result =
            selection_conversion("ghbdsn ", Direction::EnglishToUkrainian, Some("Привіт "));
        assert_eq!(result.text, "Привіт ");
        assert_eq!(result.direction, Direction::EnglishToUkrainian);
        assert!(result.changed);
    }
}

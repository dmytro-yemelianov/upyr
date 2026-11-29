//! Platform-neutral physical-key tracking and automatic-correction decisions.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::layout::{Direction, convert, convert_with_mapping};
use crate::triggers::{Trigger, TriggerAction, normalize_physical};

const ENGLISH_WORDS: &str = include_str!("../assets/dictionaries/english.txt");
const UKRAINIAN_WORDS: &str = include_str!("../assets/dictionaries/ukrainian.txt");
const LANGUAGE_MODEL: &[u8] = include_bytes!("../assets/models/language.ngm");
const MIN_NGRAM: usize = 2;
const MAX_NGRAM: usize = 5;
const MAX_CONTEXT_CHARACTERS: usize = 256;
#[cfg(test)]
const MODEL_MAGIC: &[u8; 8] = b"UPYRLM1\0";
const MODEL_HEADER_SIZE: usize = 12;
const MODEL_ENTRY_SIZE: usize = 17;
const MODEL_MAX_STRENGTH: i64 = 127;

#[cfg(feature = "engine-bench")]
#[doc(hidden)]
pub mod benchmark;
mod contextual;
mod partial_word;
#[cfg(test)]
mod prefix_trim_tests;
mod score_state;
mod short_words;
mod token_cache;
pub use contextual::{contextual_edit_is_bounded, evaluate_context, has_pending_context};
mod prefix_lexicon;
#[cfg(test)]
mod punto_compile;
mod punto_early;
mod punto_model;
mod punto_rules;
mod punto_tables;
mod punto_trie;
pub use partial_word::{PartialWordState, evaluate_partial};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputLayout {
    English,
    Ukrainian,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sensitivity {
    Conservative,
    Balanced,
    Aggressive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoCorrectPolicy {
    pub sensitivity: Sensitivity,
    pub min_word_length: usize,
    pub exceptions: Vec<String>,
    /// Deterministic rules consulted before the scorer. Empty by default so the
    /// statistical behavior is unchanged; production wires in
    /// [`crate::triggers::builtin_triggers`] plus any user rules.
    pub triggers: Vec<Trigger>,
    /// Leave a lone short word alone when its typed form is plausible by
    /// itself (`db`, `шт`, `]]`); only next-word context may then fix it.
    /// Callers that judge a hand-picked word with no later context, such as
    /// the desktop terminal and Enter paths, switch this off for that word.
    pub defer_short_collisions: bool,
}

impl Default for AutoCorrectPolicy {
    fn default() -> Self {
        Self {
            sensitivity: Sensitivity::Conservative,
            min_word_length: 2,
            exceptions: Vec::new(),
            triggers: Vec::new(),
            defer_short_collisions: true,
        }
    }
}

/// A layout-independent writing-system key position. Names intentionally match
/// browser `KeyboardEvent.code` values where possible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalKey {
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Backquote,
    BracketLeft,
    BracketRight,
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Digit0,
    Minus,
    Space,
    Backspace,
    Shift,
    CapsLock,
    Control,
    Alt,
    Meta,
    Unsupported,
}

impl PhysicalKey {
    /// Converts an ASCII letter to its physical writing-system position and
    /// whether Shift is required to reproduce its case.
    pub fn from_ascii_letter(character: char) -> Option<(Self, bool)> {
        let shifted = character.is_ascii_uppercase();
        let key = match character.to_ascii_lowercase() {
            'a' => Self::KeyA,
            'b' => Self::KeyB,
            'c' => Self::KeyC,
            'd' => Self::KeyD,
            'e' => Self::KeyE,
            'f' => Self::KeyF,
            'g' => Self::KeyG,
            'h' => Self::KeyH,
            'i' => Self::KeyI,
            'j' => Self::KeyJ,
            'k' => Self::KeyK,
            'l' => Self::KeyL,
            'm' => Self::KeyM,
            'n' => Self::KeyN,
            'o' => Self::KeyO,
            'p' => Self::KeyP,
            'q' => Self::KeyQ,
            'r' => Self::KeyR,
            's' => Self::KeyS,
            't' => Self::KeyT,
            'u' => Self::KeyU,
            'v' => Self::KeyV,
            'w' => Self::KeyW,
            'x' => Self::KeyX,
            'y' => Self::KeyY,
            'z' => Self::KeyZ,
            _ => return None,
        };
        Some((key, shifted))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalKeyEvent {
    pub key: PhysicalKey,
    pub shifted: bool,
}

/// Returns the layout-independent ASCII character represented by a physical
/// writing key. This is useful for platform adapters that need to preserve
/// layout transitions while still feeding a single physical context to Upyr.
pub fn physical_character(event: PhysicalKeyEvent) -> Option<char> {
    physical_english_character(event.key, event.shifted)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordSample {
    physical_word: String,
    physical_context: String,
    source_layout: InputLayout,
}

impl WordSample {
    pub fn new(
        physical_word: impl Into<String>,
        physical_context: impl Into<String>,
        source_layout: InputLayout,
    ) -> Self {
        Self {
            physical_word: physical_word.into(),
            physical_context: physical_context.into(),
            source_layout,
        }
    }

    /// The tracked context as US-QWERTY key characters, ending at the word.
    pub fn physical_context(&self) -> &str {
        &self.physical_context
    }

    pub fn physical_word(&self) -> &str {
        &self.physical_word
    }

    pub fn source_layout(&self) -> InputLayout {
        self.source_layout
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoCorrection {
    pub expected_source: String,
    pub replacement: String,
    pub direction: Direction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoDecision {
    Correct(AutoCorrection),
    Continue,
    Reset,
}

#[derive(Default)]
pub struct AutoWordTracker {
    physical_context: String,
    current_word_start: Option<usize>,
    source_layout: Option<InputLayout>,
}

impl AutoWordTracker {
    pub fn can_begin(key: PhysicalKey) -> bool {
        matches!(
            key,
            PhysicalKey::KeyA
                | PhysicalKey::KeyB
                | PhysicalKey::KeyC
                | PhysicalKey::KeyD
                | PhysicalKey::KeyE
                | PhysicalKey::KeyF
                | PhysicalKey::KeyG
                | PhysicalKey::KeyH
                | PhysicalKey::KeyI
                | PhysicalKey::KeyJ
                | PhysicalKey::KeyK
                | PhysicalKey::KeyL
                | PhysicalKey::KeyM
                | PhysicalKey::KeyN
                | PhysicalKey::KeyO
                | PhysicalKey::KeyP
                | PhysicalKey::KeyQ
                | PhysicalKey::KeyR
                | PhysicalKey::KeyS
                | PhysicalKey::KeyT
                | PhysicalKey::KeyU
                | PhysicalKey::KeyV
                | PhysicalKey::KeyW
                | PhysicalKey::KeyX
                | PhysicalKey::KeyY
                | PhysicalKey::KeyZ
                | PhysicalKey::Quote
                | PhysicalKey::Backquote
                | PhysicalKey::BracketLeft
                | PhysicalKey::BracketRight
                | PhysicalKey::Backslash
                | PhysicalKey::Semicolon
                | PhysicalKey::Comma
                | PhysicalKey::Period
                | PhysicalKey::Slash
                | PhysicalKey::Digit1
                | PhysicalKey::Digit2
                | PhysicalKey::Digit3
                | PhysicalKey::Digit4
                | PhysicalKey::Digit5
                | PhysicalKey::Digit6
                | PhysicalKey::Digit7
                | PhysicalKey::Digit8
                | PhysicalKey::Digit9
                | PhysicalKey::Digit0
                | PhysicalKey::Minus
        )
    }

    pub fn needs_layout_check(&self) -> bool {
        self.current_word_start.is_none()
    }

    pub fn set_source_layout(&mut self, layout: Option<InputLayout>) {
        if self.source_layout != layout {
            self.clear();
        }
        self.source_layout = layout;
    }

    pub fn clear(&mut self) {
        self.physical_context.clear();
        self.current_word_start = None;
        self.source_layout = None;
    }

    pub fn observe(&mut self, event: PhysicalKeyEvent) -> Option<WordSample> {
        match event.key {
            PhysicalKey::Space => {
                if self.current_word_start.is_none() {
                    // A repeated space is not part of the context; older words
                    // would no longer match the text before the caret.
                    self.physical_context.clear();
                    return None;
                }
                return self.finish_word();
            }
            PhysicalKey::Backspace => {
                self.backspace();
                return None;
            }
            PhysicalKey::Shift => return None,
            PhysicalKey::CapsLock | PhysicalKey::Control | PhysicalKey::Alt | PhysicalKey::Meta => {
                self.clear();
                return None;
            }
            _ => {}
        }

        let layout = self.source_layout?;
        let Some(character) = physical_english_character(event.key, event.shifted) else {
            self.clear();
            return None;
        };

        if self.physical_context.chars().count() >= MAX_CONTEXT_CHARACTERS {
            self.clear();
            return None;
        }
        if self.current_word_start.is_none() {
            self.current_word_start = Some(self.physical_context.len());
        }
        self.physical_context.push(character);
        self.source_layout = Some(layout);
        None
    }

    fn finish_word(&mut self) -> Option<WordSample> {
        let layout = self.source_layout?;
        let word_start = self.current_word_start.take()?;
        let physical_word = self.physical_context[word_start..].to_owned();
        if physical_word.is_empty() {
            return None;
        }
        self.physical_context.push(' ');
        Some(WordSample {
            physical_word,
            physical_context: self.physical_context.clone(),
            source_layout: layout,
        })
    }

    fn backspace(&mut self) {
        self.physical_context.pop();
        if self.physical_context.is_empty() {
            self.clear();
            return;
        }
        self.current_word_start = if self.physical_context.ends_with(' ') {
            None
        } else {
            Some(
                self.physical_context
                    .rfind(' ')
                    .map_or(0, |index| index + 1),
            )
        };
    }
}

pub fn evaluate(
    sample: &WordSample,
    policy: &AutoCorrectPolicy,
    mapping: Option<&[(char, char)]>,
) -> AutoDecision {
    evaluate_with_scorer(sample, policy, mapping, &SIGNED_NGRAM_V1)
}

fn evaluate_with_scorer<S: CandidateScorer + ?Sized>(
    sample: &WordSample,
    policy: &AutoCorrectPolicy,
    mapping: Option<&[(char, char)]>,
    scorer: &S,
) -> AutoDecision {
    let candidates = Candidates::new(sample, mapping);
    match decide(sample, policy, mapping, scorer, &candidates) {
        AutoDecision::Correct(correction) => AutoDecision::Correct(drop_source_language_prefix(
            correction,
            &candidates,
            policy,
            scorer,
            mapping,
        )),
        decision => decision,
    }
}

/// Earlier undecided words are rewritten together with the confident word
/// unless they clearly belong to the language they were typed in. The walk
/// back stops at the first word that is a known or deliberate source-language
/// token, or that the model reads as the source language by the full margin
/// (`ok ghbdsn` -> `ok привіт`, while `nfr f xb ,elt` -> `так а чи буде`).
fn drop_source_language_prefix<S: CandidateScorer + ?Sized>(
    mut correction: AutoCorrection,
    candidates: &Candidates,
    policy: &AutoCorrectPolicy,
    scorer: &S,
    mapping: Option<&[(char, char)]>,
) -> AutoCorrection {
    let source = correction.expected_source.as_str();
    let target = correction.replacement.as_str();
    let current_start = source.trim_end_matches(' ').rfind(' ').map_or(0, |i| i + 1);
    if current_start == 0 || source.chars().count() != target.chars().count() {
        return correction;
    }
    let mut target_start = previous_character_boundary(
        target,
        target.len(),
        source[current_start..].chars().count(),
    );

    let (minimum_coverage, minimum_advantage, _) = model_thresholds(policy.sensitivity);
    let mut start = current_start;
    while start > 0 {
        let previous_end = start - 1;
        let previous_start = source[..previous_end].rfind(' ').map_or(0, |i| i + 1);
        let word = &source[previous_start..previous_end];
        let target_previous_end = previous_character_boundary(target, target_start, 1);
        let target_previous_start =
            previous_character_boundary(target, target_previous_end, word.chars().count());
        if !word.is_empty() {
            let source_word = normalize_word(word);
            let target_word = normalize_word(&target[target_previous_start..target_previous_end]);
            let (physical, source_layout) = match candidates.source_language {
                Language::English => (Cow::Borrowed(source_word.as_ref()), InputLayout::English),
                Language::Ukrainian => (
                    Cow::Owned(match mapping {
                        Some(mapping) => {
                            convert_with_mapping(
                                &source_word,
                                Direction::UkrainianToEnglish,
                                mapping,
                            )
                            .text
                        }
                        None => convert(&source_word, Direction::UkrainianToEnglish).text,
                    }),
                    InputLayout::Ukrainian,
                ),
            };
            let deliberate_source = is_user_exception(policy, &source_word)
                || policy.triggers.iter().any(|rule| {
                    rule.action == TriggerAction::Keep && rule.matches(&physical, source_layout)
                })
                || known(candidates.source_language, &source_word)
                || (matches!(candidates.source_language, Language::English)
                    && (looks_like_deliberate_latin_identifier(word)
                        || looks_like_deliberate_latin_technical_token(word)));
            let evidence = scorer.compare(candidates.text_pair(&source_word, &target_word));
            let reads_as_source = evidence.source.coverage >= minimum_coverage
                && evidence.source.coverage - evidence.target.coverage >= minimum_advantage;
            if deliberate_source || reads_as_source {
                break;
            }
        }
        start = previous_start;
        target_start = target_previous_start;
    }

    if start == 0 {
        return correction;
    }
    remove_prefix(&mut correction.expected_source, start);
    remove_prefix(&mut correction.replacement, target_start);
    correction
}

/// Move by Unicode scalars while retaining UTF-8 byte boundaries. Callers have
/// already checked equal scalar counts and walk corresponding source spans.
fn previous_character_boundary(text: &str, end: usize, count: usize) -> usize {
    if count == 0 {
        return end;
    }
    text[..end]
        .char_indices()
        .rev()
        .nth(count - 1)
        .map_or(0, |(index, _)| index)
}

fn remove_prefix(text: &mut String, start: usize) {
    let remaining = text.len() - start;
    // Normal tracked contexts can reuse their buffers. A huge public sample
    // reduced to a short tail must not retain a huge allocation in the result.
    if text.capacity() > (MAX_CONTEXT_CHARACTERS * 4).max(remaining.saturating_mul(2)) {
        *text = text[start..].to_owned();
    } else {
        text.drain(..start);
    }
}

fn decide<S: CandidateScorer + ?Sized>(
    sample: &WordSample,
    policy: &AutoCorrectPolicy,
    mapping: Option<&[(char, char)]>,
    scorer: &S,
    candidates: &Candidates,
) -> AutoDecision {
    // A user exception is the most specific rule there is; no built-in trigger
    // may override it.
    if is_user_exception(policy, &normalize_word(candidates.source_word())) {
        return AutoDecision::Reset;
    }

    // Deterministic triggers win over the statistical scorer: they let short or
    // domain-specific sequences correct (or be preserved) without needing model
    // confidence.
    if let Some(decision) = trigger_decision(policy, sample, candidates) {
        return decision;
    }

    // A physical punctuation key can either be a letter in the other layout
    // (`,.` -> `бю`) or punctuation the user wants to keep. Score the
    // punctuation-preserving interpretation first, then fall back to the
    // ordinary whole-token conversion. This keeps `[ks,` -> `хліб`, while
    // allowing `Jkmuf,` -> `Ольга,`.
    let full_word_known = known(
        candidates.target_language,
        &normalize_word(candidates.target_word()),
    );
    if let Some(preserved) = Candidates::preserving_terminal_delimiter(sample, candidates, mapping)
    {
        // Do not turn a known whole word's last letter into punctuation, even
        // when its shorter stem is a word too: `oj,` is `щоб`, not `що,`.
        let preserved_word_known = known(
            preserved.target_language,
            &normalize_word(preserved.target_word()),
        );
        if !full_word_known
            && terminal_delimiter_is_likely(&preserved, policy, scorer)
            && delimiter_reads_better_than_final_letter(
                candidates,
                &preserved,
                preserved_word_known,
                scorer,
            )
        {
            if let AutoDecision::Correct(correction) =
                evaluate_candidates(&preserved, policy, scorer)
            {
                return AutoDecision::Correct(correction);
            }
        }
    }

    evaluate_candidates(candidates, policy, scorer)
}

fn evaluate_candidates<S: CandidateScorer + ?Sized>(
    candidates: &Candidates,
    policy: &AutoCorrectPolicy,
    scorer: &S,
) -> AutoDecision {
    let source_word = normalize_word(candidates.source_word());
    let target_word = normalize_word(candidates.target_word());
    if target_word.is_empty() || source_word == target_word {
        return AutoDecision::Reset;
    }

    if is_user_exception(policy, &source_word) {
        return AutoDecision::Reset;
    }

    let source_known = known(candidates.source_language, &source_word);
    let target_known = known(candidates.target_language, &target_word);
    if matches!(candidates.source_language, Language::English)
        && (looks_like_deliberate_latin_identifier(candidates.source_word())
            || looks_like_deliberate_latin_technical_token(candidates.source_word()))
        // Short all-caps/mixed-case tokens are especially ambiguous (VB/МИ).
        // A target dictionary hit must not override an intentional acronym.
        && (!target_known || source_word.chars().count() <= 3)
    {
        return AutoDecision::Reset;
    }
    // Measure the intended candidate, not the visible source token. On a
    // Ukrainian layout, physical letter keys such as `[];'\\,./` are ordinary
    // letters even though the same positions look like punctuation in English.
    let current_word_length = target_word.chars().count();
    let context_characters = candidates
        .target_context()
        .chars()
        .filter(|character| character.is_alphabetic())
        .count();

    let context_evidence = scorer.compare(candidates.context_pair());
    let source_model = context_evidence.source;
    let target_model = context_evidence.target;
    let advantage = context_evidence.advantage();
    let (minimum_coverage, minimum_advantage, minimum_characters) =
        model_thresholds(policy.sensitivity);
    let physical_punctuation_evidence = physical_layout_punctuation_evidence(
        candidates.source_context(),
        candidates.target_context(),
    );
    let physical_letter_target = matches!(candidates.target_language, Language::Ukrainian)
        && physical_punctuation_evidence > 0
        && candidates
            .target_word()
            .chars()
            .all(|character| character.is_alphabetic() || is_apostrophe(character));
    // The relaxed threshold exists for physical `[];'\\,./` keys becoming
    // Ukrainian letters. It must not run in reverse: otherwise ordinary
    // Ukrainian words such as `рубці` can be mistaken for punctuation-heavy
    // English gibberish such as `he,ws`.
    let base_required_advantage = if physical_letter_target {
        minimum_advantage / 2.0
    } else {
        minimum_advantage
    };
    // When both interpretations already look natural, the pair is a real
    // keyboard collision rather than a clear wrong-layout signal. Demand an
    // extra half-margin instead of changing text on a narrow win (`дупу`
    // versus the physically corresponding `lege` is a concrete example).
    let ambiguous_language_pair = !source_known
        && !target_known
        && source_model.coverage >= minimum_coverage
        && target_model.coverage >= minimum_coverage;
    let required_advantage = base_required_advantage
        + if ambiguous_language_pair {
            minimum_advantage / 2.0
        } else {
            0.0
        };
    // A dictionary hit stands in for the collision's extra half-margin, not for
    // the base margin: when the typed word already reads as natural text and the
    // model does not clearly prefer the other layout, both are real words
    // (`руку` versus `here`) and the typed one wins.
    let dictionary_collision = !physical_letter_target
        && source_model.coverage >= minimum_coverage
        && target_model.coverage >= minimum_coverage
        && advantage < base_required_advantage;
    // Evidence about this word alone cannot tell `db` from `ви` or `]]` from
    // `її`; such forms wait for context (`model_match`, the bigram look-ahead).
    let word_evidence_allowed = !(current_word_length <= 3
        && ((policy.defer_short_collisions
            && short_words::defers_alone(candidates.source_word(), candidates.source_language))
            || (matches!(candidates.target_language, Language::English)
                && !short_words::is_plain_english(candidates.target_word()))));
    let dictionary_match = word_evidence_allowed
        && current_word_length >= policy.min_word_length
        && target_known
        && !source_known
        && !dictionary_collision;
    // The n-gram model cannot judge two or three letters, whatever the floor
    // or the sensitivity: short words are decided by the dictionaries alone
    // (`pdf` is not `зва`, `Svg` is not `Імп`).
    let model_word_floor = policy.min_word_length.max(4);
    let model_match = !source_known
        && context_characters >= minimum_characters.max(model_word_floor)
        && target_model.grams >= 3
        && target_model.coverage >= minimum_coverage
        && advantage >= required_advantage;
    let physical_letter_model_match = word_evidence_allowed
        && !source_known
        && current_word_length >= model_word_floor
        && physical_letter_target
        && target_model.grams >= 3
        && target_model.coverage >= minimum_coverage
        && advantage >= -0.05;
    let name_evidence = scorer.compare(candidates.text_pair(&source_word, &target_word));
    let source_name_model = name_evidence.source;
    let target_name_model = name_evidence.target;
    let proper_name_model_match = word_evidence_allowed
        && !source_known
        && current_word_length >= model_word_floor
        && is_title_case_word(candidates.target_word())
        && target_name_model.grams >= 3
        && target_name_model.coverage >= minimum_coverage.min(0.22)
        && target_name_model.coverage - source_name_model.coverage >= required_advantage.min(0.07);
    let source_model_match = context_characters >= minimum_characters.max(policy.min_word_length)
        && source_model.grams >= 3
        && source_model.coverage >= minimum_coverage
        && source_model.coverage - target_model.coverage >= minimum_advantage;

    if dictionary_match || model_match || physical_letter_model_match || proper_name_model_match {
        return AutoDecision::Correct(AutoCorrection {
            expected_source: candidates.source_context().to_owned(),
            replacement: candidates.target_context().to_owned(),
            direction: candidates.direction,
        });
    }

    if (source_known && !target_known) || source_model_match {
        AutoDecision::Reset
    } else {
        AutoDecision::Continue
    }
}

enum CandidateWord<'a> {
    InContext(std::ops::Range<usize>),
    Separate(Cow<'a, str>),
}

struct CandidateText<'a> {
    word: CandidateWord<'a>,
    context: Cow<'a, str>,
}
impl<'a> CandidateText<'a> {
    fn borrowed(word: &'a str, context: &'a str) -> Self {
        Self {
            word: CandidateWord::Separate(Cow::Borrowed(word)),
            context: Cow::Borrowed(context),
        }
    }
    fn word(&self) -> &str {
        match &self.word {
            CandidateWord::InContext(range) => &self.context[range.clone()],
            CandidateWord::Separate(word) => word,
        }
    }
    fn converted(sample: &WordSample, mapping: Option<&[(char, char)]>) -> Self {
        let context = to_ukrainian(&sample.physical_context, mapping);
        let (body, boundary) = sample
            .physical_context
            .strip_suffix(' ')
            .map_or((sample.physical_context.as_str(), false), |body| {
                (body, true)
            });
        let word = if let Some(prefix) = body.strip_suffix(&sample.physical_word) {
            // All supported maps convert one scalar to one scalar. Byte widths
            // may differ, including a custom mapping of the final space.
            let start = context
                .char_indices()
                .nth(prefix.chars().count())
                .map_or(context.len(), |(index, _)| index);
            let end = context.len()
                - if boundary {
                    context.chars().last().map_or(0, char::len_utf8)
                } else {
                    0
                };
            CandidateWord::InContext(start..end)
        } else {
            // Public samples may carry a context unrelated to the current word.
            CandidateWord::Separate(Cow::Owned(to_ukrainian(&sample.physical_word, mapping)))
        };
        Self {
            word,
            context: Cow::Owned(context),
        }
    }
}

struct Candidates<'a> {
    source: CandidateText<'a>,
    target: CandidateText<'a>,
    direction: Direction,
    source_language: Language,
    target_language: Language,
}

impl<'a> Candidates<'a> {
    fn new(sample: &'a WordSample, mapping: Option<&[(char, char)]>) -> Self {
        let english = CandidateText::borrowed(&sample.physical_word, &sample.physical_context);
        let ukrainian = CandidateText::converted(sample, mapping);
        match sample.source_layout {
            InputLayout::English => Self {
                source: english,
                target: ukrainian,
                direction: Direction::EnglishToUkrainian,
                source_language: Language::English,
                target_language: Language::Ukrainian,
            },
            InputLayout::Ukrainian => Self {
                source: ukrainian,
                target: english,
                direction: Direction::UkrainianToEnglish,
                source_language: Language::Ukrainian,
                target_language: Language::English,
            },
        }
    }
    fn source_word(&self) -> &str {
        self.source.word()
    }
    fn target_word(&self) -> &str {
        self.target.word()
    }
    fn source_context(&self) -> &str {
        &self.source.context
    }
    fn target_context(&self) -> &str {
        &self.target.context
    }

    fn preserving_terminal_delimiter<'b>(
        sample: &WordSample,
        full: &'b Self,
        mapping: Option<&[(char, char)]>,
    ) -> Option<Candidates<'b>> {
        // If the same physical key is punctuation in the target layout too,
        // keep the ordinary physical conversion. The alternative exists for
        // punctuation-to-letter ambiguity such as `Jkmuf,` -> `Ольгаб`.
        if full
            .target_word()
            .chars()
            .last()
            .is_some_and(is_terminal_delimiter)
        {
            return None;
        }
        let stem = full.source_word().trim_end_matches(is_terminal_delimiter);
        let mut delimiters = &full.source_word()[stem.len()..];
        if delimiters.is_empty() {
            return None;
        }
        // Keep the longest known word before a run: its last physical period
        // can itself be a Ukrainian letter (`hjpevs...` -> `розумію..`).
        let mut probe = sample.physical_word.clone();
        for count in 1..=delimiters.chars().count() {
            probe.pop()?;
            let target = match sample.source_layout {
                InputLayout::English => to_ukrainian(&probe, mapping),
                InputLayout::Ukrainian => probe.clone(),
            };
            if known(full.target_language, &normalize_word(&target)) {
                let start = full.source_word().char_indices().rev().nth(count - 1)?.0;
                delimiters = &full.source_word()[start..];
                break;
            }
        }
        let mut physical_word = sample.physical_word.clone();
        for _ in delimiters.chars() {
            physical_word.pop()?;
        }
        if physical_word.is_empty() {
            return None;
        }

        let (physical_without_boundary, boundary) = sample
            .physical_context
            .strip_suffix(' ')
            .map_or((sample.physical_context.as_str(), ""), |context| {
                (context, " ")
            });
        let physical_prefix = physical_without_boundary.strip_suffix(&sample.physical_word)?;
        let physical_target_word = match sample.source_layout {
            InputLayout::English => to_ukrainian(&physical_word, mapping),
            InputLayout::Ukrainian => physical_word.clone(),
        };
        let physical_target_context = match sample.source_layout {
            InputLayout::English => {
                to_ukrainian(&format!("{physical_prefix}{physical_word}"), mapping)
            }
            InputLayout::Ukrainian => format!("{physical_prefix}{physical_word}"),
        };
        let target_word = format!("{physical_target_word}{delimiters}");
        let target_context = format!("{physical_target_context}{delimiters}{boundary}");

        Some(Candidates {
            source: CandidateText::borrowed(full.source_word(), full.source_context()),
            target: CandidateText {
                word: CandidateWord::Separate(Cow::Owned(target_word)),
                context: Cow::Owned(target_context),
            },
            direction: full.direction,
            source_language: full.source_language,
            target_language: full.target_language,
        })
    }

    fn context_pair(&self) -> CandidatePair<'_> {
        self.text_pair(self.source_context(), self.target_context())
    }

    fn text_pair<'b>(&self, source: &'b str, target: &'b str) -> CandidatePair<'b> {
        CandidatePair {
            source: LanguageText {
                language: self.source_language,
                text: source,
            },
            target: LanguageText {
                language: self.target_language,
                text: target,
            },
        }
    }
}

fn to_ukrainian(physical_english: &str, mapping: Option<&[(char, char)]>) -> String {
    match mapping {
        Some(mapping) => {
            convert_with_mapping(physical_english, Direction::EnglishToUkrainian, mapping).text
        }
        None => convert(physical_english, Direction::EnglishToUkrainian).text,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    Ukrainian,
}

#[derive(Debug, Clone, Copy)]
struct LanguageText<'a> {
    language: Language,
    text: &'a str,
}

#[derive(Debug, Clone, Copy)]
struct CandidatePair<'a> {
    source: LanguageText<'a>,
    target: LanguageText<'a>,
}

#[derive(Debug, Clone, Copy)]
struct PairEvidence {
    source: ModelEvidence,
    target: ModelEvidence,
}

impl PairEvidence {
    fn advantage(self) -> f32 {
        self.target.coverage - self.source.coverage
    }
}

trait CandidateScorer {
    fn compare(&self, pair: CandidatePair<'_>) -> PairEvidence;
}

/// Applies a matching deterministic trigger, if any. Triggers match the
/// layout-independent physical key sequence, either exactly or with a tiny
/// Punto-style positional wildcard, and either force a correction toward the
/// other layout or preserve the current text outright — bypassing the scorer's
/// confidence thresholds and `min_word_length`.
fn trigger_decision(
    policy: &AutoCorrectPolicy,
    sample: &WordSample,
    candidates: &Candidates,
) -> Option<AutoDecision> {
    if policy.triggers.is_empty() {
        return None;
    }
    let physical = normalize_physical(&sample.physical_word);
    if physical.is_empty() {
        return None;
    }
    // `Keep` is the precision-preserving outcome, so it wins over any `Correct`
    // rule that also matches, regardless of table order.
    let mut matching = policy
        .triggers
        .iter()
        .filter(|trigger| trigger.matches(&physical, sample.source_layout));
    let first = matching.next()?;
    let action = if first.action == TriggerAction::Keep
        || matching.any(|trigger| trigger.action == TriggerAction::Keep)
    {
        TriggerAction::Keep
    } else {
        TriggerAction::Correct
    };
    match action {
        TriggerAction::Keep => Some(AutoDecision::Reset),
        TriggerAction::Correct => {
            let source = normalize_word(candidates.source_word());
            let target = normalize_word(candidates.target_word());
            if target.is_empty() || source == target {
                return Some(AutoDecision::Reset);
            }
            Some(AutoDecision::Correct(AutoCorrection {
                expected_source: candidates.source_context().to_owned(),
                replacement: candidates.target_context().to_owned(),
                direction: candidates.direction,
            }))
        }
    }
}

fn is_user_exception(policy: &AutoCorrectPolicy, source_word: &str) -> bool {
    policy
        .exceptions
        .iter()
        .any(|exception| normalize_word(exception) == source_word)
}

fn known(language: Language, word: &str) -> bool {
    dictionary(language).contains(word)
}

/// Exact-match word list, parsed once per language into a hash set. The previous
/// implementation rescanned the embedded text on every call; keeping the set
/// behind `OnceLock` makes `known` O(1) and keeps the door open for much larger
/// dictionaries without regressing the per-keystroke hot path.
fn dictionary(language: Language) -> &'static HashSet<&'static str> {
    static ENGLISH: OnceLock<HashSet<&'static str>> = OnceLock::new();
    static UKRAINIAN: OnceLock<HashSet<&'static str>> = OnceLock::new();
    match language {
        Language::English => ENGLISH.get_or_init(|| ENGLISH_WORDS.lines().collect()),
        Language::Ukrainian => UKRAINIAN.get_or_init(|| UKRAINIAN_WORDS.lines().collect()),
    }
}

#[derive(Debug, Clone, Copy)]
struct ModelEvidence {
    coverage: f32,
    grams: usize,
}

struct NgramModel<'a> {
    bytes: &'a [u8],
}

static SIGNED_NGRAM_V1: NgramModel<'static> = NgramModel {
    bytes: LANGUAGE_MODEL,
};

/// Language-independent contribution of a single token: the raw signed evidence
/// sum (model score x n-gram weight), the maximum achievable magnitude, and the
/// n-gram count. Multiplying `raw` by the language sign reproduces the previous
/// per-language accumulation exactly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct TokenContribution {
    raw: i64,
    maximum: i64,
    grams: usize,
}

const TOKEN_CACHE_CAPACITY: usize = 1 << 16;

thread_local! {
    /// Per-token contribution cache for the embedded production model. The
    /// scorer re-reads the whole accumulated context on every word boundary;
    /// memoizing each token turns that repeated work into cheap hash lookups
    /// instead of thousands of binary searches over the 174k-entry model.
    static TOKEN_CONTRIBUTION: RefCell<token_cache::TokenCache> =
        RefCell::new(token_cache::TokenCache::default());
    static CONTEXT_SCORES: RefCell<score_state::ContextScores> =
        RefCell::new(score_state::ContextScores::default());
}

impl NgramModel<'_> {
    fn entry_count(&self) -> usize {
        u32::from_le_bytes(self.bytes[8..12].try_into().expect("model header")) as usize
    }

    fn key_at(&self, index: usize) -> u128 {
        let offset = MODEL_HEADER_SIZE + index * MODEL_ENTRY_SIZE;
        u128::from_le_bytes(
            self.bytes[offset..offset + 16]
                .try_into()
                .expect("model key"),
        )
    }

    fn score_at(&self, index: usize) -> i8 {
        let offset = MODEL_HEADER_SIZE + index * MODEL_ENTRY_SIZE + 16;
        self.bytes[offset] as i8
    }

    fn language_score(&self, key: u128) -> i8 {
        let mut start = 0usize;
        let mut end = self.entry_count();
        while start < end {
            let middle = start + (end - start) / 2;
            match self.key_at(middle).cmp(&key) {
                std::cmp::Ordering::Less => start = middle + 1,
                std::cmp::Ordering::Greater => end = middle,
                std::cmp::Ordering::Equal => return self.score_at(middle),
            }
        }
        0
    }

    fn score(&self, language: Language, text: &str) -> ModelEvidence {
        let language_sign = match language {
            Language::English => -1i64,
            Language::Ukrainian => 1i64,
        };
        let contribution = if std::ptr::eq(self.bytes.as_ptr(), LANGUAGE_MODEL.as_ptr()) {
            CONTEXT_SCORES.with(|cache| cache.borrow_mut().contribution(self, language, text))
        } else {
            self.text_contribution(text)
        };
        ModelEvidence {
            coverage: if contribution.maximum == 0 {
                0.0
            } else {
                (contribution.raw * language_sign) as f32 / contribution.maximum as f32
            },
            grams: contribution.grams,
        }
    }

    fn text_contribution(&self, text: &str) -> TokenContribution {
        let mut contribution = TokenContribution::default();
        for token in language_tokens(text) {
            let current = self.token_contribution(&token);
            contribution.raw += current.raw;
            contribution.maximum += current.maximum;
            contribution.grams += current.grams;
        }
        contribution
    }

    /// Computes (or reuses) a token's language-independent contribution. Only
    /// the embedded production model is cached: it is scored repeatedly across
    /// keystrokes and lives for the whole process, so its identity is stable.
    /// Alternate `.ngm` artifacts (candidate models under test) are scored
    /// one-shot and bypass the cache — that avoids keying on a byte address a
    /// dropped model's allocation could later reuse.
    fn token_contribution(&self, token: &str) -> TokenContribution {
        let cacheable = std::ptr::eq(self.bytes.as_ptr(), LANGUAGE_MODEL.as_ptr());
        if cacheable {
            if let Some(cached) = TOKEN_CONTRIBUTION.with(|cache| cache.borrow_mut().get(token)) {
                return cached;
            }
        }
        let mut raw = 0i64;
        let mut maximum = 0i64;
        let mut grams = 0usize;
        for_each_ngram(token, |gram, weight| {
            let weight = weight as i64;
            grams += 1;
            maximum += MODEL_MAX_STRENGTH * weight;
            raw += self.language_score(gram) as i64 * weight;
        });
        let contribution = TokenContribution {
            raw,
            maximum,
            grams,
        };
        if cacheable {
            TOKEN_CONTRIBUTION.with(|cache| {
                cache.borrow_mut().insert(token, contribution);
            });
        }
        contribution
    }

    #[cfg(test)]
    fn is_valid(&self) -> bool {
        if self.bytes.len() < MODEL_HEADER_SIZE || &self.bytes[..8] != MODEL_MAGIC {
            return false;
        }
        let count = self.entry_count();
        if MODEL_HEADER_SIZE.checked_add(count.saturating_mul(MODEL_ENTRY_SIZE))
            != Some(self.bytes.len())
        {
            return false;
        }
        let mut previous = None;
        for index in 0..count {
            let key = self.key_at(index);
            if self.score_at(index) == 0 || previous.is_some_and(|value| value >= key) {
                return false;
            }
            previous = Some(key);
        }
        true
    }
}

impl CandidateScorer for NgramModel<'_> {
    fn compare(&self, pair: CandidatePair<'_>) -> PairEvidence {
        PairEvidence {
            source: self.score(pair.source.language, pair.source.text),
            target: self.score(pair.target.language, pair.target.text),
        }
    }
}

#[cfg(test)]
fn language_likelihood(language: Language, text: &str) -> ModelEvidence {
    SIGNED_NGRAM_V1.score(language, text)
}

fn language_tokens(text: &str) -> impl Iterator<Item = Cow<'_, str>> {
    text.split_whitespace()
        .map(normalize_language_token)
        .filter(|token| !token.is_empty())
}

fn lowercase_owned(mut text: String) -> String {
    if text.is_ascii() {
        text.make_ascii_lowercase();
        text
    } else {
        match punto_trie::lowercase(&text) {
            Cow::Borrowed(_) => text,
            Cow::Owned(lower) => lower,
        }
    }
}

fn normalize_language_token(token: &str) -> Cow<'_, str> {
    if token
        .chars()
        .all(|c| (c.is_alphabetic() || c == '\'') && !matches!(c, '’' | 'ʼ'))
    {
        return punto_trie::lowercase(token);
    }
    Cow::Owned(lowercase_owned(
        token
            .chars()
            .filter(|character| character.is_alphabetic() || is_apostrophe(*character))
            .map(ascii_apostrophe)
            .collect(),
    ))
}

fn for_each_ngram(word: &str, mut visit: impl FnMut(u128, usize)) {
    let lower = punto_trie::lowercase(word);
    let count = lower.chars().count();
    let mut local = ['\0'; 66];
    let mut spill;
    let characters = if count <= local.len() - 2 {
        &mut local[..count + 2]
    } else {
        spill = vec!['\0'; count + 2];
        spill.as_mut_slice()
    };
    characters[0] = '^';
    for (index, character) in lower.chars().enumerate() {
        characters[index + 1] = character;
    }
    characters[count + 1] = '$';
    for size in MIN_NGRAM..=MAX_NGRAM {
        for gram in characters.windows(size) {
            visit(ngram_key(gram), size - 1);
        }
    }
}

fn ngram_key(characters: &[char]) -> u128 {
    characters
        .iter()
        .fold(characters.len() as u128, |key, character| {
            (key << 21) | (*character as u32 as u128)
        })
}

fn model_thresholds(sensitivity: Sensitivity) -> (f32, f32, usize) {
    match sensitivity {
        Sensitivity::Conservative => (0.28, 0.20, 4),
        Sensitivity::Balanced => (0.22, 0.13, 4),
        Sensitivity::Aggressive => (0.16, 0.07, 3),
    }
}

fn physical_layout_punctuation_evidence(source: &str, target: &str) -> usize {
    source
        .chars()
        .zip(target.chars())
        .filter(|(source, target)| source.is_alphabetic() != target.is_alphabetic())
        .count()
}

fn normalize_word(word: &str) -> Cow<'_, str> {
    let trimmed =
        word.trim_matches(|character: char| !character.is_alphabetic() || is_apostrophe(character));
    if !trimmed.contains(['’', 'ʼ']) {
        return punto_trie::lowercase(trimmed);
    }
    Cow::Owned(lowercase_owned(
        trimmed.chars().map(ascii_apostrophe).collect(),
    ))
}

/// ASCII `'`, the typographic `’` and macOS Ukrainian's modifier letter `ʼ`
/// (U+02BC, typed on the backslash key) all spell the same Ukrainian
/// apostrophe. The model and dictionaries are built with ASCII `'`.
fn is_apostrophe(character: char) -> bool {
    matches!(character, '\'' | '’' | 'ʼ')
}

fn ascii_apostrophe(character: char) -> char {
    if is_apostrophe(character) {
        '\''
    } else {
        character
    }
}

fn is_terminal_delimiter(character: char) -> bool {
    matches!(character, ',' | '.' | '!' | '?' | ':' | ';' | '…')
}

fn is_title_case_word(word: &str) -> bool {
    let mut letters = word.chars().filter(|character| character.is_alphabetic());
    letters.next().is_some_and(char::is_uppercase) && letters.all(char::is_lowercase)
}

fn looks_like_deliberate_latin_identifier(word: &str) -> bool {
    let token = word.trim_matches(|character: char| !character.is_alphabetic());
    if token.chars().count() < 2
        || !token
            .chars()
            .all(|character| character.is_ascii_alphabetic())
    {
        return false;
    }

    let all_uppercase = token
        .chars()
        .all(|character| character.is_ascii_uppercase());
    let internal_uppercase = token
        .chars()
        .skip(1)
        .any(|character| character.is_ascii_uppercase());
    let has_lowercase = token
        .chars()
        .any(|character| character.is_ascii_lowercase());
    all_uppercase || (internal_uppercase && has_lowercase)
}

fn looks_like_deliberate_latin_technical_token(word: &str) -> bool {
    if word.contains("://")
        || word.contains("::")
        || word.contains('_')
        || is_address_or_mention(word)
    {
        return true;
    }
    if word
        .char_indices()
        .any(|(index, character)| character == '/' && index > 0 && index + 1 < word.len())
    {
        return true;
    }

    let Some((stem, suffix)) = word.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem
            .chars()
            .any(|character| character.is_ascii_alphabetic())
        && matches!(
            suffix
                .trim_matches(|character: char| !character.is_ascii_alphabetic())
                .to_ascii_lowercase()
                .as_str(),
            "com"
                | "org"
                | "net"
                | "io"
                | "dev"
                | "app"
                | "rs"
                | "toml"
                | "json"
                | "yaml"
                | "yml"
                | "md"
                | "txt"
        )
}

/// `user@host` or a leading `@handle`. The Ukrainian double quote shares the
/// physical `@` key, so `@ghbdsn@` (a quoted word) is not technical.
fn is_address_or_mention(word: &str) -> bool {
    let characters: Vec<char> = word.chars().collect();
    let email = characters.windows(3).any(|window| {
        window[1] == '@' && window[0].is_alphanumeric() && window[2].is_alphanumeric()
    });
    let mention = characters.first() == Some(&'@')
        && characters.get(1).is_some_and(|c| c.is_alphanumeric())
        && characters.last() != Some(&'@');
    email || mention
}

fn terminal_delimiter_is_likely<S: CandidateScorer + ?Sized>(
    candidates: &Candidates,
    policy: &AutoCorrectPolicy,
    scorer: &S,
) -> bool {
    let source_word = normalize_word(candidates.source_word());
    let target_word = normalize_word(candidates.target_word());
    if target_word.chars().count() < policy.min_word_length
        || known(candidates.source_language, &source_word)
    {
        return false;
    }
    if known(candidates.target_language, &target_word) {
        return true;
    }

    let evidence = scorer.compare(candidates.text_pair(&source_word, &target_word));
    let target_model = evidence.target;
    let advantage = evidence.advantage();
    let (minimum_coverage, minimum_advantage, _) = model_thresholds(policy.sensitivity);
    if is_title_case_word(candidates.target_word()) {
        target_model.coverage >= minimum_coverage.min(0.22)
            && advantage >= minimum_advantage.min(0.07)
    } else {
        target_model.coverage >= minimum_coverage && advantage >= minimum_advantage
    }
}

/// A final physical `,` or `.` is either punctuation or the Ukrainian `б`/`ю`.
/// Plausibility of the shorter stem is not enough: keep the key as punctuation
/// only when the stem reads at least as naturally as the whole word
/// (`Ольга,` over `Ольгаб`, but `роблю` over `робл.`). The caller has already
/// ruled out a whole word that is itself in the dictionary.
fn delimiter_reads_better_than_final_letter<S: CandidateScorer + ?Sized>(
    full: &Candidates,
    preserved: &Candidates,
    preserved_word_known: bool,
    scorer: &S,
) -> bool {
    if preserved_word_known {
        return true;
    }
    let word_coverage = |candidates: &Candidates| {
        let source = normalize_word(candidates.source_word());
        let target = normalize_word(candidates.target_word());
        scorer
            .compare(candidates.text_pair(&source, &target))
            .target
            .coverage
    };
    word_coverage(preserved) >= word_coverage(full)
}

fn physical_english_character(key: PhysicalKey, shifted: bool) -> Option<char> {
    let letter = match key {
        PhysicalKey::KeyA => Some('a'),
        PhysicalKey::KeyB => Some('b'),
        PhysicalKey::KeyC => Some('c'),
        PhysicalKey::KeyD => Some('d'),
        PhysicalKey::KeyE => Some('e'),
        PhysicalKey::KeyF => Some('f'),
        PhysicalKey::KeyG => Some('g'),
        PhysicalKey::KeyH => Some('h'),
        PhysicalKey::KeyI => Some('i'),
        PhysicalKey::KeyJ => Some('j'),
        PhysicalKey::KeyK => Some('k'),
        PhysicalKey::KeyL => Some('l'),
        PhysicalKey::KeyM => Some('m'),
        PhysicalKey::KeyN => Some('n'),
        PhysicalKey::KeyO => Some('o'),
        PhysicalKey::KeyP => Some('p'),
        PhysicalKey::KeyQ => Some('q'),
        PhysicalKey::KeyR => Some('r'),
        PhysicalKey::KeyS => Some('s'),
        PhysicalKey::KeyT => Some('t'),
        PhysicalKey::KeyU => Some('u'),
        PhysicalKey::KeyV => Some('v'),
        PhysicalKey::KeyW => Some('w'),
        PhysicalKey::KeyX => Some('x'),
        PhysicalKey::KeyY => Some('y'),
        PhysicalKey::KeyZ => Some('z'),
        _ => None,
    };
    if let Some(letter) = letter {
        return Some(if shifted {
            letter.to_ascii_uppercase()
        } else {
            letter
        });
    }

    // Number-row symbols are punctuation in both layouts (`!`, `(`, or the
    // Ukrainian `"№;:?` positions), so they belong to the word they end or
    // open. A bare digit is not part of a word: `h264` and `mp3` stay
    // technical text, and tracking ends there as before.
    let number_row = match key {
        PhysicalKey::Digit1 => Some('!'),
        PhysicalKey::Digit2 => Some('@'),
        PhysicalKey::Digit3 => Some('#'),
        PhysicalKey::Digit4 => Some('$'),
        PhysicalKey::Digit5 => Some('%'),
        PhysicalKey::Digit6 => Some('^'),
        PhysicalKey::Digit7 => Some('&'),
        PhysicalKey::Digit8 => Some('*'),
        PhysicalKey::Digit9 => Some('('),
        PhysicalKey::Digit0 => Some(')'),
        _ => None,
    };
    if let Some(symbol) = number_row {
        return shifted.then_some(symbol);
    }
    if key == PhysicalKey::Minus {
        // A hyphen joins `будь-який`; `_` marks the token as technical.
        return Some(if shifted { '_' } else { '-' });
    }

    let character = match key {
        PhysicalKey::Backquote => '`',
        PhysicalKey::BracketLeft => '[',
        PhysicalKey::BracketRight => ']',
        PhysicalKey::Backslash => '\\',
        PhysicalKey::Semicolon => ';',
        PhysicalKey::Quote => '\'',
        PhysicalKey::Comma => ',',
        PhysicalKey::Period => '.',
        PhysicalKey::Slash => '/',
        _ => return None,
    };
    Some(if shifted {
        match character {
            '`' => '~',
            '[' => '{',
            ']' => '}',
            '\\' => '|',
            ';' => ':',
            '\'' => '"',
            ',' => '<',
            '.' => '>',
            '/' => '?',
            _ => character,
        }
    } else {
        character
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct RecordingTargetScorer {
        pairs: RefCell<Vec<(String, String)>>,
    }

    impl CandidateScorer for RecordingTargetScorer {
        fn compare(&self, pair: CandidatePair<'_>) -> PairEvidence {
            self.pairs
                .borrow_mut()
                .push((pair.source.text.to_owned(), pair.target.text.to_owned()));
            PairEvidence {
                source: ModelEvidence {
                    coverage: 0.0,
                    grams: 8,
                },
                target: ModelEvidence {
                    coverage: 0.9,
                    grams: 8,
                },
            }
        }
    }

    fn evaluate(sample: &WordSample, policy: &AutoCorrectPolicy) -> AutoDecision {
        super::evaluate(sample, policy, None)
    }

    #[test]
    fn known_whole_word_wins_over_stem_plus_punctuation() {
        let policy = AutoCorrectPolicy {
            min_word_length: 2,
            ..AutoCorrectPolicy::default()
        };
        for (typed, expected) in [
            // `щоб`, not `що,`: both are words, and the whole one was typed.
            ("oj,", "щоб "),
            ("nj.", "тою "),
            ("ys;", "ніж "),
            ("yt.", "нею "),
            // `такб` is not a word, so the comma stays a comma.
            ("nfr,", "так, "),
            ("Jkmuf,", "Ольга, "),
        ] {
            let sample = WordSample::new(typed, format!("{typed} "), InputLayout::English);
            match evaluate(&sample, &policy) {
                AutoDecision::Correct(correction) => {
                    assert_eq!(correction.replacement, expected, "{typed}")
                }
                decision => panic!("{typed} should be corrected, got {decision:?}"),
            }
        }
    }

    fn sample(physical_word: &str, source_layout: InputLayout) -> WordSample {
        WordSample {
            physical_word: physical_word.to_owned(),
            physical_context: physical_word.to_owned(),
            source_layout,
        }
    }

    fn context_sample(
        physical_word: &str,
        physical_context: &str,
        source_layout: InputLayout,
    ) -> WordSample {
        WordSample {
            physical_word: physical_word.to_owned(),
            physical_context: physical_context.to_owned(),
            source_layout,
        }
    }

    fn correction(decision: AutoDecision) -> AutoCorrection {
        match decision {
            AutoDecision::Correct(correction) => correction,
            other => panic!("expected correction, got {other:?}"),
        }
    }

    #[test]
    fn injected_pairwise_scorer_can_drive_an_unknown_candidate() {
        let scorer = RecordingTargetScorer::default();
        let correction = correction(evaluate_with_scorer(
            &sample("zzzz", InputLayout::English),
            &AutoCorrectPolicy::default(),
            None,
            &scorer,
        ));

        assert_eq!(correction.expected_source, "zzzz");
        assert_eq!(correction.replacement, "яяяя");
        assert_eq!(correction.direction, Direction::EnglishToUkrainian);
        assert_eq!(scorer.pairs.borrow().len(), 2);
    }

    #[test]
    fn terminal_delimiter_branch_uses_the_injected_scorer() {
        let scorer = RecordingTargetScorer::default();
        let correction = correction(evaluate_with_scorer(
            &context_sample("zzzz,", "zzzz, ", InputLayout::English),
            &AutoCorrectPolicy::default(),
            None,
            &scorer,
        ));

        assert_eq!(correction.expected_source, "zzzz, ");
        assert_eq!(correction.replacement, "яяяя, ");
        assert_eq!(correction.direction, Direction::EnglishToUkrainian);
        let pairs = scorer.pairs.borrow();
        assert_eq!(pairs[0], ("zzzz".to_owned(), "яяяя".to_owned()));
        // The whole word with a final `б` is scored against the punctuation stem.
        assert!(
            pairs
                .iter()
                .any(|pair| pair == &("zzzz".to_owned(), "яяяяб".to_owned()))
        );
        assert!(
            pairs
                .iter()
                .any(|pair| pair == &("zzzz, ".to_owned(), "яяяя, ".to_owned()))
        );
    }

    #[test]
    fn recognizes_mistyped_ukrainian_greeting() {
        let correction = correction(evaluate(
            &sample("ghbdsn", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "ghbdsn");
        assert_eq!(correction.replacement, "привіт");
        assert_eq!(correction.direction, Direction::EnglishToUkrainian);
    }

    #[test]
    fn recognizes_mistyped_ukrainian_word_with_bracket_key() {
        let correction = correction(evaluate(
            &sample("pf[sl", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "pf[sl");
        assert_eq!(correction.replacement, "захід");
        assert_eq!(correction.direction, Direction::EnglishToUkrainian);
    }

    #[test]
    fn candidate_generation_uses_an_injected_physical_mapping() {
        let mapping = [
            ('a', 'п'),
            ('b', 'р'),
            ('c', 'и'),
            ('d', 'в'),
            ('e', 'і'),
            ('f', 'т'),
            (',', 'б'),
        ];
        let correction = correction(super::evaluate(
            &context_sample("abcdef,", "abcdef, ", InputLayout::English),
            &AutoCorrectPolicy::default(),
            Some(&mapping),
        ));

        assert_eq!(correction.expected_source, "abcdef, ");
        assert_eq!(correction.replacement, "привіт, ");
    }

    #[test]
    fn recognizes_mistyped_english_greeting() {
        let correction = correction(evaluate(
            &sample("hello", InputLayout::Ukrainian),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "руддщ");
        assert_eq!(correction.replacement, "hello");
        assert_eq!(correction.direction, Direction::UkrainianToEnglish);
    }

    #[test]
    fn recognizes_mistyped_proper_names_in_both_directions() {
        for (physical, layout, expected_source, expected_replacement) in [
            ("Jkmuf", InputLayout::English, "Jkmuf", "Ольга"),
            ("Gjlsz", InputLayout::English, "Gjlsz", "Подія"),
            ("Hj,jnf", InputLayout::English, "Hj,jnf", "Робота"),
            ("Olha", InputLayout::Ukrainian, "Щдрф", "Olha"),
        ] {
            let correction = correction(evaluate(
                &sample(physical, layout),
                &AutoCorrectPolicy::default(),
            ));
            assert_eq!(correction.expected_source, expected_source);
            assert_eq!(correction.replacement, expected_replacement);
        }
    }

    #[test]
    fn preserves_terminal_punctuation_when_it_is_more_likely_than_a_layout_letter() {
        for (physical, layout, expected_source, expected_replacement) in [
            ("Jkmuf,", InputLayout::English, "Jkmuf, ", "Ольга, "),
            (
                "ghbdsn...",
                InputLayout::English,
                "ghbdsn... ",
                "привіт... ",
            ),
            ("ghbdsn?", InputLayout::English, "ghbdsn? ", "привіт, "),
            (
                "hjpevs...",
                InputLayout::English,
                "hjpevs... ",
                "розумію.. ",
            ),
            ("Jkmuf.", InputLayout::English, "Jkmuf. ", "Ольга. "),
            ("Olha?", InputLayout::Ukrainian, "Щдрф, ", "Olha? "),
            ("Olha/", InputLayout::Ukrainian, "Щдрф. ", "Olha. "),
            ("Olha,", InputLayout::Ukrainian, "Щдрфб ", "Olha, "),
            ("Olha.", InputLayout::Ukrainian, "Щдрфю ", "Olha. "),
        ] {
            let correction = correction(evaluate(
                &context_sample(physical, &format!("{physical} "), layout),
                &AutoCorrectPolicy::default(),
            ));
            assert_eq!(correction.expected_source, expected_source);
            assert_eq!(correction.replacement, expected_replacement);
        }
    }

    #[test]
    fn keeps_terminal_physical_punctuation_as_a_letter_when_that_forms_a_word() {
        let correction = correction(evaluate(
            &sample("[ks,", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "[ks,");
        assert_eq!(correction.replacement, "хліб");
    }

    #[test]
    fn keeps_plausible_native_ukrainian_keyboard_collisions() {
        for (physical, visible) in [
            ("he,ws", "рубці"),
            ("lege", "дупу"),
            ("heis]", "рушії"),
            ("[ensh", "хутір"),
        ] {
            assert!(
                !matches!(
                    evaluate(
                        &sample(physical, InputLayout::Ukrainian),
                        &AutoCorrectPolicy::default()
                    ),
                    AutoDecision::Correct(_)
                ),
                "native Ukrainian word {visible:?} must not be corrected"
            );
        }
    }

    #[test]
    fn ngram_model_recognizes_words_missing_from_dictionary() {
        for (physical, expected) in [
            ("lfdfq", "давай"),
            ("gthtdshbvj", "перевіримо"),
            ("xjve", "чому"),
        ] {
            let correction = correction(evaluate(
                &sample(physical, InputLayout::English),
                &AutoCorrectPolicy::default(),
            ));
            assert_eq!(correction.replacement, expected);
        }
    }

    #[test]
    fn recognizes_reported_mixed_entry_mode_ukrainian_start() {
        for source in ["entry", "mode", "quite"] {
            assert_eq!(
                evaluate(
                    &sample(source, InputLayout::English),
                    &AutoCorrectPolicy::default()
                ),
                AutoDecision::Reset,
                "recognized English must end its language segment: {source}"
            );
        }

        let correction = correction(evaluate(
            &sample("idblrj", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "idblrj");
        assert_eq!(correction.replacement, "швидко");
        assert_eq!(correction.direction, Direction::EnglishToUkrainian);
    }

    #[test]
    fn tracker_ends_the_english_segment_before_reported_ukrainian_input() {
        let mut tracker = AutoWordTracker::default();
        let mut final_decision = AutoDecision::Continue;

        for character in "entry mode is quite idblrj ".chars() {
            if character != ' ' && tracker.needs_layout_check() {
                tracker.set_source_layout(Some(InputLayout::English));
            }
            let key = if character == ' ' {
                PhysicalKey::Space
            } else {
                PhysicalKey::from_ascii_letter(character)
                    .expect("test phrase uses supported physical keys")
                    .0
            };
            if let Some(sample) = tracker.observe(PhysicalKeyEvent {
                key,
                shifted: false,
            }) {
                final_decision = evaluate(&sample, &AutoCorrectPolicy::default());
                if final_decision == AutoDecision::Reset {
                    tracker.clear();
                }
            }
        }

        let correction = correction(final_decision);
        assert_eq!(correction.expected_source, "idblrj ");
        assert_eq!(correction.replacement, "швидко ");
    }

    #[test]
    fn continuous_fast_ukrainian_segment_remains_correctable_at_its_last_boundary() {
        let correction = correction(evaluate(
            &context_sample("ghj", "idblrj vf' dbghfdkznb ghj ", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "idblrj vf' dbghfdkznb ghj ");
        assert_eq!(correction.replacement, "швидко має виправляти про ");
    }

    #[test]
    fn corrects_the_accumulated_prefix_when_confidence_becomes_high() {
        let correction = correction(evaluate(
            &context_sample(",elt", "nfr f xb ,elt ", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "nfr f xb ,elt ");
        assert_eq!(correction.replacement, "так а чи буде ");
    }

    #[test]
    fn converts_reported_physical_punctuation_as_ukrainian_letters() {
        let correction = correction(evaluate(
            &context_sample(",'.", ",j ]] ';b [e.v,f ,'. ,'. ", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, ",j ]] ';b [e.v,f ,'. ,'. ");
        assert_eq!(correction.replacement, "бо її єжи хуюмба бєю бєю ");
    }

    #[test]
    fn later_confidence_resolves_a_consistent_ambiguous_prefix() {
        let correction = correction(evaluate(
            &context_sample("dvsnb", "nb dvsnb ", InputLayout::English),
            &AutoCorrectPolicy::default(),
        ));

        assert_eq!(correction.expected_source, "nb dvsnb ");
        assert_eq!(correction.replacement, "ти вміти ");
    }

    #[test]
    fn leaves_valid_words_exceptions_and_technical_text_alone() {
        assert_eq!(
            evaluate(
                &sample("hello", InputLayout::English),
                &AutoCorrectPolicy::default()
            ),
            AutoDecision::Reset
        );
        assert_eq!(
            evaluate(
                &sample("ghbdsn", InputLayout::English),
                &AutoCorrectPolicy {
                    exceptions: vec!["ghbdsn".to_owned()],
                    ..AutoCorrectPolicy::default()
                }
            ),
            AutoDecision::Reset
        );
        for source in [
            "github",
            "codex",
            "dmytro",
            "Codex",
            "Dmytro",
            "Rust",
            "Apple",
            "Windows",
            "println",
            "github.com",
            "src/main.rs",
            "https://example.com",
        ] {
            assert!(!matches!(
                evaluate(
                    &sample(source, InputLayout::English),
                    &AutoCorrectPolicy::default()
                ),
                AutoDecision::Correct(_)
            ));
        }
        for source in ["FAANG", "SaaS", "NASDAQ", "iPhone", "ServiceNow"] {
            assert_eq!(
                evaluate(
                    &sample(source, InputLayout::English),
                    &AutoCorrectPolicy::default()
                ),
                AutoDecision::Reset,
                "deliberate Latin identifier must end the source-language segment: {source}"
            );
        }
        for source in ["github.com", "src/main.rs", "https://example.com"] {
            assert_eq!(
                evaluate(
                    &sample(source, InputLayout::English),
                    &AutoCorrectPolicy::default()
                ),
                AutoDecision::Reset,
                "technical token must end the source-language segment: {source}"
            );
        }
    }

    #[test]
    fn language_model_prefers_natural_target_text() {
        let source = language_likelihood(Language::English, "nfr f xb ,elt");
        let target = language_likelihood(Language::Ukrainian, "так а чи буде");

        assert!(target.coverage >= 0.28);
        assert!(target.coverage - source.coverage >= 0.20);
    }

    #[test]
    fn embedded_model_is_a_large_language_tagged_ngram_index() {
        let model = NgramModel {
            bytes: LANGUAGE_MODEL,
        };

        assert!(model.is_valid());
        assert_eq!(model.entry_count(), 173_964);
        assert!(model.language_score(ngram_key(&['^', 't', 'h'])) < 0);
        assert!(model.language_score(ngram_key(&['^', 'п', 'р'])) > 0);
        assert!(
            !LANGUAGE_MODEL
                .windows("перевіримо".len())
                .any(|window| window == "перевіримо".as_bytes())
        );
    }

    #[test]
    fn extracted_ngrams_fall_directly_into_their_language() {
        for text in ["configuration", "accessibility", "keyboard", "language"] {
            let english = language_likelihood(Language::English, text);
            let ukrainian = language_likelihood(Language::Ukrainian, text);
            assert!(english.coverage > 0.20, "weak English evidence for {text}");
            assert!(
                english.coverage > ukrainian.coverage,
                "misclassified English token {text}"
            );
        }

        for text in ["налаштування", "доступність", "клавіатура", "перемикання"]
        {
            let english = language_likelihood(Language::English, text);
            let ukrainian = language_likelihood(Language::Ukrainian, text);
            assert!(
                ukrainian.coverage > 0.20,
                "weak Ukrainian evidence for {text}"
            );
            assert!(
                ukrainian.coverage > english.coverage,
                "misclassified Ukrainian token {text}"
            );
        }
    }

    #[test]
    fn tracker_accumulates_words_from_the_input_boundary() {
        let mut tracker = AutoWordTracker::default();
        tracker.set_source_layout(Some(InputLayout::English));
        for key in [PhysicalKey::KeyN, PhysicalKey::KeyF, PhysicalKey::KeyR] {
            assert!(
                tracker
                    .observe(PhysicalKeyEvent {
                        key,
                        shifted: false,
                    })
                    .is_none()
            );
        }

        let first = tracker
            .observe(PhysicalKeyEvent {
                key: PhysicalKey::Space,
                shifted: false,
            })
            .unwrap();
        assert_eq!(first.physical_word, "nfr");
        assert_eq!(first.physical_context, "nfr ");

        for key in [PhysicalKey::KeyF, PhysicalKey::KeyX, PhysicalKey::KeyB] {
            tracker.observe(PhysicalKeyEvent {
                key,
                shifted: false,
            });
        }
        let second = tracker
            .observe(PhysicalKeyEvent {
                key: PhysicalKey::Space,
                shifted: false,
            })
            .unwrap();
        assert_eq!(second.physical_word, "fxb");
        assert_eq!(second.physical_context, "nfr fxb ");
    }

    #[test]
    fn tracker_clears_on_navigation_and_layout_changes() {
        let mut tracker = AutoWordTracker::default();
        tracker.set_source_layout(Some(InputLayout::English));
        tracker.observe(PhysicalKeyEvent {
            key: PhysicalKey::KeyA,
            shifted: false,
        });
        tracker.observe(PhysicalKeyEvent {
            key: PhysicalKey::Unsupported,
            shifted: false,
        });
        assert!(tracker.needs_layout_check());

        tracker.set_source_layout(Some(InputLayout::English));
        tracker.observe(PhysicalKeyEvent {
            key: PhysicalKey::KeyA,
            shifted: false,
        });
        tracker.set_source_layout(Some(InputLayout::Ukrainian));
        assert!(tracker.needs_layout_check());
    }

    #[test]
    fn tracker_clears_on_blocking_modifiers_and_recovers() {
        for modifier in [
            PhysicalKey::CapsLock,
            PhysicalKey::Control,
            PhysicalKey::Alt,
            PhysicalKey::Meta,
        ] {
            let mut tracker = AutoWordTracker::default();
            tracker.set_source_layout(Some(InputLayout::English));
            tracker.observe(PhysicalKeyEvent {
                key: PhysicalKey::KeyA,
                shifted: false,
            });
            tracker.observe(PhysicalKeyEvent {
                key: modifier,
                shifted: false,
            });
            assert!(tracker.needs_layout_check(), "modifier: {modifier:?}");

            tracker.set_source_layout(Some(InputLayout::English));
            for key in [PhysicalKey::KeyN, PhysicalKey::KeyF, PhysicalKey::KeyR] {
                tracker.observe(PhysicalKeyEvent {
                    key,
                    shifted: false,
                });
            }
            let sample = tracker
                .observe(PhysicalKeyEvent {
                    key: PhysicalKey::Space,
                    shifted: false,
                })
                .expect("the first clean word after a modifier must be captured");
            assert_eq!(sample.physical_word, "nfr");
            assert_eq!(sample.physical_context, "nfr ");
        }
    }

    #[test]
    fn physical_punctuation_supports_ukrainian_letters() {
        for (key, character) in [
            (PhysicalKey::BracketLeft, '['),
            (PhysicalKey::BracketRight, ']'),
            (PhysicalKey::Semicolon, ';'),
            (PhysicalKey::Quote, '\''),
            (PhysicalKey::Backslash, '\\'),
            (PhysicalKey::Comma, ','),
            (PhysicalKey::Period, '.'),
            (PhysicalKey::Slash, '/'),
        ] {
            assert_eq!(physical_english_character(key, false), Some(character));
        }
    }

    #[test]
    fn correct_trigger_overrides_model_abstention_on_short_words() {
        let policy = AutoCorrectPolicy {
            triggers: vec![Trigger::new("zzz", TriggerAction::Correct)],
            ..AutoCorrectPolicy::default()
        };
        let correction = correction(super::evaluate(
            &sample("zzz", InputLayout::English),
            &policy,
            None,
        ));
        assert_eq!(correction.expected_source, "zzz");
        assert_eq!(correction.replacement, "яяя");
        assert_eq!(correction.direction, Direction::EnglishToUkrainian);
    }

    #[test]
    fn keep_trigger_suppresses_a_correction_the_model_would_make() {
        let policy = AutoCorrectPolicy {
            triggers: vec![Trigger::new("ghbdsn", TriggerAction::Keep)],
            ..AutoCorrectPolicy::default()
        };
        assert_eq!(
            super::evaluate(&sample("ghbdsn", InputLayout::English), &policy, None),
            AutoDecision::Reset
        );
    }

    #[test]
    fn correct_trigger_does_not_fire_on_the_already_correct_layout() {
        // The same physical keys `ghbdsn` already type "привіт" on a Ukrainian
        // layout. A Correct trigger authored for the English layout must not
        // fire there and turn the correct Ukrainian word back into Latin.
        let policy = AutoCorrectPolicy {
            triggers: vec![Trigger::new("ghbdsn", TriggerAction::Correct)],
            ..AutoCorrectPolicy::default()
        };
        assert!(!matches!(
            super::evaluate(&sample("ghbdsn", InputLayout::Ukrainian), &policy, None),
            AutoDecision::Correct(_)
        ));
    }

    #[test]
    fn triggers_match_the_physical_sequence_case_insensitively() {
        let policy = AutoCorrectPolicy {
            triggers: vec![Trigger::new("ghbdsn", TriggerAction::Correct)],
            ..AutoCorrectPolicy::default()
        };
        assert!(matches!(
            super::evaluate(&sample("Ghbdsn", InputLayout::English), &policy, None),
            AutoDecision::Correct(_)
        ));
    }

    #[test]
    fn wildcard_trigger_can_force_a_punto_style_any_position_rule() {
        let policy = AutoCorrectPolicy {
            triggers: vec![Trigger::for_source_layout(
                "*zzz*",
                TriggerAction::Correct,
                InputLayout::English,
            )],
            ..AutoCorrectPolicy::default()
        };
        let correction = correction(super::evaluate(
            &sample("azzzb", InputLayout::English),
            &policy,
            None,
        ));

        assert_eq!(correction.expected_source, "azzzb");
        assert_eq!(correction.replacement, "фяяяи");
        assert_eq!(correction.direction, Direction::EnglishToUkrainian);
    }

    #[test]
    fn builtin_correct_triggers_are_genuinely_wrong_layout() {
        for trigger in crate::triggers::builtin_triggers() {
            if trigger.action != TriggerAction::Correct {
                continue;
            }
            // The intended text must read better than what the keys typed
            // on the rule's own layout.
            let ukrainian = to_ukrainian(&trigger.physical, None);
            let as_english = language_likelihood(Language::English, &trigger.physical);
            let as_ukrainian = language_likelihood(Language::Ukrainian, &ukrainian);
            let (typed, intended) = match trigger.source_layout {
                InputLayout::English => (as_english, as_ukrainian),
                InputLayout::Ukrainian => (as_ukrainian, as_english),
            };
            assert!(
                intended.coverage > typed.coverage,
                "built-in trigger {:?} ({:?}) is not clearly a wrong-layout word (typed={:.3} intended={:.3})",
                trigger.physical,
                trigger.source_layout,
                typed.coverage,
                intended.coverage
            );
        }
    }

    fn production_policy() -> AutoCorrectPolicy {
        AutoCorrectPolicy {
            triggers: crate::triggers::builtin_triggers(),
            ..AutoCorrectPolicy::default()
        }
    }

    /// Types `keys` through the tracker exactly as a keyboard would, then
    /// evaluates the word completed by the final Space.
    fn typed(layout: InputLayout, keys: &[(PhysicalKey, bool)]) -> Option<AutoDecision> {
        let mut tracker = AutoWordTracker::default();
        let mut decision = None;
        for &(key, shifted) in keys {
            if tracker.needs_layout_check() && AutoWordTracker::can_begin(key) {
                tracker.set_source_layout(Some(layout));
            }
            if let Some(sample) = tracker.observe(PhysicalKeyEvent { key, shifted }) {
                decision = Some(evaluate(&sample, &production_policy()));
            }
        }
        decision
    }

    fn letters(word: &str) -> Vec<(PhysicalKey, bool)> {
        word.chars()
            .map(|character| {
                PhysicalKey::from_ascii_letter(character).expect("test words use letter keys")
            })
            .collect()
    }

    fn keys(parts: &[&[(PhysicalKey, bool)]]) -> Vec<(PhysicalKey, bool)> {
        parts.concat()
    }

    #[test]
    fn modifier_and_typographic_apostrophes_score_like_ascii() {
        // macOS "Ukrainian" (Ukrainian-PC) types U+02BC on the backslash key
        // and ґ on backquote; the model and dictionaries use ASCII `'`.
        let english = "qwertyuiop[]asdfghjkl;'zxcvbnm,./\\`";
        let ukrainian_pc = "йцукенгшщзхїфівапролджєячсмитьбю.ʼґ";
        let mapping: Vec<(char, char)> = english.chars().zip(ukrainian_pc.chars()).collect();
        for (physical, intended) in [("g\\znm", "пʼять"), ("v\\zcj", "мʼясо")] {
            let correction = correction(super::evaluate(
                &context_sample(physical, &format!("{physical} "), InputLayout::English),
                &production_policy(),
                Some(&mapping),
            ));
            // The layout's own apostrophe is what gets typed back.
            assert_eq!(correction.replacement, format!("{intended} "));
        }
        let ascii = language_likelihood(Language::Ukrainian, "п'ять");
        for apostrophe in ['ʼ', '’'] {
            let other = language_likelihood(Language::Ukrainian, &format!("п{apostrophe}ять"));
            assert_eq!(other.coverage, ascii.coverage, "{apostrophe:?}");
        }
    }

    #[test]
    fn typed_number_row_punctuation_reaches_the_engine() {
        use PhysicalKey::*;
        let space = [(Space, false)];
        for (layout, typed_keys, replacement) in [
            // Shift+1 is `!` on both layouts.
            (
                InputLayout::English,
                keys(&[&letters("ghbdsn"), &[(Digit1, true)], &space]),
                "привіт! ",
            ),
            // Ukrainian `?` is Shift+7.
            (
                InputLayout::English,
                keys(&[&letters("ghbdsn"), &[(Digit7, true)], &space]),
                "привіт? ",
            ),
            // Ukrainian `"` is Shift+2.
            (
                InputLayout::English,
                keys(&[
                    &[(Digit2, true)],
                    &letters("ghbdsn"),
                    &[(Digit2, true)],
                    &space,
                ]),
                "\"привіт\" ",
            ),
            (
                InputLayout::English,
                keys(&[
                    &[(Digit9, true)],
                    &letters("ghbdsn"),
                    &[(Digit0, true)],
                    &space,
                ]),
                "(привіт) ",
            ),
            // A hyphen keeps one word: `будь-який`.
            (
                InputLayout::English,
                keys(&[
                    &[(Comma, false)],
                    &letters("elm"),
                    &[(Minus, false)],
                    &letters("zrbq"),
                    &space,
                ]),
                "будь-який ",
            ),
            (
                InputLayout::Ukrainian,
                keys(&[&letters("hello"), &[(Digit1, true)], &space]),
                "hello! ",
            ),
        ] {
            let decision = typed(layout, &typed_keys);
            let Some(AutoDecision::Correct(correction)) = decision else {
                panic!("{replacement:?} was not corrected: {decision:?}");
            };
            assert_eq!(correction.replacement, replacement);
        }
    }

    #[test]
    fn typed_digits_still_end_tracking_as_technical_text() {
        use PhysicalKey::*;
        // `h264`, `mp3`, `v2`: an unshifted digit is not part of a word.
        let decision = typed(
            InputLayout::English,
            &keys(&[&letters("ghbdsn"), &[(Digit2, false)], &[(Space, false)]]),
        );
        assert_eq!(decision, None);
    }

    #[test]
    fn mentions_and_addresses_stay_technical_while_quotes_do_not() {
        for source in ["@dmytro", "user@example.com"] {
            assert!(
                !matches!(
                    evaluate(
                        &context_sample(source, &format!("{source} "), InputLayout::English),
                        &production_policy()
                    ),
                    AutoDecision::Correct(_)
                ),
                "{source:?} must not be corrected"
            );
        }
    }

    #[test]
    fn user_exceptions_override_builtin_correct_triggers() {
        let policy = AutoCorrectPolicy {
            exceptions: vec!["ghbdsn".to_owned()],
            ..production_policy()
        };
        assert_eq!(
            evaluate(&sample("ghbdsn", InputLayout::English), &policy),
            AutoDecision::Reset
        );
    }

    #[test]
    fn keep_triggers_win_over_broader_correct_triggers_listed_first() {
        let policy = AutoCorrectPolicy {
            triggers: vec![
                Trigger::new("*ghb*", TriggerAction::Correct),
                Trigger::new("ghbdsn", TriggerAction::Keep),
            ],
            ..AutoCorrectPolicy::default()
        };
        assert_eq!(
            evaluate(&sample("ghbdsn", InputLayout::English), &policy),
            AutoDecision::Reset
        );
    }

    #[test]
    fn a_final_layout_letter_stays_a_letter_when_the_whole_word_is_more_likely() {
        for (physical, intended) in [
            ("hj,k.", "роблю"),
            ("ptvk.", "землю"),
            ("cj,j.", "собою"),
            ("nfrj.", "такою"),
        ] {
            let correction = correction(evaluate(
                &context_sample(physical, &format!("{physical} "), InputLayout::English),
                &production_policy(),
            ));
            assert_eq!(
                correction.replacement,
                format!("{intended} "),
                "{physical:?} must keep its final letter"
            );
        }
    }

    #[test]
    fn a_dictionary_hit_does_not_rewrite_a_natural_source_word() {
        // `руку` is ordinary Ukrainian typed on the Ukrainian layout; the same
        // keys spell the English dictionary word `here`.
        for context in ["here ", "lfq here "] {
            assert!(
                !matches!(
                    evaluate(
                        &context_sample("here", context, InputLayout::Ukrainian),
                        &production_policy()
                    ),
                    AutoDecision::Correct(_)
                ),
                "native Ukrainian {context:?} must not be corrected"
            );
        }
    }

    #[test]
    fn a_confident_word_does_not_rewrite_earlier_source_language_words() {
        for (word, context, layout, expected_source, replacement) in [
            (
                "ghbdsn",
                "ok ghbdsn ",
                InputLayout::English,
                "ghbdsn ",
                "привіт ",
            ),
            (
                "hello",
                "s hello ",
                InputLayout::Ukrainian,
                "руддщ ",
                "hello ",
            ),
            (
                "gjnhs,yj",
                "api gjnhs,yj ",
                InputLayout::English,
                "gjnhs,yj ",
                "потрібно ",
            ),
        ] {
            let correction = correction(evaluate(
                &context_sample(word, context, layout),
                &production_policy(),
            ));
            assert_eq!(
                (
                    correction.expected_source.as_str(),
                    correction.replacement.as_str()
                ),
                (expected_source, replacement),
                "{context:?} must only rewrite its final word"
            );
        }
    }
}

#[cfg(test)]
#[path = "auto_correct/replay_benchmark.rs"]
mod replay_benchmark;

#[cfg(test)]
#[path = "recall_benchmark.rs"]
mod recall_benchmark;

#[cfg(test)]
#[path = "auto_correct_synthetic_tests.rs"]
mod synthetic_typing_tests;

#[cfg(test)]
mod normalization_reference_tests {
    use super::*;
    fn reference_word(text: &str) -> String {
        text.trim_matches(|c: char| !c.is_alphabetic() || is_apostrophe(c))
            .chars()
            .map(ascii_apostrophe)
            .collect::<String>()
            .to_lowercase()
    }
    fn reference_token(text: &str) -> String {
        text.chars()
            .filter(|c| c.is_alphabetic() || is_apostrophe(*c))
            .map(ascii_apostrophe)
            .collect::<String>()
            .to_lowercase()
    }
    #[test]
    fn borrowed_normalization_matches_original_unicode_transforms() {
        let alphabet: Vec<_> = "aAZz ІЇЄҐΟΣΣΑİǅKµéé\u{301}\u{345}'’ʼ-._/123\t\n🤖"
            .chars()
            .collect();
        let mut state = 31_u64;
        for step in 0..4000 {
            let mut text = String::new();
            for _ in 0..step % 90 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                text.push(alphabet[(state >> 32) as usize % alphabet.len()]);
            }
            assert_eq!(normalize_word(&text), reference_word(&text), "{text:?}");
            assert_eq!(
                normalize_language_token(&text),
                reference_token(&text),
                "{text:?}"
            );
        }
        assert!(matches!(normalize_word("...привіт!"), Cow::Borrowed(_)));
        assert!(matches!(
            normalize_language_token("can't"),
            Cow::Borrowed(_)
        ));
    }
    #[test]
    fn stack_and_spilled_ngrams_match_original_order_and_weights() {
        for text in [
            "".to_owned(),
            "a".into(),
            "ΟΣ İ Σ-Σ пʼять".into(),
            "а".repeat(64),
            "İ".repeat(64),
            "A".repeat(65),
            "є".repeat(1025),
        ] {
            let characters: Vec<_> = std::iter::once('^')
                .chain(text.to_lowercase().chars())
                .chain(std::iter::once('$'))
                .collect();
            let expected: Vec<_> = (MIN_NGRAM..=MAX_NGRAM)
                .flat_map(|size| {
                    characters
                        .windows(size)
                        .map(move |gram| (ngram_key(gram), size - 1))
                })
                .collect();
            let mut actual = Vec::new();
            for_each_ngram(&text, |gram, weight| actual.push((gram, weight)));
            assert_eq!(actual, expected);
        }
    }
}

#[cfg(test)]
mod candidate_view_tests {
    use super::*;
    #[test]
    fn shared_word_ranges_equal_independent_conversion_for_all_sample_shapes() {
        let maps = [
            None,
            Some(vec![]),
            Some(vec![
                ('a', '界'),
                ('a', 'x'),
                ('b', 'і'),
                (' ', '🦀'),
                ('é', 'Σ'),
                ('Σ', 's'),
            ]),
        ];
        for mapping in &maps {
            for layout in [InputLayout::English, InputLayout::Ukrainian] {
                for (word, context) in [
                    ("", ""),
                    ("", "prefix "),
                    ("a", "a"),
                    ("a", "a "),
                    ("ab", "ab ab "),
                    ("éΣ", "x éΣ"),
                    ("a ", "a  "),
                    ("missing", "other "),
                    ("ghbdtn,", "nj ghbdtn, "),
                    (" ", " "),
                ] {
                    let sample = WordSample::new(word, context, layout);
                    let candidates = Candidates::new(&sample, mapping.as_deref());
                    let uk_word = to_ukrainian(word, mapping.as_deref());
                    let uk_context = to_ukrainian(context, mapping.as_deref());
                    let expected = match layout {
                        InputLayout::English => {
                            (word, uk_word.as_str(), context, uk_context.as_str())
                        }
                        InputLayout::Ukrainian => {
                            (uk_word.as_str(), word, uk_context.as_str(), context)
                        }
                    };
                    assert_eq!(
                        (
                            candidates.source_word(),
                            candidates.target_word(),
                            candidates.source_context(),
                            candidates.target_context()
                        ),
                        expected,
                        "{word:?}/{context:?}"
                    );
                }
            }
        }
    }
}

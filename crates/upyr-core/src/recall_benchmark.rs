//! Recall benchmark: the fraction of real wrong-layout words the engine actually
//! fixes. This complements the precision-focused boundary replay and clean
//! holdout, which measure *false* corrections but never recall — the metric a
//! user feels when a mistyped word is left uncorrected.
//!
//! Corpus: Ukrainian words are frequency-ranked from the `ukr-proverbs-corpus`
//! dataset; English words are an alphabetic-spread sample of the system
//! dictionary. Each word is materialized as the physical key sequence a user
//! would press with the wrong layout active, then scored through production
//! `evaluate`.

use super::short_words::defers_alone;
use super::{Language, dictionary, known};
use crate::{
    AutoCorrectPolicy, AutoDecision, Direction, InputLayout, Sensitivity, WordSample,
    builtin_triggers, convert, evaluate,
};

const UKRAINIAN: &str = include_str!("../fixtures/recall/ukrainian-words-v1.txt");
const ENGLISH: &str = include_str!("../fixtures/recall/english-words-v1.txt");
/// Common Ukrainian words of two and three letters, most frequent first. The
/// proverb corpus above is a poor yardstick for them: two fifths of its
/// two-letter entries are dialect forms and tokenisation fragments.
const UKRAINIAN_SHORT: &str = include_str!("../fixtures/recall/ukrainian-short-words-v1.txt");
/// Common English words of two and three letters.
const ENGLISH_SHORT: &str = include_str!("../fixtures/recall/english-short-words-v1.txt");
/// Short tokens people type on purpose: abbreviations, commands, units, code.
const CLEAN_LATIN: &str = include_str!("../fixtures/recall/clean-latin-tokens-v1.txt");
const CLEAN_CYRILLIC: &str = include_str!("../fixtures/recall/clean-cyrillic-tokens-v1.txt");
/// Wrong replacements tolerated from the aggressive profile at floor two.
const AGGRESSIVE_WRONG_CEILING: usize = 2;

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphabetic() || *c == '\'')
        .collect::<String>()
        .to_lowercase()
}

fn words(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

#[derive(Default, Clone, Copy)]
struct Bucket {
    hit: usize,
    total: usize,
}

impl Bucket {
    fn pct(self) -> f64 {
        pct(self.hit, self.total)
    }
}

/// Outcome of replaying one word list typed on the *wrong* layout, split by
/// the length of the intended word.
#[derive(Default)]
struct RecallRun {
    len2: Bucket,
    len3: Bucket,
    longer: Bucket,
    /// Corrected, but to something other than the intended word. Unlike an
    /// abstention this damages text, so it is tracked separately from misses.
    wrong: Vec<String>,
    /// Short words left as typed, for the benchmark report.
    short_misses: Vec<String>,
}

impl RecallRun {
    fn hit(&self) -> usize {
        self.len2.hit + self.len3.hit + self.longer.hit
    }

    fn total(&self) -> usize {
        self.len2.total + self.len3.total + self.longer.total
    }
}

/// The physical keys for `word` and the layout that was active, for a word
/// typed on the wrong layout (`wrong`) or on its own.
fn typed(word: &str, ukrainian_word: bool, wrong: bool) -> (String, InputLayout) {
    let keys = if ukrainian_word {
        convert(word, Direction::UkrainianToEnglish).text
    } else {
        word.to_owned()
    };
    let layout = if ukrainian_word != wrong {
        InputLayout::Ukrainian
    } else {
        InputLayout::English
    };
    (keys, layout)
}

/// The decision at a word boundary: the word followed by one space.
fn replacement(keys: &str, layout: InputLayout, policy: &AutoCorrectPolicy) -> Option<String> {
    let sample = WordSample::new(keys, format!("{keys} "), layout);
    match evaluate(&sample, policy, None) {
        AutoDecision::Correct(correction) => Some(correction.replacement),
        _ => None,
    }
}

/// Recall over `words` of the intended language typed on the *wrong* layout.
fn recall(words: &[String], ukrainian_words: bool, policy: &AutoCorrectPolicy) -> RecallRun {
    let mut run = RecallRun::default();
    for word in words {
        let length = word.chars().count();
        let (keys, layout) = typed(word, ukrainian_words, true);
        let corrected = replacement(&keys, layout, policy);
        let bucket = match length {
            0..=2 => &mut run.len2,
            3 => &mut run.len3,
            _ => &mut run.longer,
        };
        bucket.total += 1;
        match corrected {
            Some(text) if norm(&text) == norm(word) => bucket.hit += 1,
            Some(text) => run.wrong.push(format!("{word} -> {}", text.trim_end())),
            None if length <= 3 => run.short_misses.push(word.clone()),
            None => {}
        }
    }
    run
}

fn pct(hit: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        100.0 * hit as f64 / total as f64
    }
}

fn report(label: &str, run: &RecallRun) {
    println!(
        "recall {label} {:.1}% ({}/{}) | 2 letters {:.1}% ({}/{}) | 3 letters {:.1}% ({}/{}) | 4+ {:.1}% ({}/{}) | wrong={}",
        pct(run.hit(), run.total()),
        run.hit(),
        run.total(),
        run.len2.pct(),
        run.len2.hit,
        run.len2.total,
        run.len3.pct(),
        run.len3.hit,
        run.len3.total,
        run.longer.pct(),
        run.longer.hit,
        run.longer.total,
        run.wrong.len()
    );
    for wrong in &run.wrong {
        println!("  wrong: {wrong}");
    }
    if !run.short_misses.is_empty() {
        println!("  short misses: {}", run.short_misses.join(" "));
    }
}

#[test]
fn recall_v1_baseline_floor() {
    let uk = words(UKRAINIAN);
    let en = words(ENGLISH);
    let en_short = words(ENGLISH_SHORT);
    let uk_short = words(UKRAINIAN_SHORT);
    let default = AutoCorrectPolicy::default();
    let with_triggers = AutoCorrectPolicy {
        triggers: builtin_triggers(),
        ..AutoCorrectPolicy::default()
    };
    let aggressive = AutoCorrectPolicy {
        sensitivity: Sensitivity::Aggressive,
        min_word_length: 2,
        ..AutoCorrectPolicy::default()
    };

    let uk_default = recall(&uk, true, &default);
    let uk_triggers = recall(&uk, true, &with_triggers);
    let uk_aggressive = recall(&uk, true, &aggressive);
    let en_default = recall(&en, false, &default);
    let en_triggers = recall(&en, false, &with_triggers);
    let en_aggressive = recall(&en, false, &aggressive);
    let en_short_default = recall(&en_short, false, &default);
    let uk_short_default = recall(&uk_short, true, &default);

    for (label, run) in [
        ("UK->EN default  ", &uk_default),
        ("UK->EN +triggers", &uk_triggers),
        ("UK->EN aggressive", &uk_aggressive),
        ("EN->UK default  ", &en_default),
        ("EN->UK +triggers", &en_triggers),
        ("EN->UK aggressive", &en_aggressive),
        ("EN->UK short list", &en_short_default),
        ("UK->EN short list", &uk_short_default),
    ] {
        report(label, run);
    }

    // Short words (docs/benchmarks/recall-v1.md, short-word update). Common
    // words are the yardstick; what is missed there waits for context by
    // design (`ми`/`vb`, `її`/`]]`) or reads as English to the model (`ще`/`ot`).
    assert!(
        uk_short_default.len2.pct() >= 65.0 && uk_short_default.len3.pct() >= 85.0,
        "UK->EN default recall on common short words regressed"
    );
    assert!(
        en_short_default.len2.pct() >= 80.0 && en_short_default.len3.pct() >= 95.0,
        "EN->UK default recall on common short words regressed"
    );
    // The proverb corpus keeps its own floors. Two fifths of its two-letter
    // entries are dialect forms and fragments that are not dictionary words.
    assert!(
        uk_default.len2.pct() >= 35.0 && uk_default.len3.pct() >= 80.0,
        "UK->EN default short-word recall regressed"
    );
    assert!(
        pct(uk_default.hit(), uk_default.total()) >= 88.0,
        "UK->EN default recall regressed"
    );
    assert!(
        pct(en_default.hit(), en_default.total()) >= 90.0,
        "EN->UK default recall regressed"
    );
    // A wrong correction damages text, unlike an abstention. The remaining
    // default-profile case (`головою` -> `голово.`) is a genuine collision:
    // `голово` is the vocative of `голова`.
    assert!(
        uk_default.wrong.len() <= 1 && uk_triggers.wrong.len() <= 1,
        "UK->EN wrong corrections regressed"
    );
    assert!(
        en_default.wrong.is_empty()
            && en_triggers.wrong.is_empty()
            && en_short_default.wrong.is_empty()
            && uk_short_default.wrong.is_empty(),
        "EN->UK wrong corrections regressed"
    );
    assert!(
        uk_aggressive.wrong.len() <= AGGRESSIVE_WRONG_CEILING && en_aggressive.wrong.is_empty(),
        "aggressive wrong corrections regressed"
    );
    // Triggers may only add recall, never remove it.
    assert!(
        uk_triggers.hit() >= uk_default.hit(),
        "triggers reduced recall"
    );
    // Looser thresholds must still buy recall on the words the model judges.
    assert!(
        uk_aggressive.hit() > uk_default.hit() && en_aggressive.hit() > en_default.hit(),
        "aggressive mode should raise recall over the conservative default"
    );
}

fn title(token: &str) -> String {
    let mut characters = token.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

fn is_short(word: &str) -> bool {
    matches!(word.chars().count(), 2 | 3)
}

fn dictionary_words(language: Language) -> Vec<String> {
    dictionary(language)
        .iter()
        .map(|word| (*word).to_owned())
        .collect()
}

/// Tokens typed on purpose in their own layout must survive: in every casing,
/// followed by sentence punctuation, at every sensitivity, with and without
/// the built-in triggers.
#[test]
fn short_tokens_typed_on_purpose_are_never_rewritten() {
    let short = |list: Vec<String>| list.into_iter().filter(|word| is_short(word));
    let mut latin = words(CLEAN_LATIN);
    latin.extend(short(words(ENGLISH)));
    latin.extend(short(words(ENGLISH_SHORT)));
    latin.extend(short(dictionary_words(Language::English)));
    let mut cyrillic = words(CLEAN_CYRILLIC);
    cyrillic.extend(short(words(UKRAINIAN)));
    cyrillic.extend(short(words(UKRAINIAN_SHORT)));
    cyrillic.extend(short(dictionary_words(Language::Ukrainian)));

    let mut policies = Vec::new();
    for sensitivity in [
        Sensitivity::Conservative,
        Sensitivity::Balanced,
        Sensitivity::Aggressive,
    ] {
        for triggers in [Vec::new(), builtin_triggers()] {
            policies.push(AutoCorrectPolicy {
                sensitivity,
                triggers,
                ..AutoCorrectPolicy::default()
            });
        }
    }
    let mut rewritten = Vec::new();
    for (tokens, ukrainian, endings) in [
        (&latin, false, ["", ",", ".", ";", ":"].as_slice()),
        // On the Ukrainian layout these are the `/` key, plain and shifted.
        (&cyrillic, true, ["", ",", "."].as_slice()),
    ] {
        for token in tokens {
            for cased in [token.clone(), title(token), token.to_uppercase()] {
                for ending in endings {
                    // A three-letter token with punctuation is four keys: long
                    // enough for the model, as before this guard existed. A
                    // token that already ends in punctuation gets no second one.
                    if !ending.is_empty()
                        && (token.chars().count() > 2 || !token.chars().all(char::is_alphabetic))
                    {
                        continue;
                    }
                    let written = format!("{cased}{ending}");
                    let (keys, layout) = typed(&written, ukrainian, false);
                    for policy in &policies {
                        if let Some(text) = replacement(&keys, layout, policy) {
                            rewritten.push(format!("{written} -> {}", text.trim_end()));
                        }
                    }
                }
            }
        }
    }
    rewritten.sort();
    rewritten.dedup();
    assert!(
        rewritten.is_empty(),
        "tokens typed on purpose were rewritten: {}",
        rewritten.join(", ")
    );
}

/// Two short dictionary words that share one key sequence cannot both be
/// right; each such pair must be acknowledged in `short-collisions.txt`.
#[test]
fn short_cross_layout_pairs_are_acknowledged() {
    let mut unacknowledged = Vec::new();
    for word in dictionary_words(Language::Ukrainian) {
        if !is_short(&word) {
            continue;
        }
        let keys = convert(&word, Direction::UkrainianToEnglish).text;
        if known(Language::English, &keys)
            && !defers_alone(&keys, Language::English)
            && !defers_alone(&word, Language::Ukrainian)
        {
            unacknowledged.push(format!("{word}/{keys}"));
        }
    }
    unacknowledged.sort();
    assert!(
        unacknowledged.is_empty(),
        "short cross-layout pairs missing from short-collisions.txt: {}",
        unacknowledged.join(", ")
    );
}

#[test]
fn floors_other_than_two_keep_their_meaning() {
    let floor = |min_word_length| AutoCorrectPolicy {
        min_word_length,
        ..AutoCorrectPolicy::default()
    };
    let english = InputLayout::English;
    assert_eq!(
        replacement("nfr", english, &floor(3)).as_deref(),
        Some("так ")
    );
    assert_eq!(replacement("yt", english, &floor(3)), None);
    assert_eq!(replacement("nfr", english, &floor(5)), None);
    assert_eq!(replacement("yt", english, &floor(5)), None);
    // One letter is below every floor: `z` stays, although `я` is a word.
    assert_eq!(replacement("z", english, &floor(2)), None);
    assert_eq!(AutoCorrectPolicy::default().min_word_length, 2);
}

/// Every two- and three-letter token of the English and Ukrainian Wikipedia
/// corpora, typed on purpose in its own layout and weighted by how often it
/// occurs. Generate the input with
/// `python3 tools/generate_clean_holdout.py --short-tokens-output <path>`.
#[test]
#[ignore = "set UPYR_SHORT_TOKENS to the generated short-token TSV"]
fn short_tokens_external_wikipedia_holdout() {
    let path = std::env::var("UPYR_SHORT_TOKENS").expect("UPYR_SHORT_TOKENS");
    let contents = std::fs::read_to_string(&path).expect("read short-token holdout");
    let policy = AutoCorrectPolicy {
        triggers: builtin_triggers(),
        ..AutoCorrectPolicy::default()
    };
    // [English, Ukrainian]
    let mut occurrences = [0u64; 2];
    let mut rewritten = [0u64; 2];
    let mut offenders = Vec::new();
    for line in contents.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 3, "short-token row {line:?}");
        let ukrainian = match fields[0] {
            "english" => false,
            "ukrainian" => true,
            other => panic!("unknown layout {other:?}"),
        };
        let count: u64 = fields[2].parse().expect("count");
        let (keys, layout) = typed(fields[1], ukrainian, false);
        occurrences[usize::from(ukrainian)] += count;
        if let Some(text) = replacement(&keys, layout, &policy) {
            rewritten[usize::from(ukrainian)] += count;
            offenders.push((
                count,
                format!("{} -> {} ({count})", fields[1], text.trim_end()),
            ));
        }
    }
    offenders.sort_by(|left, right| right.cmp(left));
    for (language, index) in [("english", 0), ("ukrainian", 1)] {
        println!(
            "short tokens typed on purpose, {language}: {} of {} occurrences rewritten ({:.4}%)",
            rewritten[index],
            occurrences[index],
            100.0 * rewritten[index] as f64 / occurrences[index] as f64
        );
    }
    for (_, offender) in &offenders {
        println!("  rewritten: {offender}");
    }
    assert!(occurrences[0] > 100_000 && occurrences[1] > 100_000);
    // At most one occurrence in ten thousand, per language.
    assert!(
        rewritten[0] * 10_000 <= occurrences[0],
        "English short tokens"
    );
    assert!(
        rewritten[1] * 10_000 <= occurrences[1],
        "Ukrainian short tokens"
    );
}

//! Short typed forms that must not be corrected on word-level evidence alone.

use super::Language;
use std::collections::HashSet;
use std::sync::OnceLock;

const COLLISIONS: &str = include_str!("../../assets/short-collisions.txt");

struct Collisions {
    latin: HashSet<&'static str>,
    cyrillic: HashSet<&'static str>,
}

fn collisions() -> &'static Collisions {
    static PARSED: OnceLock<Collisions> = OnceLock::new();
    PARSED.get_or_init(|| {
        let forms = |script: &str| {
            COLLISIONS
                .lines()
                .filter_map(|line| line.strip_prefix(script))
                .flat_map(str::split_whitespace)
                .collect()
        };
        Collisions {
            latin: forms("latin "),
            cyrillic: forms("cyrillic "),
        }
    })
}

/// Characters produced, with or without Shift, by the keys that are letters
/// on the Ukrainian layout.
const UKRAINIAN_LETTER_KEYS: [char; 16] = [
    '[', ']', '{', '}', ';', ':', '\'', '"', ',', '.', '<', '>', '`', '~', '\\', '|',
];

/// Whether a short source word, exactly as typed, is plausible by itself and
/// should therefore wait for context instead of being corrected alone.
///
/// Listed forms match with or without attached punctuation (`db`, `db,`,
/// `(db)`). A short all-capitals token is an abbreviation in either script.
/// Three English-layout shapes are code rather than words, although the same
/// keys spell Ukrainian ones: no letter at all (`]]`, `};` for `її`, `Їж`),
/// exactly one letter and one punctuation key (`f;`, `w.`, `f:` for `аж`,
/// `цю`, `аЖ`), and a leading dash (`-lt` for `-де`). Lowercase `][` is the one
/// exception: it spells `їх` and is not something anyone types on purpose.
pub(super) fn defers_alone(typed: &str, source: Language) -> bool {
    let lower = typed.to_lowercase();
    // Brackets, quotes and digits around a token say nothing about it. The
    // keys that are Ukrainian letters stay: `nb[` is `тих`, not `nb`.
    let core = match source {
        Language::English => {
            lower.trim_matches(|c: char| !c.is_ascii_alphabetic() && !"[];',.`\\".contains(c))
        }
        Language::Ukrainian => lower.trim_matches(|c: char| !c.is_alphabetic()),
    };
    // `db,` is `db` and a comma at least as plausibly as it is `виб`.
    let without_delimiter = core.trim_end_matches([',', '.', ';']);
    let listed = match source {
        Language::English => &collisions().latin,
        Language::Ukrainian => &collisions().cyrillic,
    };
    if listed.contains(core) || listed.contains(without_delimiter) {
        return true;
    }
    // `ШІ` (штучний інтелект) shares its keys with `IS`, as `DB` does with `ВИ`.
    let mut cased = typed.chars().filter(|c| c.is_alphabetic());
    if cased.clone().count() >= 2 && cased.all(char::is_uppercase) {
        return true;
    }
    if source != Language::English {
        return false;
    }
    let mut characters = typed.chars();
    match typed.chars().filter(char::is_ascii_alphabetic).count() {
        0 => typed != "][",
        // Exactly an identifier and one delimiter: `f;`, `w.`, `f:`.
        1 => {
            characters.next().is_some_and(|c| c.is_ascii_alphabetic())
                && characters
                    .next()
                    .is_some_and(|c| UKRAINIAN_LETTER_KEYS.contains(&c))
                && characters.next().is_none()
        }
        _ => typed.starts_with('-'),
    }
}

/// Whether the English reading of a short Ukrainian-layout word is a word and
/// nothing else. Keys that are Ukrainian letters turn into punctuation in that
/// reading; only a closing `,`, `.` or `;` and an apostrophe inside the word
/// are believable there. `шах` is not `if[`, and `хин` is not `[by`.
pub(super) fn is_plain_english(reading: &str) -> bool {
    let word = reading.trim_end_matches([',', '.', ';']);
    !word.starts_with('\'')
        && !word.ends_with('\'')
        && !word.contains([
            '[', ']', '{', '}', '<', '>', '"', '`', '~', '\\', '|', ':', ',', '.', ';',
        ])
}

#[cfg(test)]
mod tests {
    use crate::{AutoCorrectPolicy, AutoDecision, InputLayout, WordSample, evaluate};

    fn floor_two() -> AutoCorrectPolicy {
        AutoCorrectPolicy {
            min_word_length: 2,
            ..AutoCorrectPolicy::default()
        }
    }

    fn typed_en(word: &str) -> WordSample {
        WordSample::new(word, format!("{word} "), InputLayout::English)
    }

    /// `keys` are the physical keys pressed while the Ukrainian layout is active.
    fn typed_uk(keys: &str) -> WordSample {
        WordSample::new(keys, format!("{keys} "), InputLayout::Ukrainian)
    }

    fn replacement(sample: &WordSample, policy: &AutoCorrectPolicy) -> Option<String> {
        match evaluate(sample, policy, None) {
            AutoDecision::Correct(correction) => Some(correction.replacement),
            _ => None,
        }
    }

    #[test]
    fn listed_forms_are_not_corrected_alone() {
        for word in ["db", "vb", "Db", "db,", "db.", "(db)"] {
            assert_eq!(replacement(&typed_en(word), &floor_two()), None, "{word}");
        }
        // шт, ща, ше, рук, руб, фею, Філ typed on purpose in Ukrainian.
        for keys in ["in", "of", "it", "her", "he,", "at.", "Ask"] {
            assert_eq!(replacement(&typed_uk(keys), &floor_two()), None, "{keys}");
        }
    }

    #[test]
    fn code_punctuation_is_not_corrected_alone() {
        // `її`, `їж`, `аж`, `уж`, `цю` on the same keys, with and without
        // Shift: closing a block or a template must not rewrite it.
        for word in [
            "]]", "];", "f;", "e;", "w.", "}}", "};", "}]", "]}", "}[", "}:", "{}", "[]", "f:",
            "w>", "j<",
        ] {
            assert_eq!(replacement(&typed_en(word), &floor_two()), None, "{word}");
        }
    }

    #[test]
    fn shell_flags_are_not_corrected_alone() {
        // `-де`, `-ту` on the same keys as `ls -lt` and `[ $a -ne $b ]`.
        for word in ["-lt", "-ne"] {
            assert_eq!(replacement(&typed_en(word), &floor_two()), None, "{word}");
        }
    }

    #[test]
    fn uppercase_ukrainian_abbreviations_are_not_corrected_alone() {
        // `ШІ` (штучний інтелект) and `ГІ` share their keys with `IS` and `US`.
        for keys in ["IS", "US", "FAR"] {
            assert_eq!(replacement(&typed_uk(keys), &floor_two()), None, "{keys}");
        }
    }

    #[test]
    fn stray_punctuation_does_not_make_a_short_english_word() {
        // `шах`, `феї`, `хин`, `шає` are not `if[`, `at]`, `[by`, `if'`.
        for keys in ["if[", "at]", "[by", "if'"] {
            assert_eq!(replacement(&typed_uk(keys), &floor_two()), None, "{keys}");
        }
        // A comma after an English word is still just a comma.
        assert_eq!(
            replacement(&typed_uk("if,"), &floor_two()).as_deref(),
            Some("if, ")
        );
        // Contractions keep their apostrophe.
        assert_eq!(
            replacement(&typed_uk("i'm"), &floor_two()).as_deref(),
            Some("i'm ")
        );
    }

    #[test]
    fn unlisted_short_words_still_convert() {
        for (word, expected) in [
            ("yt", "не "),
            ("Yt", "Не "),
            ("nj", "то "),
            ("lt", "де "),
            // A leading punctuation key is a letter here, not code.
            (",j", "бо "),
            ("][", "їх "),
            // More than one punctuation key around a letter is a word, not
            // an identifier and a delimiter.
            (";b'", "жиє "),
            (",j.", "бою "),
        ] {
            assert_eq!(
                replacement(&typed_en(word), &floor_two()).as_deref(),
                Some(expected),
                "{word}"
            );
        }
    }

    #[test]
    fn guard_can_be_switched_off() {
        let policy = AutoCorrectPolicy {
            min_word_length: 2,
            defer_short_collisions: false,
            ..AutoCorrectPolicy::default()
        };
        assert_eq!(
            replacement(&typed_en("db"), &policy).as_deref(),
            Some("ви ")
        );
    }
}

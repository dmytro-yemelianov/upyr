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

/// Whether a short source word, exactly as typed, is plausible by itself and
/// should therefore wait for context instead of being corrected alone.
///
/// Listed forms match with or without attached punctuation (`db`, `db,`,
/// `(db)`). An English-layout form with no letter (`]]`, `];`) or with one
/// letter followed by `,`, `.` or `;` (`f;`, `w.`) is what code looks like, even
/// though the same keys spell `її`, `їж`, `аж` and `цю`.
pub(super) fn defers_alone(typed: &str, source: Language) -> bool {
    let lower = typed.to_lowercase();
    let letters: String = lower.chars().filter(|c| c.is_alphabetic()).collect();
    let listed = match source {
        Language::English => &collisions().latin,
        Language::Ukrainian => &collisions().cyrillic,
    };
    if listed.contains(lower.as_str()) || listed.contains(letters.as_str()) {
        return true;
    }
    source == Language::English
        && match lower.chars().filter(char::is_ascii_alphabetic).count() {
            0 => true,
            1 => lower.ends_with([',', '.', ';']),
            _ => false,
        }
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
        // шт, ща, ше, рук typed on purpose in Ukrainian.
        for keys in ["in", "of", "it", "her"] {
            assert_eq!(replacement(&typed_uk(keys), &floor_two()), None, "{keys}");
        }
    }

    #[test]
    fn letter_poor_forms_are_not_corrected_alone() {
        for word in ["]]", "][", "];", "f;", "e;", "w."] {
            assert_eq!(replacement(&typed_en(word), &floor_two()), None, "{word}");
        }
    }

    #[test]
    fn unlisted_short_words_still_convert() {
        for (word, expected) in [("yt", "не "), ("Yt", "Не "), ("nj", "то ")] {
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

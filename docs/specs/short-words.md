# Short-word correction (2–3 letters)

Upyr should fix wrong-layout words of two and three letters when they are typed
alone, not only words of four letters and longer. The most frequent words of
both languages are short (`не`, `як`, `на`, `що`, `the`, `and`), and today a
lone short word is left as typed in ordinary apps. It is fixed only together
with the next word, or in terminals and before Enter from a hand-picked list.

## Measured starting point (2026-11-28)

One word plus Space through production `evaluate`, Conservative, built-in
triggers on:

| | floor 4 (today) | floor 2, no other change |
|---|---|---|
| 2-letter Ukrainian words fixed | 0/65 | 30/65 |
| 3-letter Ukrainian words fixed | 0/175 | 57/175 |
| 2-letter English words fixed | 1/27 | 27/27 |
| 3-letter English words fixed | 0/123 | 44/123 |
| Wrong replacements | 1 | 4 (`щоб`→`що,`, `ніж`→`ні;`, `нею`→`не.`) |
| Correctly typed tokens rewritten | 0 | 10 (`db`→`ви`, `vb`→`ми`, `nb`→`ти`, `yt`→`не`, `lj`→`до`, `dsl`→`від`, `dct`→`все`, `dcs`→`всі`, `шт`→`in`, `ща`→`of`) |

Short words are decided by the exact-match dictionaries (139 Ukrainian and 224
English entries); the n-gram model needs longer text. Lowering the floor alone
therefore fixes under half of them and damages deliberate tokens.

## Goals

- A lone 2–3-letter word typed in the wrong layout is corrected at Space when
  its conversion is a common word and the typed form is not plausible by itself.
- Default profile: at least 80% of the 2-letter and 80% of the 3-letter words in
  the recall corpus and in a bundled common-English short list are fixed.
- No correctly typed token in the bundled clean lists is rewritten. Wrong
  replacements do not exceed today's count (one, `головою`→`голово.`).

## Non-goals

- Correcting during a word before four letters are typed. Two letters cannot
  be judged mid-word; the existing four-letter start stays.
- Single-letter words, new third-party data, a larger general dictionary, and
  rewriting published articles that describe the old default.
- Installing a build on any machine or publishing a release.

## Anti-goals

- Rewriting a short token the user typed on purpose (`db`, `vb`, `ps`, `шт`).
  An abstention leaves text as typed; a wrong replacement damages it.
- Reaching the recall target by loosening model thresholds. Aggressive
  thresholds at floor 2 rewrite `pdf`, `svg`, `csv`, `src`, `dns`, `jwt`.

## Approaches

1. **Word lists plus a collision list (chosen).** Deterministic, reviewable,
   testable pair by pair, and uses data already in the repository.
2. **Looser model thresholds for short words.** Rejected: measured damage above.
3. **Next-word context only.** Rejected: never fixes a lone short word or the
   first word of a message.

The owner chose the outcome ("safe short words"); the mechanics below are the
builder's calls.

## Design

- **Default floor becomes 2** in `upyr-core`, the desktop configuration and the
  WASM options. The setting keeps its 2–32 range and meaning.
- **Existing configurations:** version 13 rewrites a stored
  `auto_correct_min_word_length = 4` to `2`, because 4 was the default and
  cannot be told apart from a choice. Any other stored value is kept.
- **Short-word lists:** extend `assets/dictionaries/{ukrainian,english}.txt`
  with the common 2–3-letter words of each language. Candidates come from the
  recall corpus and the vocabulary of the bundled bigram model; the final lists
  are reviewed by hand. A dictionary word is protected when typed in its own
  layout and is a valid target when typed in the other.
- **Collision list:** a new asset of typed forms that are plausible on purpose
  in their own layout, Latin (`db`, `vb`, `nb`, `ps`, `ws`, `ns`, `nt`, `dsl`,
  `dct`, `dcs`, `ecs`) and Cyrillic (`шт`, `ща`, `рук`). A lone short word whose
  typed form is listed is never corrected by itself. The next-word look-ahead
  ignores this list, so a confirming neighbour still fixes it, as today. Real
  words that collide across layouts go here, not into the dictionaries, so
  context can still resolve them.
- **Code punctuation:** an English-layout typed form with no letter (`]]`,
  `][`, `];`) or with one letter followed by `,`, `.` or `;` (`f;`, `e;`, `w.`)
  is treated like a listed collision. These spell `її`, `їх`, `їж`, `аж`, `уж`,
  `цю`, but they are also what code looks like before Space or Enter.
- **Precedent for what converts alone:** words already on the terminal list
  (`не`/`yt`, `до`/`lj`, `ти`/`nb`, `від`/`dsl`) need a decision. `не` and `до`
  convert alone; `ти`, `від`, `все`, `всі` wait for the next word in ordinary
  apps. Terminal and Enter behaviour is unchanged.
- **Final punctuation key:** when the whole conversion is a dictionary word, the
  last key stays a letter (`щоб`, `ніж`, `нею`, `тою`), instead of a shorter
  word plus punctuation.
- **Unchanged:** mid-word correction from four letters, the two-to-three-word
  look-ahead, the terminal and Enter list, user exceptions and rules, and the
  rule that a floor above 4 disables short-word relaxations.

## Verification

- The recall benchmark reports hits and wrong replacements by length and
  enforces the goals above as floors.
- A clean short-token corpus (tech tokens, units, Ukrainian abbreviations and
  colloquial forms, common short words of both languages, each also in Title
  and UPPER case) must produce zero corrections.
- A test enumerates every short dictionary word and fails if its typed form is
  a dictionary word of the other language and is missing from the collision
  list.
- Existing boundary-replay, clean-holdout and engine-budget checks stay green.
- Config: a version 12 file with 4 loads as 2, with 5 stays 5; fixtures for
  earlier versions still migrate.
- Update `docs/benchmarks/recall-v1.md`, `docs/reference.md`,
  `docs/context-correction.md` and the changelog.

## Left to the builder

The exact list contents, the asset file format, whether the final-punctuation
rule applies to all lengths or only to short words (it must not change any
existing benchmark result), and the numeric floors if 80% proves unreachable
without adding a colliding word.

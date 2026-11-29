# Recall v1 evaluation

Date: 2026-07-18
Corpus: `crates/upyr-core/fixtures/recall/{ukrainian,english}-words-v1.txt`
Runner: `cargo test -p upyr-core recall_v1 -- --nocapture`

The boundary replay (`signed-ngram-v1.md`) and the external clean holdout measure
**precision** and **false corrections**. Neither measures **recall** — how often a
genuinely wrong-layout word is actually corrected. This benchmark fills that gap:
every word is materialized as the physical key sequence a user would press with
the wrong layout active, then scored through production `evaluate`.

- **Ukrainian words** (1,200) are frequency-ranked from the `ukr-proverbs-corpus`
  dataset, typed on an English layout.
- **English words** (1,000) are an alphabetic-spread sample of the system
  dictionary, typed on a Ukrainian layout.

A case is a hit only when the decision is `Correct` and the replacement matches
the intended word.

## Baseline 2026-07-18

These are the original measurements; the
[2026-11-03 update](#update-2026-11-03-wrong-corrections) supersedes the
default and aggressive counts, and the
[2026-11-29 update](#update-2026-11-29-short-words) changes the default floor.

| Profile | UK → EN | EN → UK |
|---|---:|---:|
| Conservative (default) | **75.1%** (901/1200) | **94.3%** (943/1000) |
| Conservative + built-in triggers | 75.1% (901/1200) | — |
| Aggressive, `min_word_length = 2` | 92.3% (1108/1200) | 99.4% (994/1000) |

### By word length (default profile, UK → EN)

| Length | Recall |
|---|---:|
| ≤ 3 chars | **0.0%** |
| 4–6 chars | 93.1% |
| 7+ chars | 98.5% |

## Reading

1. **The default profile abstains on every short word.** `min_word_length = 4`
   means the most frequent words (`не`, `як`, `на`, `що`, …) are never corrected —
   the single largest recall hole. Lowering the floor and using the aggressive
   thresholds recovers them (76% short-word recall) with no model change.
2. **The model itself is strong.** Aggressive reaches 92% / 99%, so the ~25% of
   Ukrainian words missed by default is a *policy* choice (precision over recall),
   not a model limitation.
3. **Built-in triggers do not move broad recall.** The 12-entry seed is targeted,
   not coverage. Broad recall needs a real dictionary (the current exact-match
   set has 361 entries: 223 English and 138 Ukrainian) and/or a less
   conservative default. Triggers are a built-in list for high-precision special
   cases; there is no user- or domain-configurable trigger list.

## Update 2026-11-03: wrong corrections

The runner now separates **wrong corrections** (a `Correct` decision whose
replacement is not the intended word) from abstentions, because a wrong
replacement damages text while an abstention leaves it as typed. The same
corpus, before and after the precision fixes in this update (dictionary-hit
collisions, final `ю`/`б` versus punctuation, exceptions before triggers, and
15 added short function words such as `і`, `я`, `та`, `ok`):

| Profile | UK → EN hits | UK → EN wrong | EN → UK hits | EN → UK wrong |
|---|---:|---:|---:|---:|
| Conservative (default), before | 902/1200 | 8 | 943/1000 | 0 |
| Conservative (default), after | **909/1200** | **1** | 943/1000 | 0 |
| Aggressive, before | 1110/1200 | 18 | 994/1000 | 0 |
| Aggressive, after | **1126/1200** | **6** | 994/1000 | 0 |

The remaining default-profile wrong correction, `головою` → `голово.`, is a
genuine collision: `голово` is the vocative of `голова`, so the final physical
`.` is plausibly punctuation.

## Update 2026-11-29: short words

The default floor is now two letters (`min_word_length = 2`). Short words are
decided by the exact-match dictionaries alone, which grew to 362 Ukrainian and
415 English entries. The n-gram model supplies no evidence for a correction
when fewer than four letters are available, at any floor and any sensitivity;
only the existing dictionary-collision check still consults it. The proverb
corpus is a poor yardstick for short words: 27 of its 65 two-letter entries are
dialect forms and tokenisation fragments (`сь`, `вс`, `іі`). Two lists of
common short words were added as fixtures, `ukrainian-short-words-v1.txt` (123
words, most frequent first) and `english-short-words-v1.txt` (150 words).

One word followed by a space, default profile:

| Words typed on the wrong layout | Before (floor 4) | After (floor 2) |
|---|---:|---:|
| Common Ukrainian, 2 letters | 0 / 33 | **22 / 33** (66.7%) |
| Common Ukrainian, 3 letters | 0 / 90 | **80 / 90** (88.9%) |
| Common English, 2 letters | 0 / 27 | **23 / 27** (85.2%) |
| Common English, 3 letters | 0 / 123 | **120 / 123** (97.6%) |
| Proverb corpus, 2 letters | 0 / 65 | 24 / 65 (36.9%) |
| Proverb corpus, 3 letters | 0 / 175 | 140 / 175 (80.0%) |
| Proverb corpus, all lengths | 909 / 1200 | **1073 / 1200** (89.4%) |
| English corpus, all lengths | 943 / 1000 | 946 / 1000 |
| Wrong replacements, default | 1 | 1 (`головою` → `голово.`) |
| Wrong replacements, aggressive | 6 | 2 |

The aggressive profile at floor 2 used to recover three-letter words through
the model (155 of 175 in the proverb corpus) and paid for it with `pdf` →
`зва`, `svg` → `імп` and `csv` → `сім` on text typed correctly. It now reaches
148 of 175 through the dictionaries and 1113 of 1200 overall, and keeps its
looser thresholds for words of four letters and more.

The common short words that are still left as typed, and why:

- **Plausible as typed, so they wait for the next word:** `ми`/`vb`, `ви`/`db`,
  `ти`/`nb`, `зі`/`ps`, `ці`/`ws`, `ті`/`ns`, `від`/`dsl`, `все`/`dct`,
  `всі`/`dcs`, `усі`/`ecs`, `сім`/`csv`, `всю`/`dc.`, and `in`/`шт`, `of`/`ща`,
  `it`/`ше`, `by`/`ин`, `ask`/`філ`, `her`/`рук`. They are listed in
  `assets/short-collisions.txt`, together with `jq`, `pkt`, `ls,`, `ls.`, `руб`
  and `фею`. The bounded look-ahead of `docs/context-correction.md` still
  corrects them together with a confirming next word.
- **Code punctuation:** `її`/`]]`, `аж`/`f;`.
- **The typed keys are an English word:** `між`/`vs;`, `рух`/`he[`.
- **The typed keys read as English to the model:** `ще`/`ot`, `із`/`sp`,
  `ну`/`ye`, `усе`/`ect`, `суд`/`cel`, `eye`/`уну`. This is the existing
  dictionary-collision check; it was left in place.

Four shapes are kept without a list:

- an English-layout form with no letter (`]]`, `};`, `{}`), except lowercase
  `][`, which is `їх`;
- exactly one letter and one punctuation key (`f;`, `w.`, `f:`);
- a leading dash (`-lt`, `-ne`);
- a short all-capitals token in either script (`ШІ` is not `IS`).

The English reading of a Ukrainian-layout word must also be a word and nothing
else, apart from a closing `,`, `.` or `;` (`шах` is not `if[`). A known whole
word keeps its final punctuation-key letter: `oj,` is `щоб`, not `що,`.

Terminals and the word before Enter are a separate path. Their own list of
common short words is corrected there as before; any other word needs four
letters there, whatever the floor.

### Tokens typed on purpose

`short_tokens_typed_on_purpose_are_never_rewritten` replays 338 Latin and 41
Cyrillic tokens (abbreviations, commands, units, code punctuation typed with
and without Shift, colloquial forms) and every short word of the fixtures and
both dictionaries. Each is replayed as written, in Title case and in upper
case; tokens of one or two letters also with `,`, `.`, `;` or `:` attached. All
three sensitivities are covered, with and without the built-in triggers. None
is rewritten. A three-letter token with punctuation attached is four keys and
is judged by the model as before; that case is outside this guard.

An optional check weights every two- and three-letter token of the pinned
English and Ukrainian Wikipedia corpora by how often it occurs:

```sh
python3 tools/generate_clean_holdout.py \
  --short-tokens-output .cache/upyr-benchmarks/short-tokens-wikipedia-v1.tsv
UPYR_SHORT_TOKENS=$PWD/.cache/upyr-benchmarks/short-tokens-wikipedia-v1.tsv \
  cargo test -p upyr-core short_tokens_external_wikipedia_holdout -- --ignored --nocapture
```

| Typed on purpose | Occurrences | Rewritten |
|---|---:|---:|
| English short tokens | 694,227 | 5 (0.0007%): `Lt` → `Де` |
| Ukrainian short tokens | 199,348 | 12 (0.0060%): `Гі` → `Us`, `еру` → `the`, `Руж` → `He;` |

The test fails above one rewritten occurrence in ten thousand per language.
The 20,000-word clean holdout, the Wikipedia prefix holdout and the native
context pairs remain at zero false corrections with the new default. These
corpora are encyclopedic prose; they say little about chat or source code,
which the hand-written token list above stands in for.

## Floors

`recall_v1_baseline_floor` enforces, for the default profile:

- common Ukrainian short words: 2 letters ≥ 65%, 3 letters ≥ 85%;
- common English short words: 2 letters ≥ 80%, 3 letters ≥ 95%;
- proverb corpus: 2 letters ≥ 35%, 3 letters ≥ 80%, all lengths ≥ 88%;
- English corpus ≥ 90%;
- wrong replacements: UK → EN ≤ 1, EN → UK 0, aggressive ≤ 2;
- triggers never reduce recall, and the aggressive profile strictly beats the
  default in both directions.

The two-letter floors are below the 80% first aimed for. Raising them would
mean correcting forms that are plausible as typed; those abstentions are the
design, not a gap in the lists.

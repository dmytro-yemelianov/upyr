# Short-Word Correction Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A lone wrong-layout word of two or three letters is corrected at Space by default, without rewriting short tokens typed on purpose.

**Architecture:** Short words are decided by the exact-match dictionaries in `upyr-core`, so the work is data plus two guards. The dictionaries gain the common short words of both languages; a new collision list and a structural rule stop word-level correction of typed forms that are plausible by themselves; the default floor drops from 4 to 2 in core, desktop and WASM. The desktop terminal and Enter paths keep their own word list by switching the collision guard off for it.

**Tech Stack:** Rust workspace (`upyr`, `upyr-core`, `upyr-wasm`), TOML config with versioned migration, text assets embedded with `include_str!`.

**Spec:** `docs/specs/short-words.md`

## Global Constraints

- No new third-party data and no new dependencies. Candidates come from `crates/upyr-core/fixtures/recall/` and files already in the repository.
- Model thresholds in `model_thresholds` are not changed.
- Mid-word correction still starts at four letters: every `.max(4)` in `src/auto_correct.rs` and `crates/upyr-core/src/auto_correct/partial_word.rs` stays.
- The setting keeps its 2–32 range. A floor above 4 still disables short-word relaxations (`contextual.rs` checks stay).
- `crates/upyr-core/src/auto_correct/contextual.rs` is not modified: the next-word look-ahead ignores the collision list.
- Default profile: wrong replacements at most 1 (`головою`→`голово.`) for Ukrainian, 0 for English; zero corrections on the clean token fixtures.
- Existing boundary-replay, clean-holdout and engine-budget tests stay green without loosening their numbers.
- Commits go to `feat/short-words` only. Every commit message ends with the two attribution lines used in this repository's session (`Co-Authored-By:` and `Claude-Session:`). No push and no pull request unless the owner asks.

## Review Focus

1. **Code punctuation that spells a Ukrainian word.** `]]`, `][`, `];`, `f;`, `e;`, `w.` typed in English must stay as typed, including before Enter. Pinned in Task 1 and Task 3.
2. **A collision form with punctuation attached.** `db,`, `db.`, `(db)` must stay as typed; the guard must also apply to the punctuation-preserving candidate. Pinned in Task 1.
3. **Capitalised and upper-case short tokens.** `Db`, `DB`, `Шт`, `ШТ` stay; `Yt ` becomes `Не `. Pinned in Task 3 (clean fixture in three casings) and Task 1.
4. **A user exception for a short word.** `yt` in `auto_correct_exceptions` keeps `yt ` even though `не` converts by default. Pinned in Task 4.
5. **Floors other than the default.** Floor 3 corrects `nfr ` but not `yt `; floor 5 corrects neither; a one-letter word (`z ` for `я`) is never corrected alone at floor 2. Pinned in Task 3 and Task 4.

---

### Task 1: Collision guard in the core engine

**Files:**
- Create: `crates/upyr-core/assets/short-collisions.txt`
- Create: `crates/upyr-core/src/auto_correct/short_words.rs`
- Modify: `crates/upyr-core/src/auto_correct.rs:60-80` (policy), `:581-706` (`evaluate_candidates`), module list near `:40`
- Modify: every `AutoCorrectPolicy { ... }` literal in `crates/`, `src/auto_correct.rs:995`, `examples/boundary_benchmark.rs:390`
- Test: `crates/upyr-core/src/auto_correct/short_words.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces: `pub defer_short_collisions: bool` on `AutoCorrectPolicy`, default `true`.
- Produces: `pub(super) fn defers_alone(typed: &str, source: Language) -> bool` in `short_words.rs`. `typed` is the source word as typed, any case, punctuation included.

- [ ] **Step 1: Write the asset**

`short-collisions.txt`: `#` comment header explaining the rule, then two lines in the format of `assets/context-short-words.txt`:

```text
latin db vb nb ps ws ns nt lt ne sp dsl dct dcs ecs
cyrillic шт ща ше рук
```

- [ ] **Step 2: Write the failing tests**

All use `AutoCorrectPolicy { min_word_length: 2, ..AutoCorrectPolicy::default() }` and a sample of `word` plus one space; `typed_en(w)` means layout English, `typed_uk(keys)` means layout Ukrainian with the given physical keys.

```rust
#[test] fn listed_forms_are_not_corrected_alone() {
    for w in ["db", "vb", "Db", "db,", "db.", "(db)"] { assert_not_corrected(typed_en(w)); }
    for keys in ["in", "of", "it", "her"] { assert_not_corrected(typed_uk(keys)); } // шт ща ше рук
}
#[test] fn letter_poor_forms_are_not_corrected_alone() {
    for w in ["]]", "][", "];", "f;", "e;", "w."] { assert_not_corrected(typed_en(w)); }
}
#[test] fn unlisted_short_words_still_convert() {
    assert_replacement(typed_en("yt"), "не ");
    assert_replacement(typed_en("Yt"), "Не ");
    assert_replacement(typed_en("nj"), "то ");
}
#[test] fn guard_can_be_switched_off() {
    let policy = AutoCorrectPolicy { min_word_length: 2, defer_short_collisions: false, ..Default::default() };
    assert_replacement_with(typed_en("db"), &policy, "ви ");
}
```

Task 3 adds `assert_replacement(typed_en(",j"), "бо ")` to `unlisted_short_words_still_convert` once `бо` is in the dictionary: a leading punctuation key is a letter, not code.

- [ ] **Step 3: Run and confirm failure**

Run: `cargo test -p upyr-core short_words --locked`
Expected: compile error (`defer_short_collisions`, `short_words` missing).

- [ ] **Step 4: Implement**

`defers_alone` returns true when the lowercased typed form, or its letters-only form, is on the list for `source`; or, for `Language::English`, when the form has no ASCII letter, or exactly one ASCII letter and ends with `,`, `.` or `;`. Parse the asset once into two `HashSet<&'static str>` behind `OnceLock`.

In `evaluate_candidates`, compute once after `current_word_length`:

```rust
let word_evidence_allowed = !(policy.defer_short_collisions
    && current_word_length <= 3
    && short_words::defers_alone(candidates.source_word(), candidates.source_language));
```

and require it in `dictionary_match`, `physical_letter_model_match` and `proper_name_model_match`. `model_match` (context evidence) is not gated.

Add the field to the struct and `Default`; give every existing literal `defer_short_collisions: true` or `..AutoCorrectPolicy::default()`.

- [ ] **Step 5: Run the tests**

Run: `cargo test -p upyr-core --locked`
Expected: all pass, including the four new tests.

- [ ] **Step 6: Commit**

`git add -A crates examples src && git commit -m "Keep short tokens that are plausible as typed"`

### Task 2: A known whole word keeps its final punctuation-key letter

**Files:**
- Modify: `crates/upyr-core/src/auto_correct.rs:548-576` (`decide`)
- Test: `crates/upyr-core/src/auto_correct.rs` tests module

**Interfaces:**
- Consumes: nothing new. Produces: no API change.

- [ ] **Step 1: Write the failing test** (floor 2 policy, English layout, word plus space)

```rust
#[test] fn known_whole_word_wins_over_stem_plus_punctuation() {
    assert_replacement(typed_en("oj,"), "щоб ");      // not «що, »
    assert_replacement(typed_en("nfr,"), "так, ");    // «такб» is not a word: comma kept
    assert_replacement(typed_en("Jkmuf,"), "Ольга, "); // existing behaviour
}
```

- [ ] **Step 2: Run and confirm failure**

Run: `cargo test -p upyr-core known_whole_word_wins --locked`
Expected: FAIL, left `що, `.

- [ ] **Step 3: Implement**

In `decide`, skip the punctuation-preserving candidate when `full_word_known` is true. If any existing test or benchmark changes its result, restrict the skip to a full target word of at most three letters and note that in the commit message.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p upyr-core --locked`
Expected: all pass.

- [ ] **Step 5: Commit**

`git commit -am "Prefer a known whole word over a stem plus punctuation"`

### Task 3: Short-word lists, default floor 2 in core, benchmarks

**Files:**
- Modify: `crates/upyr-core/assets/dictionaries/ukrainian.txt`, `english.txt`
- Modify: `crates/upyr-core/assets/short-collisions.txt`
- Create: `crates/upyr-core/fixtures/recall/english-short-words-v1.txt`
- Create: `crates/upyr-core/fixtures/recall/clean-latin-tokens-v1.txt`, `clean-cyrillic-tokens-v1.txt`
- Modify: `crates/upyr-core/src/auto_correct.rs:75` (default 4 → 2)
- Modify: `crates/upyr-core/src/recall_benchmark.rs`
- Modify: `docs/benchmarks/recall-v1.md`

**Interfaces:**
- Consumes: `defer_short_collisions`, `defers_alone` from Task 1.
- Produces: `AutoCorrectPolicy::default().min_word_length == 2`.

- [ ] **Step 1: Write the fixtures** (one token per line)

`english-short-words-v1.txt`:

```text
am an as at be by do go he hi if in is it me my no of oh ok on or so to up us we
the and for you not are but can was all any has had her his him how its may new now old one our out see she two use way who why yes yet get got let put say too try did day man men own off few big end far run set top ask bad buy cut eat fix lot low pay per red sit six ten win add age ago air art bit box boy car cup dog dry due ear eye fan fit fly fun gas god guy hat hit hot ice job key kid law lay leg lie map mix nor odd oil pop raw row sad sea sky son sun tax tea tie tip toy war wet won
```

`clean-latin-tokens-v1.txt`:

```text
db ps ws ns nb nt yt lj vb js ts cs rs pr px pt hr id ip dc fb fn gb kb mb tb ms qa ui ux tv pc pm dm gh gp hp np wp vs ai ml os io ci cd ls rm cp mv ln df du wc sh pg tf qt gc vm vi ed cc ld ar nm jq yq rg fd gz xz bz lt gt le ge eq ne sp su nc dd bc bg fg tr uv hg
ua uk en us de fr pl ru es pt nl cz sk ro hu jp cn kr il ca au nz br mx se dk fi ee lv md kz
dsl ecs dct dcs api url sql css git npm ssh cli gui pdf png jpg gif svg xml csv tsv yml env src lib bin tmp log cfg app dev ops aws gcp vpn dns tcp udp ssl tls jwt sdk ide cpu gpu ram ssd hdd usb led lcd rgb hex utf pid uid gid tty pty ctx err req res msg buf ptr len idx num str int vec arc mut pub mod cat sed awk man vim tar zip pwd mcp llm rag gpt seo crm erp kpi roi hrs min sec max avg sum cnt std tbd wip faq eta fyi btw imo lol omg thx pls plz brb idk afk nvm rdp vnc ios mac win web www com org net doc tee yes set let pip npx apt dnf yum zsh scp svn gcc gdb php lua utc gmt est pst cet eet jan feb mar apr jun jul aug sep oct nov dec mon tue wed thu fri sat sun fps rpm kwh mph rem
]] ][ ]; [] ;; .. f; e; i; x; n; w. a, b, x, y. xs; ys; id;
```

`clean-cyrillic-tokens-v1.txt`:

```text
шт грн тис млн ст см кг км тд тп др ін ім вул буд кв рр ща шо чо ше нє ага угу ой ех ах ох ну га да еге ото оце ось он от ті ту цю рук
```

- [ ] **Step 2: Rewrite `recall_v1_baseline_floor` and add two tests**

Report hits, wrong replacements and totals by length bucket (2, 3, 4+) for the default policy. Assertions, default policy (`AutoCorrectPolicy::default()`, no triggers):

```rust
// Ukrainian recall corpus typed on the English layout
assert!(pct(uk.len2.hit, uk.len2.total) >= 80.0);
assert!(pct(uk.len3.hit, uk.len3.total) >= 80.0);
assert!(pct(uk.all.hit, uk.all.total) >= 88.0);
assert!(uk.wrong.len() <= 1);
// english-short-words-v1.txt typed on the Ukrainian layout
assert!(pct(en_short.len2.hit, en_short.len2.total) >= 80.0);
assert!(pct(en_short.len3.hit, en_short.len3.total) >= 80.0);
assert!(en_short.wrong.is_empty());
// existing English corpus floor stays: >= 90%, wrong == 0
```

Keep the trigger and aggressive assertions; set the aggressive wrong-replacement ceiling to the measured count, never above 6.

```rust
#[test] fn short_tokens_typed_on_purpose_are_never_rewritten()
```
For every token of both clean fixtures, and every word of two or three letters in the recall corpora, `english-short-words-v1.txt` and both dictionaries, in the casings as-is, Title and UPPER, typed in its own layout with one trailing space, under the default policy and under default plus `builtin_triggers()`: the decision is never `Correct`. On failure print every offending `token -> replacement`.

```rust
#[test] fn short_cross_layout_pairs_are_acknowledged()
```
For every dictionary word of two or three letters, in both languages: if its typed form in the other layout is a dictionary word of the other language, that typed form must be listed in `short-collisions.txt`.

```rust
#[test] fn floors_other_than_two_keep_their_meaning()
```
Floor 3: `nfr ` → `так `, `yt ` not corrected. Floor 5: neither corrected. Floor 2: `z ` (я) not corrected.

- [ ] **Step 3: Run and confirm failure**

Run: `cargo test -p upyr-core recall_benchmark --locked -- --nocapture`
Expected: FAIL on the 80% floors (about 46% and 33% before the lists).

- [ ] **Step 4: Change the default and fill the lists**

Set `min_word_length: 2` in `AutoCorrectPolicy::default()`.

Ukrainian dictionary: add every word of two or three letters from `fixtures/recall/ukrainian-words-v1.txt` that is not already present. English dictionary: add every word of `english-short-words-v1.txt` that is not already present. Keep each file sorted the way it is today, one word per line.

Then run the three tests and resolve each failure by this rule, in this order:

1. A clean token is rewritten → add its typed form to `short-collisions.txt`. Never remove a token from a clean fixture.
2. `short_cross_layout_pairs_are_acknowledged` fails for a pair → remove the rarer word of the pair from its dictionary and list its form in `short-collisions.txt`; if both are frequent, keep both and list both forms.
3. A recall bucket is under 80% → print the misses. A miss whose typed form is deliberately deferred stays a miss. If a bucket cannot reach 80% without removing a guard, lower that one floor to the measured value rounded down to a multiple of 5 and record the reason in the benchmark document.

- [ ] **Step 5: Fix tests that relied on the old default**

Run: `cargo test -p upyr-core --locked`
For each newly failing test: if it asserts what the default does with a short word, update the expectation to the new behaviour; if it tests another mechanism and used the default only to keep a short word undecided, pin `min_word_length: 4` in that test's policy with a one-line comment saying why. Do not change any benchmark threshold.

- [ ] **Step 6: Record the numbers**

Add `## Update <date of the run>: short words` to `docs/benchmarks/recall-v1.md` with the before/after table by length, the clean-fixture result, the collision list as shipped, and the revised floors. Update the dictionary sizes quoted in that file.

- [ ] **Step 7: Run and commit**

Run: `cargo test -p upyr-core --locked`
Expected: all pass.
`git add -A crates docs && git commit -m "Correct common two- and three-letter words by default"`

### Task 4: Desktop default, config migration, terminal and Enter list

**Files:**
- Modify: `src/config.rs:16` (`CURRENT_CONFIG_VERSION` 12 → 13), `:326` (default 4 → 2), `migrate` after `:1023`, tests near `:1086` and `:1636-1693`
- Create: `tests/fixtures/config/current-v13.toml` (copy of `current-v12.toml` with `config_version = 13`)
- Modify: `src/auto_correct.rs:733-899` (`evaluate_single_word`), `:995` (policy literal)
- Test: `src/config.rs` tests, `src/auto_correct_edge_tests.rs`
- Modify: `docs/reference.md`, `docs/context-correction.md`, `CHANGELOG.md`

**Interfaces:**
- Consumes: `defer_short_collisions` from Task 1; core default from Task 3.

- [ ] **Step 1: Write the failing config test**

```rust
#[test] fn version_13_moves_the_old_default_floor_to_two() {
    let load = |floor: u32| Config::decode(&V12.replace("auto_correct_min_word_length = 5",
        &format!("auto_correct_min_word_length = {floor}"))).unwrap().auto_correct_min_word_length;
    assert_eq!(load(4), 2);
    assert_eq!(load(5), 5);
    assert_eq!(load(3), 3);
    assert_eq!(load(2), 2);
    assert_eq!(Config::default().auto_correct_min_word_length, 2);
}
```

`V12` is `include_str!("../tests/fixtures/config/current-v12.toml")`. Add `current-v13` to the fixture loop at `:1086`.

- [ ] **Step 2: Write the failing adapter tests** in the table style of `src/auto_correct_edge_tests.rs`, default config unless stated

| Path | Typed | Expected |
|---|---|---|
| ordinary app, Space | `yt ` | `не ` |
| ordinary app, Space | `db `, `nb `, `dsl `, `]] `, `f; ` | no correction |
| ordinary app, Space | `nj vb ` | `то ми ` (look-ahead still fixes a listed form; replay the first word's correction as the existing look-ahead tests do, or pin floor 4 there if they replay raw keys) |
| ordinary app, Enter | `];`, `f;` | no correction |
| terminal, Space | `nb `, `dsl `, `dct `, `dcs ` | `ти `, `від `, `все `, `всі ` |
| terminal, Space | `db `, `]] ` | no correction |
| ordinary app, Enter | `nb` | `ти` |
| ordinary app, Space, exception `yt` | `yt ` | no correction |
| ordinary app, Space, floor 5 | `yt `, `nfr ` | no correction |

- [ ] **Step 3: Run and confirm failure**

Run: `cargo test -p upyr --locked version_13 auto_correct_edge`
Expected: FAIL.

- [ ] **Step 4: Implement**

`migrate`: `if version == 12`, replace a stored integer `4` under `auto_correct_min_word_length` with `2`, set `config_version` to 13. `Config::default()` floor 2.

`evaluate_single_word`: when the intended word is on the function's built-in word list, the adjusted policy also sets `defer_short_collisions = false`. Words not on that list keep the guard.

- [ ] **Step 5: Fix tests that relied on the old default** by the rule of Task 3 Step 5.

Run: `cargo test --workspace --all-targets --locked`
Expected: all pass.

- [ ] **Step 6: Documentation**

`docs/reference.md`: the default floor is 2; lone two- and three-letter words are corrected when the result is a common word; forms that are plausible as typed wait for the next word; mid-word correction still starts at four letters. `docs/context-correction.md`: one paragraph on how the look-ahead now mainly serves collision forms. `CHANGELOG.md` under `[Unreleased]` → `### Changed`: the new default, the migration of a stored 4, and how to restore the old behaviour (set the minimum word length to 4).

- [ ] **Step 7: Commit**

`git add -A src tests docs CHANGELOG.md && git commit -m "Default to two-letter correction on the desktop and migrate stored settings"`

### Task 5: WASM default

**Files:**
- Modify: `crates/upyr-wasm/src/lib.rs:129` (default 4 → 2), `:263` (policy literal), the `minWordLength` doc comment near `:38`, the crate README if it states the default
- Test: `crates/upyr-wasm/src/lib.rs` tests

- [ ] **Step 1: Write the failing test**

A default session fed `yt ` suggests `не `; fed `db ` suggests nothing; a session with `minWordLength: 4` suggests nothing for `yt `.

- [ ] **Step 2: Run and confirm failure**

Run: `cargo test -p upyr-wasm --locked`
Expected: FAIL on the first assertion.

- [ ] **Step 3: Implement** the default and documentation changes.

- [ ] **Step 4: Run the full verification**

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --locked
python3 tools/check_privacy.py
python3 -m unittest tools.test_check_site_content tools.test_check_privacy tools.test_check_codebase_graph
```

Expected: every command exits 0.

- [ ] **Step 5: Commit**

`git add -A crates && git commit -m "Default the WASM session to two-letter correction"`

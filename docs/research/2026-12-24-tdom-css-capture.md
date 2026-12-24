# Capture: type-checked CSS for tdom in Pyrefly

Record date: 2026-12-24. Work dates: 2026-12-20 to 2026-12-21.
Branch: `spike/tdom-css`, checked out in a separate git worktree of the Pyrefly checkout (`git worktree list` shows where). All commits are local and none were pushed. This record lives at `docs/research/2026-12-24-tdom-css-capture.md` on that branch.

**How this record was made.** Part of the working record was lost mid-way; the sections marked as reconstructed come from the written records only. Those sections cover the prior-art research, round 1, the independent review and the round-2 rebuild, and they draw on commit messages, `tdom-spike/CSS.md`, the proposal report and a written summary of the earlier part of the effort. The later work was re-checked against the files and commits while this record was written: the held-out evaluation, the fix-loop run, the bool-message fix, the css-tree cross-check and the fragment fix. The rules and counts in sections 2.3 and 2.4 were checked against the code on the branch. Counts were checked against a file, a commit or the run output where one exists; a claim that could only be taken from a written summary is marked as such.

---

## 1. Goal

The owner asked three things in sequence:

1. Is there prior art for making CSS type-checkable, the way the parallel work makes HTML a checked language inside Pyrefly?
2. Research recent ideas in other typed languages, plus Rust CSS libraries, and sketch a proposal for two targets: the `style` attribute in tdom templates, and `.css` files in Pyrefly.
3. Build a small prototype, iterate on it, have it independently reviewed, then fix the findings and do a second round.

The owner stated the purpose: **help agents running on small models write good CSS, and give them fast, specific error messages.** The owner also asked whether Koudai Aono's t-linter would be a better home than Pyrefly.

**Why it matters to Satyrn Canvas (inferred).** Satyrn Canvas is a SwiftUI shell with a WKWebView, over a Python ACP agent that renders its UI with tdom. Whatever an agent writes into a tdom `style` attribute reaches the WKWebView as inline CSS. tdom 0.1.20 does not validate it, and by CSS parsing rules the browser drops a declaration it cannot parse. A unitless `width: 100`, a camelCase `fontSize`, a bool rendered as `visibility: True` or a misspelled keyword therefore fail invisibly at runtime. The spike moves those failures to check time, with messages an agent can act on in one step. If Satyrn Canvas runs an agent loop that type-checks generated components, this checker is the piece that would make CSS mistakes visible to that loop. The review also pointed out that class names, not inline styles, are where the larger opportunity lies (section 6).

---

## 2. What was built

### 2.1 Proposal report (reconstructed)

- **Path:** `reports/Typed CSS for tdom and Pyrefly.md` in the main checkout. **It is untracked and not committed on any branch.**
- **Contents:**
  - Prior art in four groups:
    - CSS values as host-language types: styled-ppx, StyleX, csstype, elm-css, swift-css-types.
    - CSS embedded in strings and checked at build time.
    - Stylesheet and code kept in agreement: typed CSS Modules, stylance, unused selectors in Svelte.
    - The CSS spec's own new types: typed `attr()` and `if()`.
  - A table of Rust CSS crates with their licenses.
  - A phased plan for `style` in tdom:
    - **Phase 0:** only change the schema's type for `style` (a string, a mapping or None), with no checker change.
    - **Phase 1:** check property names in `style` dicts and style strings.
    - **Phase 2:** check keyword values, such as `display: flx`.
    - **Phase 3:** check values in interpolation holes by their place in the CSS grammar, as styled-ppx does.

    The spike did phases 0 to 2, plus a narrower form of phase 3: holes are checked by their Python type, not by grammar position.
  - A scoped plan for `.css` files, which treats a stylesheet as a **symbol source** (class names, custom properties) rather than as a language to lint.
  - The t-linter alternative, open questions, sources, and a short prototype-results section added at the end.
- **Corrections applied after review:**
  - biome_css_parser is 0.7.3 and dual MIT/Apache-2.0.
  - csskit's repository and license were corrected.
  - raffia and swc_css_parser were added.
  - Browser support for typed `attr()` and `if()` was updated.
  - The elm-css description was rewritten.
  - css-tree's lexer and `@vscode/web-custom-data` were added as existing value-grammar data.

  The new elm-css sentence was written without a fresh source check and should be verified before anyone cites it.

### 2.2 tdom behavior probes

- **Paths:** `research_notes/Typed CSS/style_probe.py` and `style_probe2.py` in the main checkout. These are also untracked.
- **Purpose:** they established what tdom 0.1.20 actually does with `style` values (section 4.4).

### 2.3 The checker in Pyrefly

**Base.** The branch was cut from `spike/tdom-intrinsics` at `dd25880867`. That earlier spike checks plain HTML elements in tdom t-strings against a schema module, `tdom.intrinsics`, in which each tag is a function taking keyword arguments typed by a TypedDict. `spike/tdom-intrinsics` has since gained 19 more commits that `spike/tdom-css` does not contain, the last of which adds that spike's record.

**Later integration.** A local `integration` branch ports this spike onto the newer generated element schema and plain-element checker. The generated CSS block is inserted into that schema, and the global `style` type accepts `CSSProperties`. In balanced markup, a `style` whose text or keys are known statically is checked as CSS on any plain element, before the element's own schema call. The results in section 4 were measured on `spike/tdom-css` and were not re-measured on `integration`.

**Scope.** In modules that import tdom, the checker covers the `style` attribute of plain (non-component) elements, and on this branch only of elements that have a usable function in the schema: an element with no schema entry gets no CSS check. The `integration` port lifts that restriction for a `style` known statically. Neither version checks:
- the contents of a `<style>` element, which the HTML scanner skips as raw text;
- `class=` values;
- `style` passed to a component, which is typed as a plain `str` because tdom turns a component's style mapping into a string.

**Activation.** The checker is inert unless `tdom.intrinsics` declares a `css_properties` function. The published tdom 0.1.20 has no `tdom.intrinsics` module at all, so the generated schema file (section 2.4) is copied by hand into an installed tdom package. Runs need Python 3.14 (for t-strings) and a `--python-interpreter-path` that points at the interpreter with that install. `css_vocabulary` is optional. Without it, property names, unknown units, bare numbers and Python-type problems (a `bool`, or `None` inside CSS text) are still checked, but keywords are not validated, a known unit is not checked against the property's kinds, and unit advice defaults to `px`.

**Where it hooks in.** `pyrefly/lib/alt/tdom.rs` scans each t-string into HTML atoms. On a plain element, a `style` attribute written as text in the tag becomes its own CSS value variant that keeps the raw atoms and their source ranges. The element check hands `style` to the CSS module first. If that module cannot see the value statically, the value falls back to the schema's declared `style` type, like any other attribute. Helpers that turn string literals, f-strings and tag text into ranged atoms were added to `tdom.rs` and are shared.

**The CSS module.** `pyrefly/lib/alt/tdom_css.rs` is new, 958 lines.

- **Inputs it handles:**
  - a dict literal, where each string-literal key is a property name and each value is checked by its Python type, or token by token if it is a string literal;
  - a string literal;
  - an f-string passed directly as the `style` value;
  - CSS text written directly in the tag, with or without interpolations.

  An f-string used as a *dict value* is only a `str` to the checker and is accepted unchecked. This is a known miss.
- **Steps for text:**
  1. Infer each interpolation's type once.
  2. Blank out comments, so that source positions are preserved.
  3. Split declarations at top-level semicolons (outside strings and brackets).
  4. Find the top-level colon, drop everything from a top-level `!` onward (which removes `!important` and `! important`), then check the name and the value.
- **Property names:** looked up case-insensitively.
  - Custom properties (`--*`) are accepted with any text value. A `bool` is still rejected, and `None` interpolated into text is still rejected, because both render as words.
  - Vendor-prefixed names (`-webkit-`, `-moz-`, `-ms-`, `-o-`) that the schema does not declare are left alone.
  - An unknown name gets a suggestion. If the kebab-case form of a camelCase or snake_case name is a known property, that form is suggested. Otherwise the nearest known name is suggested: a candidate that differs by one swap of adjacent letters wins, else the nearest by edit distance (Pyrefly's existing `best_suggestion`). There is no prefix step for property names.
- **Token rules for a value.** A value is split into tokens at top-level whitespace, commas and slashes, outside strings and brackets. Then:
  - A number followed by a separate token that is a known unit (`100 px`) gets the space-before-unit message.
  - A token that mixes an interpolation with text, such as `{w}px`, is skipped; its value is known only at runtime.
  - A token that is exactly one interpolation is checked by its Python type (see below).
  - Strings, hex colors, `--` names, anything containing `(` (so `var()`, `calc()`, `url()` and every other function), vendor-prefixed tokens and the CSS-wide keywords are skipped.
  - A number with a unit: an unknown unit is reported, with the nearest known unit suggested. A known unit must belong to a kind the property's vocabulary takes.
  - A bare number: see the number rule below.
  - Anything else must be shaped like an identifier (ASCII letters, digits, `-` and `_`, with at least one letter). Other shapes are skipped. An identifier passes if the property's vocabulary has the open-identifier kind, or if it is one of the property's keywords, complete or fragment. Otherwise it is reported as a bad keyword.
  - With no vocabulary for the property, only unknown units and bare numbers are checked, and unit advice defaults to `px`.
- **Declaration rules.**
  - A property name that contains an interpolation is skipped.
  - A declaration with no top-level colon is reported, unless it contains an interpolation (it might be a whole declaration from a variable), in which case it is skipped. One that starts with `{` gets the braces message instead.
  - In a dict, a key that is not a string literal is skipped, and so is a `**mapping` entry.
- **The number rule.** A literal zero is always accepted. Otherwise:
  - When the number is the **whole value**, it is accepted only if the property's `CSSProperties` field accepts `int` (for integral text) or `float` (for text with `.` or an exponent).
  - When the number is **one token of several**, it is accepted if the vocabulary has the number or integer kind, or if the property has no vocabulary.
  - Interpolated numbers follow the same split. A dict value counts as a whole value. So `rotate: 45` is caught alone, because a lone number is not a complete `rotate` value, but a number passes inside a longer `rotate` value, because `rotate` takes a number as one of its parts.
- **Interpolated values:** checked by type, member by member over a union.
  - `Any` is skipped.
  - `None` is accepted in a dict, where tdom omits the property, and rejected in text, where it renders as the word "None".
  - `bool` is rejected.
  - Numbers follow the number rule above.
  - Literal strings are tokenized and checked; this is how a variable typed `"center" | "flex-start"` is caught.
  - Non-literal `str` values are accepted.
  - Any other type that the field does not accept gets the generic message.
- **Keyword suggestions.** For a bad keyword, the checker searches the complete keywords first, then the fragment keywords, each time preferring an adjacent-letter swap over edit distance. If neither finds a match, it falls back to a prefix: the longest keyword of at least three characters that the typo starts with, so `flexbox` suggests `flex`.
- **Value lists in messages** ("Valid values include: …"):
  - Only complete keywords are listed, and multi-word keywords are dropped.
  - At most twelve are shown, followed by `...` when the property has more.
  - The kinds the property takes are appended, as in "`none`, or a length".
  - Fragment keywords are listed only when the property has nothing else to list. That happens for two obsolete `-ms-` properties (`-ms-scroll-snap-x` and `-ms-scroll-snap-y`).
  - The CSS-wide keywords `inherit`, `initial`, `unset`, `revert` and `revert-layer` are hard-coded in the checker. They are always accepted and never listed.
- **Units.** The unit table is hand-written in the checker: 63 units over seven kinds (length, percentage, time, angle, flex, resolution, frequency). Unit advice names the first kind the property takes, in that order, with one example unit per kind: `px`, `%`, `ms`, `deg`, `fr`, `dppx`, `hz`.
- **The bool message's keyword.** It names the first single-word complete keyword of the property in alphabetical order (the vocabulary is sorted), or `block` when the property has no vocabulary. This is mechanical, not chosen for meaning. For `visibility` it yields `collapse`, which is a doubtful example for most elements; this is a known weakness.

**Messages.** Each message says what to write instead, and lands on the offending key, token or declaration. The full set, as worded in `tdom_css.rs` (capital letters mark the parts that vary):

| Trigger | Message |
|---|---|
| Unknown property name | Unknown CSS property `NAME`. Did you mean `SUGGESTION`? (the second sentence only when there is a suggestion) |
| A declaration with braces, as in a stylesheet rule | A `style` attribute holds declarations without braces, so the browser ignores `{color: red}`. Write `color: red` |
| A declaration with no colon | CSS declaration `TEXT` has no `:`, so the browser ignores it. Write `property: value` |
| A space between number and unit | CSS value `100 px` has a space before its unit, so the browser ignores it. Write `100px` |
| `None` interpolated into text | CSS property `PROP` got `None`, which tdom renders as the text `None`. Leave the declaration out of the string instead |
| A `bool` as a dict value | CSS property `PROP` got a `bool`, which tdom renders as `True` or `False`. Use a CSS value chosen by a condition, such as `"KEYWORD" if cond else None` (`None` omits the property). Valid values include: LIST |
| A `bool` interpolated into text | Same first sentence, then: Interpolate a CSS value chosen by a condition, such as `{"KEYWORD" if cond else ...}`. Valid values include: LIST |
| A number literal as a dict value, where the property takes a dimension | CSS property `PROP` got the number `N`, which tdom renders with no unit, so the browser ignores it. Write a string with a unit, such as `"NUNIT"` |
| An `int` or `float`-typed dict value, same case | CSS property `PROP` got a value of type `int`, which tdom renders with no unit, so the browser ignores it. Write a string with a unit, such as `f"{value}UNIT"` |
| A unitless number in text (or an interpolated literal number) | CSS property `PROP` has the unitless value `N`, which the browser ignores. Add a unit, such as `NUNIT` |
| A number-typed interpolation alone in text | CSS property `PROP` got a value of type `int`, which tdom renders with no unit, so the browser ignores it. Add a unit after it, such as `{value}UNIT` |
| A fractional number where only an integer fits | CSS property `PROP` takes a whole number, not `1.5` |
| A number where the property takes no number and no dimension | CSS property `PROP` does not take a number such as `1`. Valid values include: LIST |
| An unknown unit | `10pz` has an unknown CSS unit `pz`. Did you mean `10px`? |
| A unit of the wrong kind | `200px` is a length, but CSS property `transition-duration` takes a time, such as `200ms` |
| A bad keyword | `TOKEN` is not a valid value for CSS property `PROP`. Did you mean `SUGGESTION`? Valid values include: LIST |
| Any other type the field rejects | CSS property `PROP` got `TYPE`, but takes `FIELD TYPE` |

Kinds are named in messages as: a length, a percentage, a time, an angle, a fraction of the free space, a resolution, a frequency, a number, a whole number, a name, a quoted string.

**Error kinds.** Two new kinds:
- `unknown-css-property` and `bad-css-value`, added in `crates/pyrefly_config/src/error_kind.rs`.
- Enabled in the `legacy`, `default`, `strict` and `all` presets in `scripts/error_presets.json`, but **not in `basic`**. This matches the existing `unknown-html-attribute`.
- Documented in `website/docs/error-kinds.mdx`.

**Tests.**
- `pyrefly/lib/test/tdom_css.rs` has 36 test cases.
- The shared test schema in `pyrefly/lib/test/tdom_intrinsics.rs` gained small hand-written `CSSProperties` and `CSSVocabulary` declarations.

### 2.4 The generated schema

The generator is `tdom-spike/gen_css.py`. It reads mdn-data 2.39.0 (CC0), parses each property's value-definition grammar and writes a block between markers in `tdom-spike/intrinsics.py`. The grammar notation it handles is alternation, `||`, `&&`, juxtaposition, groups and multipliers.

The schema has two TypedDicts, both keyed by kebab-case property name. Each is declared through a function that unpacks it, which is how `tdom.rs` already finds tag schemas.

| Piece | What it encodes | Size |
|---|---|---|
| `CSSProperties` (via `css_properties`) | The Python values tdom renders correctly. A grammar that is only keywords becomes a closed `Literal`, plus the CSS-wide keywords. A grammar where a lone number is a complete value also accepts `float` or `int`. Everything else is `str`. Every field also accepts `None`. | 676 entries, including the `--*` pseudo-property; 675 real properties |
| `CSSVocabulary` (via `css_vocabulary`) | Per property: every lowercase keyword its grammar can contain, plus kind markers (length, percentage, number, integer, time, angle, frequency, resolution, flex, string, open identifier). A keyword that is only valid beside other tokens carries a leading `+` (for example `safe`, which is only valid in `safe center`). | 672 entries, including `--*`; 671 real properties |

**Generator rules**, as needed to rebuild it:
- **Sources:** `css/properties.json` for each property's grammar, and `css/syntaxes.json` for named types.
- **References:** both type references (`<name>`) and quoted property references (`<'property'>`) are expanded recursively, with a guard against cycles.
- **Function arguments contribute nothing.** Neither keywords nor kinds inside a function call in a grammar reach the vocabulary.
- **Leaf types.** The ten kind types map to kind markers. A leaf type that mdn-data names but does not define becomes the open-identifier marker, except `url`, `hex-color` and `dashed-ident`, which add nothing. `<x>` and `<y>` are treated as numbers; without that, `cursor` would be open and `cursor: hand` would pass.
- **Named colors** come from expanding mdn-data's color grammar, so color properties carry the full list of named colors. That is why `color: redd` is caught and gets `red` as a suggestion.
- **"Complete alone"** decides both the `+` fragment marker and the lone-number rule for `CSSProperties`. A term is complete alone if it is any branch of an alternation or of `||`. In juxtaposition or `&&`, a term counts only if every other term is optional. Nothing with a minimum repeat above one counts. A comma next to an omitted optional component is treated as omitted too (this is the comma fix from `1984a06f7b`).
- **`display` is forced to `str | None`** in `CSSProperties`. Its two-keyword combinations such as `inline flex` are left to the vocabulary check.
- **Obsolete properties are kept.**
- **A hand list adds keywords** that browsers accept but mdn-data may lack. It has 10 entries over 6 properties: `appearance: base-select`; `overlay` for `overflow`, `overflow-x` and `overflow-y`; `word-break: break-word`; and five legacy `writing-mode` values. The `word-break` entry is redundant, because mdn-data 2.39.0 already lists `break-word`. So 9 entries over 5 properties actually add something.
- **Empty vocabularies are omitted.** A grammar of literal characters only, such as `0 | 1`, has nothing to check.

The schema's `style` type itself is a string, or `CSSProperties`, or a mapping from string to string, number or None, or None. The mapping arm keeps hoisted, non-literal dicts legal.

### 2.5 Evaluation tools

- `tdom-spike/css_demo.py` is a corpus of realistic tdom templates. It has a clean half of idioms that must stay quiet, and 14 lines marked `# expect:` with an error kind. One marked line plants two mistakes (`width: 100` and `height: w`), so the corpus holds 15 mistakes.
- `tdom-spike/check_demo.py` runs Pyrefly with the `all` preset on a demo file and compares the set of (line, error kind) pairs it reports with the set the `# expect:` markers give. It cannot see message text, a wrong suggestion, or a second error of the same kind on a line that already expects one. It also renders every template with tdom 0.1.20. Its third argument selects the demo file.
- `tdom-spike/csstree_check.js` is a differential check of `CSSVocabulary` against css-tree 3.2.1's lexer. The lexer is forked with the same mdn-data 2.39.0, so a disagreement is a semantic error rather than a difference in data versions.
- `tdom-spike/CSS.md` holds the spike's running findings. Its "Reproduce" section lists the commands.

### 2.6 Commits on `spike/tdom-css`

| Commit | Date | What |
|---|---|---|
| `a2899c52ce` | 2026-12-20 | Check CSS in `style` of plain elements. First `CSSProperties`, two error kinds. |
| `799b0eab68` | 2026-12-20 | Quiet four false positives. Shorten keyword errors. |
| `acd5b51ae5` | 2026-12-20 | Generated `CSSProperties`, corpus, round-1 findings, t-linter comparison. |
| `87a1f37276` | 2026-12-21 | Round 2 rebuild: `CSSVocabulary`, token-by-token checking, own module, ranged atoms. |
| `35f9de9d24` | 2026-12-21 | Bool message names a real keyword. Corpus comment corrected. |
| `2bb13ecd71` | 2026-12-21 | Round-2 findings written into `CSS.md`. |
| `1984a06f7b` | 2026-12-21 | Only complete values are listed. css-tree cross-check script. Comma fix in the generator. |

Across `dd25880867..1984a06f7b`, 15 files changed, with 3,618 insertions and 49 deletions. About 1,360 of the insertions are the generated schema.

---

## 3. Decisions

"Owner" marks a choice the owner made. "Work" marks a choice made during the work, open to revision.

| Decision | Alternatives | Reason | By |
|---|---|---|---|
| Aim errors at small-model agents | General-purpose CSS linting | The stated goal is fast, specific, actionable messages for small models | Owner |
| Prototype in a separate worktree, iterate, change direction if needed | Work in the main checkout | Isolation from other in-flight work | Owner |
| Include Rust CSS libraries in the research | — | Owner request | Owner |
| Get an independent deep review after round 1, then fix and run round 2 in the same effort | Ship round 1 | Owner request | Owner |
| Run the css-tree cross-check, and assess grammars as training data | — | Owner request | Owner |
| Put the checker in Pyrefly, not t-linter | Put it in t-linter's tdom backend | t-linter's interpolation type checking runs only through a language server and a synthesized shadow document, so on that path it sees only generic assignment errors, and its CLI does not run it. t-linter does ship CLI lints with its own wording, so "no custom message" applies only to its type-checker path. Messages such as "renders with no unit" need the Python type of each value, in-process, in CLI runs. A literal-text-only lint would still suit t-linter. | Work |
| No CSS parser dependency; a hand-written scanner over the HTML atoms `tdom.rs` already produces | Depend on a Rust CSS parser | Pyrefly's rule of minimal dependencies, and nothing short of full grammar matching needs a parser | Work |
| Describe CSS as TypedDicts in `tdom.intrinsics` | A Rust-side table; a separate data file read by Pyrefly | Reuses the attribute-schema mechanism one level down. The schema ships with the library, not the checker. | Work |
| Generate from mdn-data | Hand-write; use a Rust crate's property tables | CC0 license, complete, machine-readable grammars | Work |
| Avoid MPL-2.0 crates (lightningcss, cssparser, selectors) | Depend on them | License friction for a Pyrefly fork or upstream. The MPL-2.0 `colored` crate is already in Pyrefly's lockfile, but only as a development dependency, so it sets no precedent for the shipped binary. This is a recommendation in the report, not a ruling. | Work (open to owner) |
| Two TypedDicts (Python values, CSS vocabulary) | One field type for both | Round 1 used one type for both jobs, and that was the root cause of most review findings (section 5) | Work |
| Check token by token against a vocabulary, not full grammar matching | Implement a CSS value-grammar matcher | Far simpler. The cost is that token order and combinations are not checked, and some kinds are accepted alone where the grammar needs a partner (section 4.5). | Work |
| Accept unitless zero; skip vendor-prefixed names and keywords the schema lacks; skip `--*`, `var()`, `calc()`, `url()` and other functions | Check them | Valid or unknowable without a full engine. Mirrors the `data-*` exemption for HTML. | Work |
| List at most 12 keywords, lead with one suggestion | List all | `display` had 66 entries, which a small model cannot use | Work |
| Keep obsolete properties | Drop them | Browsers still honor them (for example `grid-gap`) | Work |
| Add legacy keywords by hand (10 entries, 9 effective) | Trust mdn-data alone | They were false positives in review cases, and browsers accept them | Work |
| Mark keywords that are not complete values (`+safe`) and hide them from lists | Separate TypedDict; ordering tricks | One marker character keeps the schema shape. The checker still accepts and suggests them. | Work |
| New kinds left out of the `basic` preset | Add them to `basic` | Followed the precedent of `unknown-html-attribute`. **This is now flagged as an open question** (section 6). | Work |
| Commit locally only. Do not push, open PRs or file the tdom bugs upstream. | Publish | Spike scope; publishing is the owner's decision | Work, accepted by owner |
| Do not prototype in t-linter | Build a second prototype | Its architecture answered the question | Work |

---

## 4. Results

Labels: **measured** means a number taken from a run; **verified** means checked directly, such as by a test passing or a file inspected; **inferred** means a judgment.

### 4.1 Planted-mistake corpus (`tdom-spike/css_demo.py`)

The same corpus was used in both rounds: 14 marked lines holding 15 mistakes. Between `acd5b51ae5` and `1984a06f7b` only a comment changed. (`tdom-spike/CSS.md` says `widht` "is now a planted case" in round 2. That phrase is misleading: the `widht` line was in round 1, as one of the two misses.)

| Claim | Label | n and conditions |
|---|---|---|
| Round 1 caught 12 of 14 marked lines (13 of 15 errors), with 0 false positives after fixes | Measured (reconstructed) | The first run had 4 false positives, fixed in `799b0eab68`. Misses: `widht: {w}px` (text with interpolation holes), and `align-items: centre`. |
| Round 2 caught all 14 marked lines (15 errors), with 0 false positives | Measured | Pyrefly printed 15 errors. Re-run after `1984a06f7b` with the same result. |
| "0 false positives" means no reported (line, kind) pair outside the expectations | Verified | `check_demo.py` compares only (line, kind) sets, so a wrong message, a wrong suggestion or a duplicate error of an expected kind would not show. The round-2 messages were read by hand in the fix-loop run (section 4.3). |
| Every planted mistake renders without complaint in tdom 0.1.20 | Verified | `check_demo.py` renders each template |
| The browser ignores what those templates render | Inferred | From CSS parsing rules and mdn-data. No browser was run (section 6). |
| The corpus is effectively training data, not a fair test | Inferred | The checker was tuned against it over both rounds |

Examples of the messages produced, as they stand now:
- "Unknown CSS property `fontSize`. Did you mean `font-size`?"
- "CSS property `width` got the number `100`, which tdom renders with no unit, so the browser ignores it. Write a string with a unit, such as `"100px"`"
- "`flexbox` is not a valid value for CSS property `display`. Did you mean `flex`? Valid values include: …"
- "CSS declaration `padding 4px` has no `:`, so the browser ignores it. Write `property: value`"
- "`200px` is a length, but CSS property `transition-duration` takes a time, such as `200ms`"
- "CSS property `visibility` got a `bool`, which tdom renders as `True` or `False`. Use a CSS value chosen by a condition, such as `"collapse" if cond else None` (`None` omits the property). Valid values include: `collapse`, `hidden`, `visible`". The `collapse` example comes from alphabetical order, not from meaning (section 2.3), and is a doubtful choice.

### 4.2 Tests and lint

| Claim | Label | Conditions |
|---|---|---|
| 104 tdom tests pass at round 1 | Measured (reconstructed) | `cargo test -p pyrefly --lib tdom` |
| 118 pass at round 2, 119 after `1984a06f7b` | Measured | Same command. 36 of them are in `tdom_css.rs`. |
| Format and lint pass | Verified | `python3 test.py --no-test --no-conformance --no-jsonschema` exited 0 before `35f9de9d24` and `1984a06f7b`, and passed before `87a1f37276` |
| Full test suite and conformance | **Not run** | — |

### 4.3 Small-model evaluations (round 2)

All of these used a single small, fast language model, at one sampling run each, checked with a debug build of Pyrefly and `--preset default`. The prompts for fresh components gave a short tdom primer and did not mention the checker.

| Claim | Label | n and conditions |
|---|---|---|
| On freshly written components, the checker found 1 real CSS mistake and 0 CSS false positives | Measured | Two files holding 30 components (15 using style dicts, 15 using style strings). The mistake: a variable typed `"center" | "flex-start"` fed to `text-align`, caught through the literal union type. |
| A manual read-through found no CSS mistakes the checker missed | Verified (by reading) | Same 30 components. A single reader, not an exhaustive audit. |
| A port of 8 React components written with camelCase style keys and bare numbers came out correct: 0 errors, and 0 mistakes on reading | Measured | 8 components. The prompt explained tdom's dict form. React habits did not carry over. |
| The sampled model made few CSS mistakes in this small fresh-code run. In this sample, the checker's value lay in one rare slip and in the fix loop. | Inferred | From the rows above; small n |
| Fix loop: given only the 15 error lines from the corpus, the model fixed all 15 correctly in one pass, and a re-check reported 0 errors | Measured | n = 15, one pass, one run. Each diff was inspected and every fix was semantically right. |
| The old bool message ("Use `None` to omit the property") pointed at a wrong fix. The model reasoned past it. | Measured (one instance) | Led to `35f9de9d24`. The new message was not re-tested with the model. |
| With the `basic` preset, the two files of fresh components show 0 errors | Measured | The 30 components only; the React port was not run under `basic`. The new kinds are not in `basic`. |
| The held-out files give the same results after `1984a06f7b` | Measured | Re-checked after the fragment fix |

The review had recommended 50 to 100 components from two or three small models, plus valid inline styles taken from real pages, with precision and recall measured per mistake class. What was done is smaller: 38 components from one model, and no real-page set.

The held-out files live in a temporary scratch directory that is not committed and may already be gone. They are: two files of fresh components, the React source, the port, and the fix-loop copy with its error list.

### 4.4 tdom 0.1.20 behavior (verified with probes)

- tdom renders style dicts and strings without validation. Ints render without units, and bools render as `True` or `False`.
- `None` in a dict omits the property. `None` interpolated into style text renders as the word "None".
- An empty style string omits the `style` attribute entirely.
- A later style attribute overrides an earlier one: a literal `style="color: blue; margin: 0"` followed by `style={ {"color": "red"} }` renders `color: red; margin: 0`.
- A style string is parsed only when it must be: when it is interpolated, or merged with an interpolated style. A literal-only `style="…"` passes through untouched.
- When tdom does parse a style, it splits on every colon. So `background: url(https://…)` raises `ValueError`, and a declaration with no colon also raises.
- `style` accepts only `str`, a mapping or `None`, so a list of pairs raises `TypeError`. The `data` and `aria` attributes accept any dict-able value.

### 4.5 css-tree cross-check (css-tree 3.2.1, lexer forked with mdn-data 2.39.0)

The check compares the **generated vocabulary** with css-tree. It does not run the Rust checker.

| Claim | Label | n and conditions |
|---|---|---|
| css-tree could not parse two of the forked types: `id-selector` and `integer` | Measured | Reported by the script's parse step. Results that depend on `integer` rest on css-tree's handling of that gap. |
| Kind false positives: none. For each kind, one sample string (length, percentage, number, integer, time, angle, frequency, resolution, flex, string, identifier) was tried alone, and no sample that css-tree accepts lacks a marker in the vocabulary. | Measured | 671 vocabularies (the `--*` entry is skipped) × 11 samples, one sample per kind |
| The same run found the reverse gap: in 29 properties (43 items), the vocabulary has a kind marker whose lone sample css-tree rejects. Examples: `box-shadow` and `text-shadow` with a lone length, `rotate` with a lone number, and `font` with six kinds. | Measured | Kinds were unchanged by the later fixes. Consequence: the checker lets a lone length through for `box-shadow`, and the message "Valid values include: `none`, or a length" for `box-shadow` still names an incomplete value. |
| Keyword sets agree, except `text-autospace` (mdn-data lacks its `<autospace>` type, so that property is left open), `path-length` (css-tree lists `0`), and the 9 deliberate extras over 5 properties | Measured | Function arguments excluded. The tenth hand-added keyword, `word-break: break-word`, is not an extra because mdn-data already has it. |
| In 64 properties the "Valid values include" list contained keywords that are not complete values alone (797 keywords). The worst were `box-shadow`, `text-shadow` and `scrollbar-color`, each listing about 190 color names. | Measured | Before `1984a06f7b` |
| After the fix, the fragment marking agrees with css-tree except for `container` (css-tree accepts `size` as a container name) and the nine deliberate extra keywords, which css-tree rejects alone because its grammars lack them | Measured | After `1984a06f7b` |
| `CSSProperties` number types are unchanged by the fragment and comma fixes | Verified | Diff of the regenerated schema |

### 4.6 Speed

| Claim | Label | Conditions |
|---|---|---|
| A release build checks the corpus in 0.06 s warm and 0.69 s cold, including the 676-entry `CSSProperties` | Measured (reconstructed) | Round 1 only. This is the only measurement taken with a release build; all other runs used a debug build. **Not re-measured after round 2**, which added the 672-entry vocabulary. |

---

## 5. Bugs and dead ends

| Problem | Root cause | Fix | Lesson for a rebuild |
|---|---|---|---|
| 4 false positives on the first corpus run: unitless `0`; `display: -webkit-box`; `-webkit-box-orient` | Zero is valid for any length. Vendor names and values are not all in mdn-data. | Accept zero; skip vendor-prefixed names and tokens the schema lacks (`799b0eab68`) | Run a clean idiom corpus before calling anything done |
| A 66-item keyword list for `display` | Listing everything | Lead with one suggestion; cap at 12 | Design messages for the reader's context budget |
| `grid-gap` would have been "unknown" | The generator dropped obsolete properties | Keep them | "Obsolete" in the data does not mean unsupported |
| A message claimed tdom raises on a missing colon | An assumption, not a probe | The message now talks about the browser | Probe runtime behavior before writing a message that claims it |
| The review found: a panic on non-ASCII text; `Any` reported as bool; hoisted style dicts rejected; `"200px"` advised for a duration; false positives on case, comments and `! important`; misses on most non-keyword grammars, multi-token values, interpolated text and f-strings | **One field type did two jobs**: the Python value type and the CSS grammar. There was also byte-offset arithmetic on text. | Split into `CSSProperties` and `CSSVocabulary`; check token by token; scan text as ranged atoms; blank comments rather than strip them (`87a1f37276`) | Model "what Python value renders correctly" and "what CSS text is valid" separately from the start |
| The first draft of the round-2 unit table had three unit names that are not CSS units | Written from memory | Removed before the round-2 commit; the table has 63 units | Check hand-written tables against the spec or mdn-data |
| An empty `Literal[]` was generated | The grammar `0 | 1` has no keywords | Omit empty vocabularies | — |
| An existing test broke when `style` started accepting number-valued mappings | Its fallback case relied on the narrower type | The test now uses `dict[str, list[str]]` | — |
| False positives from review cases: `--a` dashed identifiers; `writing-mode: tb-rl`; `1e3`; `{ color: red }` | Missing token rules; legacy keywords absent from mdn-data | Token rules, the legacy keyword list, exponent parsing, a dedicated braces message | Fuzz with adversarial input, not only realistic input |
| `widht` suggested `right` | Edit distance alone ranks `right` as close | Adjacent-letter swaps rank first | Common typos have shapes; rank for them |
| The bool message steered the fix toward `None` | Advice written for the value, not for the author's intent | The message names a keyword and lists valid values (`35f9de9d24`) | Test messages by having a small model fix from them |
| The new bool message picks its keyword alphabetically (`collapse` for `visibility`) | Mechanical choice | **Not fixed** | Choose example values by meaning, or per property |
| Value lists named fragments (`safe`, `first`, color names in `box-shadow`) | The vocabulary had no notion of "complete value alone" | `+` marker for fragments; the checker hides them from lists (`1984a06f7b`) | An independent oracle (css-tree) finds what self-written tests cannot |
| The first cross-check reported about 5,900 "missing" keywords | css-tree flattens function syntax into sibling nodes, so the check walked into function arguments | The check skips terms between a function and its closing parenthesis | Learn the oracle's representation before trusting its diff |
| `background: red` was marked a fragment | The generator treated a comma in a grammar as required | A comma next to an omitted optional component is also omitted | Grammar-notation details matter for "is this complete?" questions |
| The default `pyrefly check` shows none of the CSS errors | The new kinds are not in `basic` | **Not fixed**; open question | Verify the out-of-the-box experience an agent actually gets |
| One HTML-schema false positive in the held-out run: `aria-busy` reported unknown on `<div>` | A gap in the intrinsics spike's HTML schema at the base commit, not the CSS checker | **Not fixed on this branch** | Held-out runs test every checker that is switched on, not only the one under study |

---

## 6. Open questions, not done, not verified

**Decisions waiting on the owner**
- Should `unknown-css-property` and `bad-css-value` (and perhaps `unknown-html-attribute`) join the `basic` preset? Without that, an agent running a bare `pyrefly check` sees nothing. Alternatively, Satyrn Canvas's own Pyrefly config could set a preset or enable the kinds explicitly.
- Should a neutral JSON form of the CSS data be emitted for t-linter or other tools? It was not started.
- Should the tdom bugs in section 4.4 be reported upstream? They were not filed.
- Should the proposal report and probe files be committed somewhere? They are untracked.

**Planning point from the review.** Checking `class=` names against `.css` files has the highest ceiling of anything in the proposal, because models write `class=` far more often than `style=`. It carries a false-positive risk from utility-class frameworks such as Tailwind, whose class names are not declared in a stylesheet. The review recommended a separate spike, after a held-out corpus shows how often models misname classes. This bears directly on Satyrn Canvas if its agents style UI through classes.

**Directions found but not applied**
- Use css-tree inside the generator, so that "complete value" questions are answered by a real grammar matcher. (Only the cross-check script was built.)
- Put short property and keyword descriptions from `@vscode/web-custom-data` into messages, so a small model can choose a value by meaning, not only spell it right. Untested.
- Typed `attr()` now ships in all three major browser engines. It ties a `data-*` attribute's value to a CSS type, so it could serve as a bridge from Python values in templates to CSS rules. A separate feature.
- The permissive Rust CSS parsers (biome_css_parser, raffia, swc_css_parser) remove the two blockers the proposal gave for the `.css` part: the MPL-2.0 license and a git-only dependency. That part is still deferred, so nothing used them.

**Not done**
- `.css` files as a symbol source (class names, custom properties, go-to-definition, unknown-class checks). Only the proposal exists.
- A style contract for components, and the proposal's phase-3 ideas beyond typed holes.
- Hints for deprecated names (`grid-gap` to `gap`).
- A color kind marker. Because of this, `scrollbar-color: autoo` lists only `auto`, not "or two colors".
- A CSS message for dicts whose value type is a union (such as `dict[str, str | int]`); these get Pyrefly's generic assignment error.
- Checking an f-string used as a dict value.
- Token-precise ranges inside string literals that contain escape sequences. The whole string is underlined.
- Filling `text-autospace`'s keywords, for example from css-tree's patched data.
- Closing the 29-property gap where a kind is accepted alone but the grammar needs a partner (section 4.5).
- Grammar-based fuzzing for false positives: generate valid values, confirm them with css-tree, require silence from the checker.
- A held-out fix-loop benchmark on code the checker was not tuned against, and comparisons between message wordings.
- The evaluation size the review recommended (section 4.3): 50 to 100 components, two or three models, a real-page set, and precision and recall per mistake class.
- Fine-tuning. Section 7 covers the assessment.
- Rebasing `spike/tdom-css` itself. The CSS work was instead ported by hand onto the newer intrinsics line on the local `integration` branch.

**Not verified**
- Speed after round 2, and any timing with a release build after round 1.
- Behavior in the language server (IDE squiggles, hover, quick fixes). Only the CLI was exercised.
- Behavior in WKWebView, or in any browser, for the claim that each flagged value is ignored. That claim rests on CSS parsing rules and mdn-data, not on a browser run.
- Whether the rewritten bool message helps a model more than the old one did.
- The rewritten elm-css sentence in the report.
- The full Pyrefly test suite and conformance with this branch.

---

## 7. What a rebuild should keep, change or skip (suggestions)

**Keep**
- The two-layer schema: a Python-value contract plus a CSS vocabulary, both generated from mdn-data and shipped as TypedDicts in the library's schema module.
- Token-by-token checking with kind markers. It is simple and caught every planted mistake. The cross-check found no lone kind sample that the vocabulary wrongly rejects, though it tested the vocabulary, not the checker, with one sample per kind.
- Messages that name the fix:
  - the kebab-case name;
  - a unit matched to the property's kind;
  - a real keyword for bools, chosen better than alphabetically;
  - at most 12 complete values;
  - errors placed on the exact token.
- The exemptions: zero, vendor prefixes, custom properties, function values.
- The css-tree differential check, run whenever the generator or mdn-data changes.
- The two-step evaluation: a small model writes code unedited, then a small model fixes from the messages alone.

**Change**
- Decide the preset question first. Satyrn Canvas should make sure its agent loop runs with the CSS kinds enabled, whatever upstream decides.
- Replace the hand-tuned corpus as the main measure with a held-out set and a grammar-driven fuzzer. Keep the corpus as a regression test, and make its runner compare message text as well as (line, kind).
- Add a color kind marker and deprecation hints.
- Build further work on the `integration` port rather than repeating the port from this spike's old base.
- Plan the `class=` and `.css` symbol-source work as its own spike if Satyrn Canvas agents style through classes.

**Skip, or defer**
- Fine-tuning a model on grammar-generated data. It is feasible, since every example could be verified by css-tree, tdom rendering and the checker, and mdn-data is CC0. But in this one-model sample the visible blocker was that the `basic` preset hid the diagnostics; the run does not show that CSS knowledge is not a bottleneck for other models. Grammar-sampled values also look unnatural. Use the generator for fuzzing and benchmarking first, and fine-tune only if a target model fails that benchmark.
- Linting `.css` files for their own sake. Biome, Stylelint and csskit already do it. If `.css` files come in, treat them as a symbol source for templates.
- MPL-2.0 Rust dependencies, unless the fork's licensing allows them. biome_css_parser, raffia and swc_css_parser are permissive syntax-only options.

---

## 8. Source records

| Record | Location |
|---|---|
| Spike findings, round 1, round 2, cross-check, reproduce steps | `tdom-spike/CSS.md` on `spike/tdom-css` |
| Proposal and prior-art research | `reports/Typed CSS for tdom and Pyrefly.md`, main checkout (untracked) |
| HTML schema report (companion) | `reports/HTML schema for tdom intrinsic tags.md`, main checkout (untracked) |
| tdom `style` probes | `research_notes/Typed CSS/style_probe.py` and `style_probe2.py`, main checkout (untracked) |
| Intrinsics spike findings (base work) | `tdom-spike/INTRINSICS.md` |
| Checker | `pyrefly/lib/alt/tdom_css.rs`; hooks in `pyrefly/lib/alt/tdom.rs` |
| Tests | `pyrefly/lib/test/tdom_css.rs`; schema fixture in `pyrefly/lib/test/tdom_intrinsics.rs` |
| Error kinds and presets | `crates/pyrefly_config/src/error_kind.rs`, `scripts/error_presets.json`, `website/docs/error-kinds.mdx` |
| Generator and generated schema | `tdom-spike/gen_css.py`, `tdom-spike/intrinsics.py` |
| Corpus and runner | `tdom-spike/css_demo.py`, `tdom-spike/check_demo.py` |
| Oracle cross-check | `tdom-spike/csstree_check.js` |
| Commits | `a2899c52ce`, `799b0eab68`, `acd5b51ae5`, `87a1f37276`, `35f9de9d24`, `2bb13ecd71`, `1984a06f7b` (base `dd25880867`) |
| External data and tools | mdn-data 2.39.0 (npm), css-tree 3.2.1 (npm, bundles mdn-data 2.27.1), tdom 0.1.20 (PyPI), t-linter 0.11.0 |

Where this record and the cited files differ, this record reflects the code on the branch.

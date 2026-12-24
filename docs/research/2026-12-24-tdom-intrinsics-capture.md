# Capture: checking plain HTML elements and ARIA roles in tdom t-strings

Date: 2026-12-24. Repository: a local checkout of `pyrefly-org/pyrefly`. Branch: `spike/tdom-intrinsics`, with backups `spike/tdom-intrinsics-v1` and `spike/tdom-intrinsics-v2`. Base: `tdom` at `cf0834e550`.

This spike builds on the component checker recorded in `docs/research/2026-12-24-pyrefly-capture.md` (on `tdom` and `web`). That record covers the scanner, the parsed-tag model, per-character positions, the import gate, the `children` rules, rename safety and presets for components. None of that is repeated here; this record covers only what the spike added on top.

## 0. How the record was assembled

The work ran on 2026-12-21, from about 02:17 to 05:54 UTC, plus a short follow-up at 12:38 UTC. The record has two breaks, after round 1 and after round 3; the full history was read. The sources are:

- the working messages and progress reports, including the full text of an independent deep review written partway through, and the logged commands and their output;
- the commit history of `spike/tdom-intrinsics` (12 commits on top of `cf0834e550`) and its two backup branches;
- the files on the branch, chiefly `tdom-spike/INTRINSICS.md`, `pyrefly/lib/alt/tdom.rs` and the test files;
- the proposal `reports/HTML schema for tdom intrinsic tags.md` and four research notes under `research_notes/HTML schema for tdom intrinsic tags/`. Both folders are untracked and live only on disk in the main checkout.

The implementation HEAD, `94d17d9fd7`, is the commit the final report names, so the code and the last report describe the same state. The branch HEAD after it adds only this record. Where a number in the working record and the branch disagree, the branch is used and the difference is stated where the number appears.

For this record, these checks were re-run read-only:

- `gen_aria.py --check` and `gen_html.py --check` both exit 0;
- the schema file has 3,593 lines and 240 functions, 127 of them role functions;
- the data files name their sources and versions;
- the licences of both data packages were read from npm;
- the demo's expectation markers were counted with `check_demo.py`'s own pattern.

Test counts were counted statically from the test files. Builds, test runs, timings and real-code runs were not repeated.

## 1. Goal

**What the work set out to do.** tdom's component checker turns `<{Card} title={x}>` into a call of `Card`. Plain elements such as `<a href={x}>`, `<input type="emial">` or `<img src={s}>` were skipped.

The question that started the work was how TypeScript validates HTML in TSX. The answer is that it doesn't, strictly. The framework ships a hand-written table, `JSX.IntrinsicElements`, from tag name to typed attributes, and the checker looks lowercase tags up in it. A short survey of prior art followed:

- lit-analyzer checks tagged HTML template literals, which is the closest match to a t-string;
- Vue, Svelte and Angular lower templates to code and type-check that code;
- kotlinx.html and the Haskell, Rust and Swift DSLs encode nesting in types;
- Scala's `scala-dom-types` generates many typed bindings from one shared schema.

The goal became to give tdom the same thing, in stages:

1. a per-tag attribute schema that tdom would own;
2. Pyrefly checks against that schema for attribute names, literal values and value types;
3. single-attribute accessibility rules, such as a required `alt`, valid `role` values and valid ARIA values;
4. role-dependent ARIA rules, such as `role="checkbox"` requiring `aria-checked`.

The work was run as an overnight spike: commit locally only, no push, no PR, no issues.

**Why it matters to Satyrn Canvas.** Canvas renders its whole UI with tdom inside a Python ACP agent and shows it in a WKWebView, and agents, including small local models, write the components. Most of a panel's markup is plain elements, not components. Five findings bear on Canvas directly:

- **tdom renders most element mistakes silently.** Of the demo's planted mistakes that were rendered, only two raise at render time (`class={42}` and a dict inside a `class` list). A misspelled attribute, a wrong enumerated value, a missing `alt` or a bad `role` all render broken HTML with no warning. The web view will show whatever it gets, so a static check is the only early signal. See 5.2.
- **The messages are designed for a model to act on.** Errors name the tag (`<img>`), not a stub function. A typo among many allowed values reads "`buton` is not a valid `role` on `<div>`" with "Did you mean `button`?", instead of a 127-item list. The commit that added this names small models fixing code as the reason.
- **Nothing is checked without the schema module.** tdom 0.1.20 as published ships no `tdom.intrinsics`. Canvas would have to supply that module in the environment Pyrefly checks against. The spike did this by copying its generated `intrinsics.py` into the installed tdom package.
- **The import gate hides most component files.** Element checks run only in modules that import tdom, as component checks do. Real Satyrn theme files such as `header.py` and `sidebar.py` build templates without importing tdom and were not checked at all until the import was added to copies. See 6.
- **The `basic` preset hides almost all of it.** This is the one place this record states the preset finding in full; other sections refer back here. With no Pyrefly configuration, Pyrefly uses `basic`. `basic` has two effects:
  - It does not check the body of a function that has no return annotation, and agent-written code, especially from small models, often omits return annotations. This was verified: the first accessibility probe reported nothing for this reason.
  - It turns off `missing-argument`, `bad-argument-type` and the new `unknown-html-attribute`. Of the kinds element checks produce, only `bad-unpacking` stays on. This is read from `scripts/error_presets.json`; round 2 verified that its probes reported nothing under `basic`.

  Canvas must ship a configuration or pass `--preset default`, and should expect unannotated functions to go unchecked under `basic`.

## 2. What was built

### 2.1 Research and the proposal

Before any code, the work produced a proposal, `reports/HTML schema for tdom intrinsic tags.md` (about 4,000 words), backed by four research notes: `data_sources.md`, `python_precedents.md`, `tdom_and_pyrefly.md` and `typed_models.md`. Its recommendation:

- **tdom should own the schema.** It would be a neutral JSON file plus a generated, runtime-importable module `tdom/intrinsics.py`, both shipped in the wheel. The other homes were considered and rejected:
  - *Bundled in Pyrefly:* Pyrefly-only, and Pyrefly's finder prefers an installed `py.typed` package over a bundled stub of the same name. A privately named bundled copy is kept only as a fallback if tdom declines.
  - *A `tdom-stubs` package:* it would replace tdom's own inline types.
  - *A JSON file alone:* Python checkers and component authors cannot read it.
- **Shape.** The module has one stub function per tag, taking `**attrs` unpacked from a `TypedDict` of that tag's attributes. Each group of attributes is a functional-syntax `TypedDict`, because only that syntax accepts keys such as `class`, `for` and `aria-label`. Each element's type composes the groups with class syntax. Experiments showed that a stub function gives one precise error per attribute, at the right place. Calling a `TypedDict` class directly gives a single vague `no-matching-overload`.
- **Value types follow tdom's serializer, not HTML validity.** `True` renders a bare name, and `False` or `None` drop the attribute. Anything else is converted with `str`. Only `class`, `style`, `data` and `aria` are special.
- **Data.** The proposal picked html-validate's element metadata as the seed, to be audited against the WHATWG attribute index, W3C webref and MDN browser-compat-data. aria-query would supply ARIA. VS Code's HTML data was rejected, because most of its attributes have no value types and it closes `a/target` to four values.
- **Pyrefly changes.** Look a lowercase tag up in the schema module and check it through the existing call path. Keep hyphens in names. Hard-code the one rule a `TypedDict` cannot express: undeclared non-identifier names such as `data-*`, `hx-*` and `@click` are allowed, but undeclared `aria-*` names are errors.
- **Other tools.** t-linter (v0.11.0, checked 2026-12-18) checks tdom component props only, with no intrinsic-element data. Its design computes an expected type for each interpolation and lets ty, Pyright or Pyrefly check it. That makes it the best way to bring the same checks to other type checkers, if tdom ships the JSON.

The proposal's own first risk was that its runtime facts came from tdom 0.1.13. Round 1 re-checked them against 0.1.20 (see 5.3). A later independent review added a section to the report, "Corrections after review (2026-12-21)". Its points are in 5.7.

### 2.2 Branch history

The `tdom` base branch was being reworked by separate, parallel work while the spike ran, so the spike was rebuilt twice:

| Branch | Base | Content |
|---|---|---|
| `spike/tdom-intrinsics-v1` | `9e6bbf2616` (the older `tdom` history, on `tdom-pre-recut`) | Round 1. `ee9f79af13`: the checker. `a0f4c2e8fe`: a hand-written 19-tag schema, demo and write-up. |
| `spike/tdom-intrinsics-v2` | `4343b933a4` (`tdom` after its squash, before the branch history was rewritten; the same content on today's `tdom` is `613be20ab0`) | Round 2. The round 1 work rebased with the base's `:callback`, comment and class-merging work. Then `8776b964db`, `a3766d8c67`, `281c1f628f`, `948d881e4b` and `60fd4cb0d3`: required attributes, spreads, tag-named errors, a generated ARIA vocabulary and the role-overload experiment. |
| `spike/tdom-intrinsics` | `cf0834e550` | Round 3: a fresh port onto the current base, then the review fixes and the next round. |

Between `613be20ab0` and `cf0834e550`, `tdom` gained four commits. Two of them, `46272e492a` and `cf0834e550`, are docs-only.

The final branch's 12 commits:

| Commit | Content |
|---|---|
| `a5e0305252` | The element checker, ported onto the current base, with tests, the new error kind and its docs entry. |
| `1fb3ef2d62` | Supporting files carried over from round 2: schema, ARIA generator, demo, role-overload probe, write-up. |
| `42cbff9ffa` | Fixes for the review's findings: repeat batching, spread overrides and `open-unpacking`, balance gating, case-insensitive values, `_` names, rewording by function identity, metadata lookup for speed, and a docs section. |
| `24ae3cbda3` | The schema accepts valid static HTML: presence booleans as `""` or their own name, tristate `"undefined"`, all event handlers, microdata. |
| `2cc3551e8f` | `Omit = Literal[False] \| None` on every ordinary attribute, after the first real-code run. |
| `72305ee111` | The HTML part of the schema generated from `@markuplint/html-spec`. |
| `da7f79a223` | The role check: a second call per explicit role, with native states. |
| `0a68a8d876` | Generated `role_<name>` functions and per-element native ARIA states. |
| `339c80227b` | Short messages for a bad keyword among many. |
| `e0ccbc73ab` | Two LSP tests pinning IDE behaviour inside checked elements. |
| `5bc084deae`, `94d17d9fd7` | The round 3 write-up, and the full-suite result. |

Against `cf0834e550`, the branch changes 25 files: 13,457 lines added and 139 removed, most of them data and generated schema. The Rust and docs changes are in:

- `pyrefly/lib/alt/tdom.rs` (778 lines changed) and `pyrefly/lib/alt/expr.rs`;
- `pyrefly/lib/error/collector.rs` and `pyrefly/lib/error/error.rs`;
- `crates/pyrefly_config/src/error_kind.rs` and `scripts/error_presets.json`;
- two test files and the test registration;
- `website/docs/tdom.mdx` and `website/docs/error-kinds.mdx`.

### 2.3 How the element checker works

All of this lives in `pyrefly/lib/alt/tdom.rs`. Its module documentation states the invariants.

**Scanning.** The base scanner recorded only component tags (`<` followed by an interpolation). It now also records plain start tags (`<` followed by an ASCII letter), with the lowercased tag name and that name's source range. One parsing routine serves both kinds of tag, with a flag for the differences:

- *Names.* On an element, an attribute name is lowercased but keeps its hyphens, so `aria-label` matches a schema key. Components keep the base's snake-case rules.
- *Literal values.* On an element, literal text is ASCII-lowercased before checking, because HTML matches enumerated values ignoring ASCII case and the schema spells them in lowercase. A free-text attribute accepts the text either way.
- *Partial values.* Text that contains an interpolation or a `&` character reference is just `str`.
- *Special names.* On an element, `class`, `style`, `data` and `aria` are ordinary keywords typed by the schema. Components keep the base's collapsing of these names. The later CSS work, combined with this spike on the `integration` branch, checks a plain element's `style` as CSS first when its text or keys are known statically; any other `style` value still falls back to the schema, whose `style` type there also accepts `CSSProperties`.

**Balance gating.** While scanning, the parser tracks open tags. A start tag that is neither void nor self-closing must be closed, innermost first, by an end tag with its name, or by `</{...}>` for a component. Elements are checked only in a t-string whose tags balance this way. tdom's parser rejects an unbalanced template, so such a string can never render, and skipping it hides no real error. This keeps non-HTML text such as `t"x <a AND {n}> 3"` from being treated as markup. Components are not gated this way; they keep the base's rule that a `<` before a non-callable value is text.

**Lookup.** The tag is looked up as an export of `tdom.intrinsics`, using the on-demand export lookup that Pyrefly's library support already uses. `del` maps to `del_`, the only tag that is a Python keyword. The element is not checked, and its interpolations are inferred normally, if the export is missing, or if it is not a function or overload whose `**attrs` unpacks a `TypedDict`. A missing module therefore means "check nothing".

**Unknown names.** Before the call, each written name is checked against the schema's `TypedDict` fields. The names are read from the class metadata, without instantiating field types (see 6 for why). An undeclared name is reported as `unknown-html-attribute` ("Unknown attribute `hreff` on `<a>`") in two cases: when it is HTML-like, meaning an ASCII letter followed by letters, digits or `_`; or when it starts with `aria-`. Every other undeclared name, such as `data-id`, `hx-get`, `@click`, `x-on:click` or hyperscript's `_`, is left to frameworks. An undeclared attribute's value is still inferred.

**The call.** Declared names go into one keyword call of the schema function, made with the same synthetic-call entry point components use. Two rules from the base are kept for rename safety: only names with an exact source range become named keywords, and any other name goes in its own unindexed `**` mapping.

- *Repeated names.* tdom merges or overrides these. The first occurrence of each name goes into the main call. Each repeat is checked in a call of its own, together with an opaque mapping, so that only the main call can report a missing attribute. A repeat's value is still type-checked.
- *Spreads.* Each kind of spread value is handled as tdom handles it:
  - A spread typed as a `TypedDict` is passed as it is, so its values are checked against the fields. A variable bound to a dict literal counts, because Pyrefly gives it an anonymous `TypedDict` type: after `attrs = {"href": 1}`, `<a {attrs}>` reports `int` against `href`. The keys of a `TypedDict` spread are not checked for unknown names.
  - Any other mapping, such as a `dict[str, int]` parameter, is passed as an opaque `dict[str, Any]`, because it may hold any attribute.
  - A non-mapping is passed as it is and reported as `bad-unpacking`, as tdom raises for it.
  - A spread that is always `None` passes nothing.
- *Filtered errors.* The call's errors are gathered in a temporary collector. Three kinds are dropped, because tdom lets a written attribute override a spread key and extra spread keys are its normal use: `bad-keyword-argument`, `potential-bad-keyword-argument` and `open-unpacking`.
- *Rewording.* The remaining errors have "function `<the stub's qualified name>`" replaced by "`<tag>`" before they are emitted. The text to replace is built from the resolved function's own identity, so it still works if the schema re-exports or aliases its functions.
- *Overloads.* A schema function may be overloaded. Its declared names are then the union of every overload's fields, and failures read "No matching overload found for `<section>`". This support was kept from the round 2 experiment and is covered by tests; the generated schema has no overloads.

**Short messages for long keyword lists.** This applies when literal text fails an attribute whose type contains more than eight string literals (`MAX_LISTED_KEYWORDS = 8`). The usual message is replaced with "`emial` is not a valid `type` on `<input>`", with two details:

- "Did you mean `email`?", from Pyrefly's existing suggestion search;
- "`type` takes one of 22 keywords, such as …", with three examples.

The field type is read only on this error path, so valid templates cost nothing extra. Short enumerations keep the standard message, which already lists every value.

**The role check.** When `role` is written as literal text, the element's `aria-*` attributes are checked a second time, as a call to `role_<role>` in `tdom.intrinsics`. Hyphens in the role become underscores, and the role text is lowercased like other literal text, so `role="CheckBox"` is checked as `checkbox`.

- *What is passed.* Each declared `aria-*` attribute goes into the role call by name, with value type `object`, because the element call has already checked its value. Spreads and an `aria` mapping are passed opaquely, so a required state is not reported missing when one is present.
- *Unsupported states.* An `aria-*` attribute that the role function does not declare is reported as `unknown-html-attribute`, worded "Attribute `aria-label` is not supported by role `generic`". This covers both states the role does not support and states it prohibits.
- *Missing states.* Missing required states come from the call itself, reworded as "Missing argument `aria-checked` in role `checkbox`".
- *Native states.* Some elements provide ARIA states natively. A checkbox supplies `aria-checked`, a heading `aria-level`, and a progress bar its value range. The schema encodes this as the element function's return type, a `Literal` of those state names. The element call's result is read, and each native state the role supports counts as written. The states are listed per element, without conditions, so `<input type="text" role="switch">` also passes.
- *Skipped roles.* An interpolated role gets no role call. Neither does a role with no function, such as an invalid one that the element call already reported.

**Error plumbing.** There is a new error kind, `unknown-html-attribute`. It is enabled in the `legacy`, `default`, `strict` and `all` presets, not in `basic` (see section 1). It is documented in `error-kinds.mdx` with a `<Since version="1.6.0">` tag. Two small helpers were added to Pyrefly's error crate:

- one adds another collector's errors through a filter-and-transform function;
- one replaces a substring throughout an error's message and details.

The t-string arm in `expr.rs` now calls the renamed `check_tdom_tags`. It still infers every interpolation the checker did not consume, exactly once.

### 2.4 The schema module and its generators

All of this lives under `tdom-spike/` on the branch. Nothing is bundled in Pyrefly. The tests use small inline fake `tdom.intrinsics` modules. The demo installs the generated module into a tdom 0.1.20 virtual environment.

| File | Role |
|---|---|
| `intrinsics.py` | The schema: 3,593 lines and 240 functions (113 element functions and 127 role functions). Two generated blocks sit between BEGIN and END markers. Only the `Omit` alias, the `class`/`style`/`data`/`aria` group and two value aliases are written by hand. |
| `dump_html.py`, `data/html.json`, `gen_html.py` | `@markuplint/html-spec` 5.11.0 (MIT), reduced to neutral JSON. The JSON holds 43 global attributes, 94 event handlers, 113 elements and a native-state map. The generator writes the HTML block. |
| `dump_aria.js`, `data/aria.json`, `gen_aria.py` | aria-query 5.3.2 (Apache-2.0; WAI-ARIA 1.2, DPUB-ARIA 1.0, Graphics-ARIA 1.0), dumped with Node to JSON. It holds 51 attributes and 139 role records, 127 of them concrete roles. The generator writes the ARIA block. |
| `demo.py`, `check_demo.py` | 16 planted mistakes marked `# expect: <kind>`, plus clean templates. The script runs Pyrefly with `--preset all` and compares the set of (line, error kind) pairs with the markers. It then renders some templates with tdom (see 5.2). |
| `roles/` | The round 2 probe for role overloads, kept for reference. |
| `INTRINSICS.md` | The spike's write-up, including reproduction steps. |

Both generators have a `--check` mode that fails if their block in `intrinsics.py` is stale.

**How `dump_html.py` reduces markuplint's data:**

- *Value kinds.* Each value type becomes one of six kinds: boolean, enum, integer, number, text or any. "text" covers URLs, ids, dates, token lists and other microsyntaxes. "any" is any text, including the empty string.
- *Alternatives.* When an attribute has alternative types, some under a condition (such as `input`'s `value` per `type`), they combine to the widest kind, in the order boolean, enum, integer, number, text, any. Alternatives that are all enumerations merge into one enumeration.
- *Enumerations.* Values are lowercased and sorted.
- *What is dropped.* SVG and MathML elements are dropped, along with any element whose name contains `:`. Elements and attributes that markuplint marks obsolete or non-standard are dropped, and so are experimental elements.
- *Requirements.* An attribute is `required` only when markuplint requires it without a condition.
- *Shared groups.* Shared attribute groups other than the HTML globals, the event handlers and ARIA, such as table cells' `colspan`, are folded into each element that uses them.
- *Native states.* An element lists a state natively in two cases: when one of markuplint's `without` rules says to set an attribute instead of that state, or when the state appears in the element's `implicitProperties`.

**How `gen_html.py` writes the HTML block:**

- Attributes with `:` or `*` in the name, such as `xml:lang` or `msg-*`, are skipped.
- Kind "boolean" becomes `True`, `""` or the attribute's own name.
- Kind "enum" becomes its literals, plus `True` if the empty string is one of them.
- Kind "integer" becomes `int | str`, and kind "number" becomes `int | float | str`.
- Kind "text" becomes `str` only.
- Kind "any" becomes `True` or `str`.
- Every optional attribute also takes `Omit`. A required attribute is wrapped in `Required` and takes no `Omit`.
- An element's own version of a global attribute is skipped. The same applies to `role`, `class` and `style` (see 7 for the gap this leaves for `data`).
- Each element function returns `None`, or a `Literal` of its native states.

**How `gen_aria.py` writes the ARIA block:**

- *Value types:*
  - ARIA booleans become `"true"` or `"false"`, plus `"undefined"` only where aria-query flags it.
  - Tristates always get `"mixed"` and `"undefined"`.
  - Tokens become literals.
  - Integers and numbers also accept `str`.
  - Ids, id lists, strings and token lists become `str`.
- *`role`.* The `Role` alias is the 127 concrete role literals plus `Omit`, so `role={None}` and `role={False}` pass.

**The value rules that result,** following how tdom renders a value:

- *Omitting.* An optional attribute accepts `False` and `None`, through `type Omit = Literal[False] | None`, because tdom omits the attribute for both.
- *`True`.* `True` renders a bare name, which HTML reads as the empty string. So `True` is accepted in only three cases:
  - presence booleans such as `disabled`;
  - enumerations that list the empty string, such as `hidden`, `contenteditable` and `crossorigin`;
  - attributes the source types as any text, such as `title`, `alt` and `download`.

  URL, id, date and token-list attributes take `str` only. That is why `href={flag}` with a `bool` is an error.
- *Presence booleans* also accept `""` or their own name as text.
- *Required attributes* take neither `True` nor `Omit`, unless their kind allows `True`.
- *Numbers.* Numeric attributes accept `int` or `str`, because literal text reaches the checker as a string literal.
- *Pseudo-booleans.* "true"/"false" attributes such as `aria-expanded` and `draggable` take the strings, not `bool`. `aria-expanded={is_open}` with a `bool` is therefore an error, because `True` would render a bare name. The `aria` mapping is different: tdom converts its `bool` values itself.
- *tdom's specials:*
  - `class` takes `str`, a sequence of `str | None`, a mapping, or `None`. tdom 0.1.20 raises on nested lists.
  - `style` takes a string or a mapping, and `data` and `aria` take mappings.
  - `Omit` is not applied to these, because `class={False}` raises in tdom.
- *Required.* Only three attributes in the HTML block are `Required`:
  - `img` `alt`, as an accessibility rule (WCAG 1.1.1), with `True` allowed for a decorative image;
  - `data` `value`;
  - `track` `src`.

  Conditional requirements are not encoded, such as `input` `alt` for `type=image`, or `img` `src` or `srcset`.
- *Builtin shadowing.* Element functions named `object`, `input` and `map` shadow builtins. The module therefore imports `builtins` and writes `builtins.object`. The review found that ty, Pyright and mypy otherwise reject every `Mapping[str, object]` annotation in such a module.

**Role functions.** Each `role_<name>` takes the role's supported states minus any it prohibits. Required states are marked `Required`, and every value is typed `object`. Roles without prohibitions share one `TypedDict` of the global states.

- *The 12 roles that require a state:* checkbox, combobox (two states), heading, menuitemcheckbox, menuitemradio, meter, option, radio, scrollbar (two states), slider, switch and treeitem.
- *The 11 roles that prohibit states:* caption, code, deletion, emphasis, generic, insertion, paragraph, presentation, strong, subscript and superscript.

**Native states** per element:

| Element | Native states |
|---|---|
| `input` | `aria-checked`, `aria-valuemax`, `aria-valuemin`, `aria-valuenow` |
| `h1` to `h6` | `aria-level` |
| `meter` | the three value states |
| `progress` | `aria-valuemax`, `aria-valuenow` |
| `option` | `aria-selected` |
| `select` | `aria-multiselectable` |
| `button` | `aria-expanded` |

### 2.5 Tests and docs

- `pyrefly/lib/test/tdom_intrinsics.rs` holds 47 element tests (`testcase!`), using small fake `tdom.intrinsics` modules. One test turns on `potential-bad-keyword-argument` and `open-unpacking`, which are off by default, to prove that element calls stay quiet under `strict`.
- `pyrefly/lib/test/lsp/tdom_intrinsics.rs` holds 2 LSP tests:
  - an interpolation inside a checked element keeps hover, definition and references;
  - an attribute name has no definition.
- `website/docs/tdom.mdx` gains a "Plain HTML Elements" section with an "ARIA roles" subsection, with examples of the messages. Its Limitations list gains the balanced-but-not-HTML gap and loses the old "plain elements are not checked" line.

## 3. Example inputs and the diagnostics they should produce

All rows assume a module that imports tdom, the generated schema installed as `tdom.intrinsics`, and the `default` preset or stricter. Messages are as recorded in the write-up, the docs and the tests. Rows marked "(test)" are taken from a unit test, which uses a small fake schema; rows marked "inferred" were not run in that exact form.

| Template | Expected diagnostic |
|---|---|
| `t'<a hreff="/x">x</a>'` | `unknown-html-attribute`: Unknown attribute `hreff` on `<a>`, underlining the name. |
| `t'<a hreff={missing}>x</a>'` | `unknown-html-attribute` for `hreff`, and the value is still inferred, so `missing` is also reported as an unknown name. (test) |
| `t'<div aria-lable="x">x</div>'` | `unknown-html-attribute` for `aria-lable`. |
| `t'<div href="/x">x</div>'` | `unknown-html-attribute`: `href` is not declared on `div`. |
| `t'<a data-id="7" hx-get="/h" @click="f" _="on click">x</a>'` | No error: framework names are not checked. |
| `t'<A HREF={123}>x</A>'` | Checked as `a` with `href`: `int` is not assignable to `href`. (test) |
| `t'<form method="put">x</form>'` | `bad-argument-type`: `Literal['put']` is not assignable to `method`, whose type lists dialog, get, post, `False` and `None`, "in `<form>`". |
| `t'<form method="POST">x</form>'` | No error: literal text is compared ignoring ASCII case. |
| `t'<input type="emial" />'` | `bad-argument-type`: "`emial` is not a valid `type` on `<input>`", with details "Did you mean `email`?" and "`type` takes one of 22 keywords, such as …". |
| `t'<input type="EMIAL">'` | The message shows the lowercased text, `emial`. (test) |
| `t'<div role="buton">x</div>'` | `bad-argument-type`: "`buton` is not a valid `role` on `<div>`", with "Did you mean `button`?". |
| `t'<div aria-live="loud">x</div>'` | `bad-argument-type` with the standard message, which lists all three values. Inferred from the eight-literal rule; the demo records only the kind. |
| `t'<a href={flag}>x</a>'` with `flag: bool` | `bad-argument-type`: `href` takes `str` only, so `True` is not allowed. |
| `t'<button aria-expanded={expanded}>x</button>'` with `expanded: bool` | `bad-argument-type`: ARIA true/false attributes take the strings. |
| `t'<a aria-current={"page" if here else False}>x</a>'` | No error: `False` omits the attribute. |
| `t'<div class={42}>x</div>'` | `bad-argument-type`. tdom also raises. |
| `t'<img src={src} />'` | `missing-argument`: Missing argument `alt` in `<img>`. |
| `t'<img src={src} alt>'` | No error: a bare `alt` marks a decorative image. |
| `t'<img src={src} alt={None} />'` | `bad-argument-type`: a required attribute does not accept `None`. |
| `t'<img src="a.png" {none}>'` with a spread that is always `None` | `missing-argument` for `alt`: the spread passes nothing. (test) |
| `t'<input disabled="disabled" required="">'` | No error. |
| `t'<del title={1}>x</del>'` | Checked through `del_`: `int` is not assignable to `title`. (test) |
| `t'<button {s}>x</button>'` with `s: str` | `bad-unpacking`: "Expected argument after ** to be a mapping, got: … in `<button>`". tdom raises too. |
| `attrs = {"href": 1}`, then `t'<a {attrs}>x</a>'` | `bad-argument-type`: a dict literal is checked key by key, so `int` is not assignable to `href`. (test) |
| `t'<a {m}>x</a>'` with `m: dict[str, int]` | No error: an opaque mapping. (test) |
| `t'<a {attrs} href="y">x</a>'` with a `TypedDict` spread that has `href` | No error: the written attribute overrides the spread's key. |
| `t'<img {attrs}>'` with `attrs: dict[str, str]` | No error: an opaque mapping may supply `alt`. |
| `t'<img class="a" class="b" src="x" alt="">'` | No error: repeats are checked apart and do not hide required attributes. |
| `t'<a href="/x" href={1}>x</a>'` | The repeat is still type-checked: `Literal[1]` is not assignable to `href`. (test) |
| `t'<input disabled={is_off:callback}>'` with `is_off` returning `bool` | No error: tdom calls the value and passes the result. (test) |
| `t'<a href={label:callback}>x</a>'` with `label` returning `int` | `bad-argument-type`: `int` is not assignable to `href`. (test) |
| `t'<a href={42:callback}>x</a>'` | "Expected a callable, got `Literal[42]`". (test) |
| `t'<div role="checkbox" tabindex="0">Remember me</div>'` | `missing-argument`: Missing argument `aria-checked` in role `checkbox`. |
| `t'<div role="CheckBox">x</div>'` | Checked as `checkbox`: Missing argument `aria-checked` in role `checkbox`. (test) |
| `t'<span role="generic" aria-label="Note">x</span>'` | `unknown-html-attribute`: Attribute `aria-label` is not supported by role `generic`. |
| `t'<div role="checkbox" aria-checked="false" aria-pressed="false">x</div>'` | `unknown-html-attribute` for `aria-pressed` against role `checkbox`. |
| `t'<input type="checkbox" role="switch">'` | No error: the checkbox natively supplies `aria-checked`. |
| `t'<input type="text" role="switch">'` | Also no error, because native states are listed per element without conditions. Inferred. |
| `t'<div role={r} aria-checked="true">x</div>'` | Only the role's type is checked; there is no role call. |
| An overloaded schema function, as in the role-overload probe | "No matching overload found for `<section>`". (test) |
| `t'<my-widget foo="1">x</my-widget>'` or SVG content | No error: no schema entry means not checked. |
| A comment such as `<!-- <a hreff="x"> -->` | No error: tags inside comments are ignored. (test) |
| `<script>` content such as `if (a <b)` | No error: raw-text content is ignored. Tags after the end tag are still checked. (test) |
| `t'<a hreff="x">'` alone, unclosed | No error: the t-string does not balance, so it is not markup. (test) |
| `t"x <a AND {n}> 3"` | No error: the tags do not balance, so the string is text. |
| `t"expected <img {n}> got"` with `n: int` | Known gap: still checked as HTML. From the code, expect a missing `alt` and a `bad-unpacking`. Inferred; not run in its current form. |
| `t'<a hreff="x">x</a>'` in a module that never imports tdom | Nothing, because of the import gate. |
| Any of the above with no `tdom.intrinsics` module | Nothing for elements; components are still checked. |

## 4. Decisions

O means the owner decided. W means the work proposed it and the owner accepted it, usually by approving the plan or round that contained it. W* means the work decided it during implementation.

| # | Decision | Alternatives | Reason | By |
|---|---|---|---|---|
| 1 | tdom owns the schema, as neutral JSON plus a generated `tdom/intrinsics.py` | Bundle in Pyrefly; `tdom-stubs`; JSON only | Versioned with the runtime rules it encodes; usable by every checker and by component authors; Pyrefly's finder would shadow a bundled `tdom` stub | W |
| 2 | One stub function per tag, `**attrs` unpacking a `TypedDict` | Call the `TypedDict` class | Precise per-attribute errors at the right place; a class call gives one vague overload error | W |
| 3 | Functional `TypedDict` groups composed by class syntax | Class syntax with renamed keys (Ludic's `class_`) | Real HTML names, including `class`, `for` and `aria-label`, can be keys | W |
| 4 | Value types follow tdom's serializer, not HTML validity | Types from the HTML spec alone | The real bugs come from the serializer (`aria-expanded={False}` disappearing; `True` writing a bare name) | W |
| 5 | Spike branches from the committed `tdom` HEAD, without the owner's uncommitted `:callback` work | Commit that work first | The callback work was separate from intrinsic tags | O, on W's recommendation |
| 6 | Unknown attributes on plain tags are errors, with their own error kind | Check values only | Most useful check; a dedicated kind can be turned off without losing call checks | O (errors), W (own kind) |
| 7 | Check undeclared HTML-like names and every `aria-*` name; leave other names to frameworks | Check all; check none | Follows TypeScript's identifier rule; ARIA is a closed vocabulary | W; tightened to "starts with a letter" after review (W*) |
| 8 | No schema module, or no entry for a tag, means "not checked" | Report unknown tags | Works with tdom as published; custom elements and SVG pass | W |
| 9 | Merge the callback work first, then Tier 1, then the rest | Spike on the old shape | The spike's restructuring conflicted with it | O |
| 10 | Accessibility in three tiers: single-attribute (schema), cross-attribute (role rules), structural (outside the type checker) | Put all accessibility rules in Pyrefly | Structural rules need the whole tree and runtime values; better served by html-validate or axe on rendered output | W |
| 11 | An independent deep review of research and rounds 1 and 2, then the fixes and its proposed next round | Continue without review | Owner's request | O |
| 12 | Role rules through a second call to `role_<name>` | Overloads per element keyed on `role`; a rule table inside Pyrefly | Overloads made every role error `no-matching-overload`, gave a misleading "closest match" for a bad role, and would need about 880 to 4,700 overloads. A rule table inside Pyrefly would give better messages but puts HTML knowledge in the type checker, against the design and likely upstream resistance | W* (round 2 verdict), confirmed by the review (W) |
| 13 | Reword call errors to name `<tag>` | Leave "in function `tdom.intrinsics.img`" | Readable for people and models; rewording works from the resolved function's identity | W* |
| 14 | Check elements only in t-strings whose tags balance | Check flow into `html()`; check every t-string | Cheapest fix the review offered; an unbalanced template cannot render | W* |
| 15 | Lowercase literal text on elements before checking | Case-variant literals in the schema | HTML enumerated values ignore ASCII case | W* |
| 16 | `False` omits an attribute, like `None` (`Omit`) | `None` only | The one real-code false positive (`aria-current={"page" if here else False}`); tdom renders both the same | W* |
| 17 | Generate the HTML schema from `@markuplint/html-spec` | html-validate (the proposal's seed) | Plain JSON, MIT, per-attribute types, requirements, implicit and permitted roles; html-validate's metadata is JavaScript with embedded functions | W (review proposal, owner asked for it to be done) |
| 18 | Encode native ARIA states as the element function's return type | A separate table; a Pyrefly-side rule | Keeps the knowledge in the schema; removed the one role false positive on real code | W* |
| 19 | Shorten errors for unions of more than eight string literals | Rely on Pyrefly displaying an alias name | Pyrefly shows an alias name only for a nested union, never for a top-level parameter type | W* |
| 20 | `img` `alt` is `Required`; `src` is not | Require both (round 2) | WCAG for `alt`; HTML allows `src` or `srcset` | W* |
| 21 | Role-call values typed `object` | Leave them implicit | Implicit `Any` raised `partially-unknown-type` under `all`; values are already checked by the element call | W* |
| 22 | Drop spread-override and `open-unpacking` errors from element calls | Report them | tdom lets a written attribute win and allows extra keys | W* |
| 23 | Leave the import gate as the base defines it | Change it on the spike | The base branch belongs to separate work; recorded as the leading gap | W* |
| 24 | Rebuild round 3 as a fresh port plus separate fix commits | Replay old commits | Replaying would conflict at every step; backups kept as `-v1` and `-v2` | W* |
| 25 | `unknown-html-attribute` is off in `basic` | On in `basic` | Matches `missing-argument` and `bad-argument-type`, which `basic` also hides | W* |
| 26 | Local commits only; no push, PR or issues | — | Proposed in the spike plan; the owner's go-ahead accepted it | W |

## 5. Results

Marks: **measured** means a number was recorded from a run. **Verified** means a run or test confirmed it. **Inferred** means reasoned from code or documents without a run. n is the number of runs or cases. Unless stated, runs were on macOS arm64 with a debug build, under Python 3.14.

### 5.1 Checker correctness

| Claim | Mark | n and conditions |
|---|---|---|
| Round 1: 12 of the new tests failed before the change (all of them expecting errors); the 10 no-false-positive tests passed before and after. | verified | round 1, 22 then 23 tests |
| Round 2: 98 tdom tests passed, 65 component and 33 element. The round 2 write-up says 35 element tests; the branch has 33. | measured | n = 1 |
| At the round 3 port (`a5e0305252`): 114 tests passed, 81 component (79 `testcase!` and 2 plain tests) and 33 element. The working record split this as 79 and 35; the total agrees. | measured | n = 1 |
| Final: the last recorded run of the `tdom_` filter passed 128, before the two LSP tests were added. At HEAD, 130 tests match by static count (81 component, 47 element, 2 LSP). | measured (128); counted (130) | not re-run for this record |
| Full suite, round 1: 12,826 passed, 1 failed, 3 ignored, 1 filtered out. | measured | n = 1 |
| Full suite, round 2: 12,841 passed, 1 failed, 3 ignored, 1 filtered out. | measured | n = 1 |
| Full suite, round 3: 12,873 passed, 1 failed, 3 ignored. The first round 3 run stopped at 7,221 of 12,878 on a stack overflow. | measured | n = 2 runs |
| The failure each time was `test_reference_code_lens_does_not_block_interactive_references`, which passes alone. | verified | 3 of 3, in each round |
| The filtered-out test, `test_protocol_overloaded_generic_self_non_conforming_still_rejected`, overflows the stack on a debug build even when run alone, and has no t-strings. | verified | each round |
| Lint is clean apart from one existing warning in `pyrefly_graph`. | verified | per commit |
| Each review fix was test-first. Five new tests failed before the fixes. The re-export test passed at once, because the port already used the function's identity. | verified | round 3 |
| Every interpolation is inferred exactly once, including inside unknown attributes, unchecked tags, repeats, nested t-strings and format specs. | verified by the review | probes with `reveal_type` and unknown names, plus reading the code |
| The `:callback` false positive that a round 1 `bug` test pinned went away once the base's callback work was merged. The test became real checks in both directions. | verified | round 2 |

### 5.2 Demo: Pyrefly versus tdom's runtime

`check_demo.py` compares Pyrefly's output with the markers as sets of (line, error kind) pairs. It then renders only the functions whose parameters are all `str`, `int`, `bool` or `str | None`, with one fixed sample value each; a `bool` is always `True`. The functions `nav`, `nav_link`, `menu_button` and `avatar` are never rendered.

| Claim | Mark | n and conditions |
|---|---|---|
| Round 1: 19 hand-written tags, 9 planted mistakes. The (line, kind) pairs matched exactly, with nothing on the clean templates. | verified | n = 1 |
| Round 2: 13 planted mistakes, matched exactly. Of these, 2 raised at render time and 11 rendered wrong HTML with no warning. | verified | n = 1 |
| Final: 16 planted mistakes (9 `bad-argument-type`, 5 `unknown-html-attribute`, 2 `missing-argument`), matched exactly (`missing: none / unexpected: none`) with the generated 113-element schema. `INTRINSICS.md` says 17; that count also matched a docstring line that mentions the marker. | verified | n = 1, `--preset all` |
| Among the rendered functions, only `class={42}`, a dict inside a `class` list and the unbalanced non-HTML string raise. Every other rendered mistake renders silently. | verified | n = 1 render per rendered function |
| With tdom 0.1.20 as published, without an `intrinsics` module, the demo reports 0 errors. | verified | n = 1 |
| Under `basic`, nothing from these checks shows (see section 1). | verified for the round 2 probes; inferred for the final kinds | — |

### 5.3 tdom 0.1.20 runtime facts the schema follows

These were read from tdom 0.1.20's processor and confirmed by renders. They correct the proposal, which was based on 0.1.13.

| Behavior | Mark |
|---|---|
| `class` accepts `str`, a mapping (values tested for truth), a sequence of `str` or `None`, or `None`. A nested list or dict inside the list raises. Literal and interpolated `class` accumulate. | verified |
| `style` accepts `str`, a mapping (its `None` values are dropped) or `None`, and accumulates. | verified |
| `data` and `aria` accept a mapping or `None`. Inside `aria`, `True` and `False` become `"true"` and `"false"`. Inside `data`, `True` is bare and `False` drops. A partly interpolated `data` or `aria` value raises. | verified |
| Any other attribute: `True` renders bare, `False` and `None` omit, and anything else is converted with `str`. So a top-level `aria-expanded={False}` disappears. | verified |
| A spread must be a mapping or `None`; each item goes through the same rules. | verified |
| Format specs include `:safe`, `:unsafe` and the new `:callback`, which calls the value. | verified |
| tdom has no attribute schema and does not validate names; `htmlspec.py` holds only the void, raw-text and SVG case-fix lists. | verified |
| Unclosed tags and `</>` closers raise, which is what makes balance gating safe. A SQL-like string with `<a AND {n}>` raises too. | verified |
| `class={False}` raises, so `Omit` is not applied to tdom's specials. | verified |

### 5.4 Real code

Method: the owner's projects were copied to a scratch area, leaving the originals untouched. The copies covered storyville, themester, tdom-svcs, satyrn-ai-theme, my-blog-theme and tdom's examples. Files were chosen by a regex for a t-string containing `<`, which selected 356 files. `import tdom` was prepended to each. Pyrefly (debug build, `--preset default`) was run twice per project: once as a baseline without the schema, and once with the schema. The runs used the owner's t-strings workspace interpreter. The schema was supplied by putting a copy of the local tdom package, with `intrinsics.py` added, first on the search path. The version of that local tdom package was not recorded.

| Claim | Mark | n and conditions |
|---|---|---|
| A first run, before the import was prepended, reported 0 errors, including the baseline. The cause was the import gate: component modules such as `sidebar.py` do not import tdom. | verified | n = 1 |
| Baseline errors per project, in the order above: 7, 14, 130, 0, 0, 0. | measured | n = 1 |
| The first schema run, with the 19-tag schema, added 3 errors: 2 in tdom-svcs and 1 in satyrn-ai-theme. | measured | n = 1 |
| After `Omit`, the schema run gave 7, 14, 132, 0, 0, 0: exactly 2 added errors, both true. | verified | n = 1 |
| True positive: in tdom-svcs, `<button {disabled_attr}>` in `manual_verification.py` spreads a string (`Literal['', 'disabled']`), which tdom rejects at render time. | verified | — |
| True positive: in tdom-svcs's ARIA middleware example, an `<img>` without `alt`, which is deliberate. | verified | — |
| False positive found and fixed: a Satyrn theme sidebar used `aria-current={"page" if … else False}`. Fixed by `Omit`. | verified | — |
| False positive found and fixed: Pico CSS's `<input type="checkbox" role="switch">` was flagged by the first role check. Fixed by native states. | verified | — |
| "About 900 schema-covered tags" is an estimate. A regex found 901 start-tag-like matches for the 19 tag names, across every Python file in the copies. | estimate | regex count, not a checker count |
| With the generated 113-element schema and the role check, the same projects still report only the 2 true positives. | verified | n = 1 run after each change |
| Which tdom version the overlay copy was. | not verified | not recorded |

### 5.5 Speed

| Claim | Mark | n and conditions |
|---|---|---|
| Review, before the fixes: 12,000 `<a href={u}>` tags took 16.9 s against 8.9 s for 12,000 direct calls of the same stub. Tags with no schema took 0.4 s. | measured | debug, n = 1 |
| After the schema grew in round 3: 28.7 s against 14.9 s, about 1.9 times. | measured | debug, n = 1 |
| After reading field names from metadata instead of instantiating field types: 16.7 s against 14.9 s, about 1.1 times. | measured | debug, n = 1 |
| Release build, 12,000 tags in 200 functions of 60 tags each: elements checked (including 3,000 role calls) took 1.41 to 1.42 s, and the same calls written directly took 1.37 to 1.40 s. That is about 1.03 times, under the review's 1.5 times target. Without the schema, the tags took 0.10 s, after a first run of 0.46 s. | measured | release, n = 3 per variant |
| Conditions of that run: `--preset default`, against a three-line stand-in `tdom` module (not tdom 0.1.20) plus the generated schema. The direct-call file reported 3,000 `bad-argument-type` errors (a string passed to `aria-pressed`), so the baseline is not error-free. | measured | — |
| Cost is linear: 120,000 tags (2,000 functions of 60 tags; a 122,001-line file) took 13.79 s, about 115 µs per tag. A 123-line file of 120 tags took 0.07 s. | measured | release, n = 1 each |
| Cost follows Pyrefly's call matching, which is proportional to the callee's parameter count. Three probes of 12,000 calls each were run. A 190-key `Unpack[TypedDict]` function took 0.65 to 0.66 s, and the same 190 parameters written keyword-only took 0.62 to 0.63 s. A 4-key function took 0.09 to 0.10 s. The element functions have about 250 parameters. | measured | release, n = 2 each |
| For a Canvas panel of a few hundred tags this is tens of milliseconds. | inferred | from the per-tag figure |

### 5.6 Editor behavior and incremental checking

| Claim | Mark | n and conditions |
|---|---|---|
| Under `pyrefly check --watch`, adding an attribute to the schema or removing one re-reports the template within seconds, in both directions. | verified | n = 1 each direction |
| An interpolation inside a checked element keeps hover, go-to-definition and references, so renaming a variable rewrites it in the template. | verified | LSP test |
| An attribute or tag name has no hover, definition or references. The cursor finds only the enclosing t-string. This is the same for components. | verified | LSP test |
| Renaming a component parameter does not rewrite template attributes. Attribute completion does not exist. | verified (rename); inferred (completion: there is no code for it) | — |
| `# pyrefly: ignore[...]` works on the new kind and on reworded errors. | verified by the review | 2 suppressions |

### 5.7 Research claims checked by the review

| Finding | Mark |
|---|---|
| Accurate: t-linter checks components only, and its shadow-document design is as described. Also accurate: the ty, Pyright and mypy issue states cited; html-validate 11.30.0 (MIT, metadata is JavaScript); aria-query 5.3.2 (127 concrete roles, 51 attributes); webref's 66 attribute-value pairs; BCD (CC0, 153 deprecated attributes); lit-analyzer's unknown-attribute rule being off by default; TypeScript's non-identifier rule; tdom 0.1.20 as the latest release, with `htmlspec.py` and `py.typed` on main. | verified (sources fetched) |
| Wrong: "a spec-conformant checker rejects undeclared keywords on an open TypedDict". python/typing #2272 (merged 2026-04-25) lets the conformance suite accept either behaviour. The checker is unaffected, because it checks names itself. | verified |
| Wrong: React's `(string & {})` and Vue's `[name: string]: any` are not unknown-attribute escape hatches. The first is an open-enum trick; the second allows arbitrary elements. | verified |
| Wrong in the round 2 write-up: a `TypedDict` spread key such as `hx-get` "would be an unexpected keyword". Keys in spreads are not checked for unknown names at all. | verified |
| Stale: tdom PRs #181 and #187 are merged but unreleased. Their name validation still allows `@click`, `:class` and `hx-*`, so the unknown-attribute policy stands. Phase 0 should target tdom main. | verified |
| aria-query already has three ARIA 1.3 properties but none of the 1.3 roles (`suggestion`, `comment`, `image`, `sectionheader`, `sectionfooter`). | verified |
| Missing: `@markuplint/html-spec` 5.11.0 (MIT, plain JSON, 271 elements, implicit and permitted roles, ARIA 1.1 to 1.3 tables). | verified, then adopted |
| Missing tdom prior art: issue #114, "Interpolation type map for tooling", closed 2026-05-08, where a maintainer questioned the idea's value. Also discussion #115, which proposes renaming the package and so puts the module name at risk. | verified |
| Missing precedents: hypermedia, pyhtml-enhanced, html-compose; Angular's `DomElementSchemaRegistry`, the `html-aria` package, axe-core's standards data. | verified as existing; not evaluated |

## 6. Bugs and dead ends

| Problem | Root cause | Fix | Lesson for a rebuild |
|---|---|---|---|
| The first probe for accessibility checks reported nothing at all. | `basic` does not check unannotated function bodies (see section 1). | Ran probes with `--preset all`. | Fix the preset before believing any "clean" result. |
| Overloads keyed on `role` gave poor errors. | Every failure becomes `no-matching-overload`. A bad role is split across overloads, so "closest match" points at the wrong one. About 880 to 4,700 overloads would be needed. | Abandoned for a second call per role. | Judge error messages, not just detection, before choosing an encoding. |
| `**` spreads into an `Unpack[TypedDict]` function were ignored, and a `dict[str, str]` spread failed against value types. | Pyrefly's rules for unpacking a mapping into typed keywords. | A `TypedDict` spread passes as is; any other mapping becomes an opaque `dict[str, Any]`; a non-mapping is passed and reported. | Decide spread semantics per kind of value, following the runtime. |
| A repeated attribute before a required one reported the required one missing. | Calls were split at the first repeat. | First occurrence of each name in the main call; each repeat alone with an opaque spread. | Test both orders of any order-sensitive rule. |
| A spread plus the same named attribute gave "multiple values"; a `TypedDict` spread gave about 91 `open-unpacking` errors under `strict`. | Ordinary call rules versus tdom's "last one wins" and open spreads. | Filter those three kinds from element calls. | Run tests under `strict` too; the default test environment hid this. |
| Non-HTML text such as SQL in a tdom module got false element errors. | Any `<word` in any t-string of the module was a tag. | Balance gating. | Find the runtime's own acceptance rule and reuse it as the gate. |
| Valid HTML was rejected: `method="POST"`, `type="TEXT"`, `disabled="disabled"`, `required=""`, tristate `"undefined"`, hyperscript `_`, `onmouseover` and `itemprop`. | A hand-written schema, and an identifier test that was too loose. | Lowercasing; presence-boolean forms; `"undefined"`; names must start with a letter; full event and microdata globals. | Feed real static HTML through the schema early; generate rather than hand-write. |
| The test fixture used a different schema from the shipped one. | Two hand-maintained copies. | Aligned them. | Have one source of truth for test and demo schemas. |
| Rewording broke when the schema function was re-exported or aliased. | It assumed the name `tdom.intrinsics.<tag>`. | Build the text from the resolved function. | Never assume a module layout you do not own. |
| Each tag cost about twice a direct call. | Building a set of every declared field, instantiating about 110 field types per tag. | Look names up in the class metadata. | Profile against a direct-call baseline from the start. |
| `Role` was used before it was defined, and the schema failed to import at runtime. | A functional `TypedDict` is evaluated at import. | The generated ARIA block was moved above the HTML globals. | Import the generated module under Python as part of `--check`. |
| The role call tripped `partially-unknown-type` under `all`. | Implicit `Any` values. | Type them `object`. | Synthesized values need explicit, harmless types. |
| A real-code run found 0 errors everywhere, including the baseline. | The import gate skipped modules without `import tdom`. | Prepended the import to copies of each file. | Always plant one known error in a real-code run to prove the check runs. |
| A shell loop to prepend imports changed nothing. | zsh did not split the file list. | Did it in Python. | Use Python, not shell word-splitting, for file batches. |
| The first role check flagged Pico's checkbox switch. | Native states were not modelled. | Element functions return their native states. | Real CSS frameworks use ARIA in valid ways a plain rule misses. |
| The branch went stale against `tdom` twice. | The base was reworked in parallel. | Rebased in round 2; re-ported in round 3, with backup branches. | Keep the element path in as few places as possible, so re-porting is cheap. |
| LSP test cursors landed on the whole t-string. | Hand-counted columns. | Generated the markers in code. | Compute cursor positions; do not count them. |
| `tdom-spike/__pycache__` files were committed. | No ignore file. | `.gitignore` added and the files removed. | — |
| A debug-build stack overflow in an unrelated protocol test. | Debug frames are large. | Skipped in debug, as on the base. | Treat debug overflows as build artifacts. |

## 7. Open questions, not done, not verified

**Open defects:**

- *`data` on `<object>`.* The generator yields only to the HTML globals, `role`, `class` and `style`. So `_Object` declares `data` as text, while the inherited tdom special `data` is a mapping. The review raised this (its finding 6), and it was neither fixed nor tested. Separately, tdom treats `data` as a mapping, which suggests `<object data="x.pdf">` would also fail at render time. Not verified.
- *Native states are unconditional.* `dump_html.py` lists a state for an element even when markuplint provides it only under a condition. So `<input type="text" role="switch">` passes even though a text input does not supply `aria-checked`. Inferred from the generator.
- *Review housekeeping left open* (its finding 14):
  - the opaque mapping type is built in two places;
  - spread and callback values are rewritten in place and then guarded by `unreachable!`, where a resolved-value type would make that state unrepresentable.

**Not done:**

- *Gating.* Modules that do not import tdom are still not checked. This is the base branch's design, and it is the biggest practical gap: most real component modules are skipped. The options named are a project setting, or gating each t-string by its shape or by its flow into `html()` or a `Template` return.
- *Editor support for attribute and tag names.* Hover, go-to-definition, rename from a parameter and completion would all need the LSP to map a cursor in literal t-string text to the synthetic keyword. This is shared with components. The review called completion probably the most visible feature for users.
- *Further role rules.* Two checks are missing: whether an element may take a given role at all, such as `<button role="heading">`, and implicit roles against explicit ones. markuplint's `permittedRoles` and `implicitRole` data, which the generator already reads, would support both.
- *Role edge cases:*
  - A role from an interpolation gets only the role-name check.
  - Fallback role lists such as `role="switch checkbox"` are rejected, which is a false positive.
  - ARIA 1.3 changes are not covered; for example, `heading` no longer requires `aria-level`.
- *Token lists* such as `aria-relevant`, `rel` and `sandbox` are plain `str`.
- *Source audit.* The review asked for an attribute-by-attribute diff of markuplint against html-validate before settling the seed. It was not done.
- *Out of scope.* SVG, MathML and custom elements are not covered. Neither are structural rules such as label matching, nesting, heading order and duplicate ids. The plan is to run html-validate or axe-core on rendered output in tests.
- *A faster check.* Checking each written attribute against its field directly, then only the required fields, would cost in proportion to the attributes written. It would give up the call machinery's messages and overload support. Not built, because about 115 µs per tag was judged acceptable.
- *Upstream.* Nothing was proposed to tdom; tdom #114 and #115 should be read first. Open points for the tdom maintainers:
  - the module name;
  - a `.py` module or a `.pyi` stub (a `.pyi` avoids builtin shadowing but costs component authors a `TYPE_CHECKING` import; reasoned, not tested);
  - the `role_<name>` naming;
  - encoding native states as a return type.
- *A follow-up on t-linter* was opened separately; its outcome is not in this record.

**Open questions:**

- The opaque spread uses the tag's range, which might record `dict[str, Any]` as a hover type on the tag name. Not observed.
- Unknown keys inside a `TypedDict` spread are not reported, so a misspelled key in a spread goes unnoticed. Verified.
- A balanced t-string that is not HTML, such as `t"expected <img {n}> got"`, is still checked.
- tdom main has merged name validation (#181, #187) that is not yet released. The schema was measured against 0.1.20.

**Not verified:**

- Windows and Linux; every run was on macOS arm64.
- The schema module under ty, Pyright and mypy. The review recommended checking that it passes all three. The `builtins.object` fix was applied but not re-run through them.
- Release-build speed on a real project, as opposed to the synthetic files.
- The tdom version used in the real-code runs (see 5.4).
- LSP behavior in an editor, beyond the two tests and the watch-mode run.

## 8. What a rebuild should keep, change or skip (suggestions)

**Keep:**

- *The schema as a Python module of stub functions.* Each takes `**attrs` unpacked from functional `TypedDict` groups and is looked up by tag name, with a missing module or tag meaning "not checked". It reuses Pyrefly's call machinery, needs no new type-system code, and gets unions, `Required`, suggestions and error positions for free.
- *Generating the schema* from `@markuplint/html-spec` and aria-query through a neutral JSON step, with a `--check` mode. Hand-written schemas produced most of the early false positives.
- *Value types from the serializer:*
  - `Omit` (`False` or `None`);
  - `True` only for presence booleans, enumerations that list `""`, and any-text attributes;
  - strings for ARIA pseudo-booleans;
  - lowercase enumerations, with literal text lowercased.
- *The unknown-name policy:* HTML-like names and `aria-*` names only, under its own error kind.
- *Balance gating* for markup detection.
- *Rewording errors to name the tag,* and the shortened "did you mean" message for long keyword lists. Both matter most when a small model reads the error.
- *The second call per role,* with native states as the element's return type.
- *The demo pattern:* planted mistakes marked in comments, compared against both Pyrefly's output and a real render. Make the render cover every function. In real-code runs, plant one known error to prove the check runs.

**Change:**

- *Decide gating first,* together with the component checker, and drive the decision from Canvas's file layout. A gate on `import tdom` would leave most Canvas component files unchecked.
- *Make the preset impossible to miss* (see section 1).
- *Decide where `tdom.intrinsics` comes from in Canvas* (a vendored module, a Canvas-owned package, or upstream tdom) before relying on it. Pin the tdom version it describes.
- *Make native states conditional* where markuplint gives a condition, such as `input` by `type`.
- *Fix the `data` clash on `<object>`* by having the generator yield to tdom's specials too.
- *Run the schema through ty, Pyright and mypy* in the generator's check.
- *Consider a callee display name in the call machinery* instead of string replacement, if this goes upstream.

**Skip (suggestion):**

- Overloads keyed on `role`: tried, and worse on every measure that mattered.
- Structural and page-level accessibility rules inside the type checker. Run html-validate or axe-core on rendered output in Canvas's tests instead.
- A field-wise fast path, unless measured cost on real panels says otherwise.
- SVG and MathML, until the base parser's lowercasing of names such as `viewBox` is thought through.

## 9. Source records

| Record | What to check there |
|---|---|
| Commits `a5e0305252` to `94d17d9fd7` on `spike/tdom-intrinsics` | The final checker, schema, generators, fixes and write-up. Commit messages explain each reason. |
| `spike/tdom-intrinsics-v1` (`ee9f79af13`, `a0f4c2e8fe`) | Round 1, including the tdom 0.1.20 runtime findings in its `INTRINSICS.md`. |
| `spike/tdom-intrinsics-v2` (`8776b964db` to `60fd4cb0d3`) | Round 2, including the role-overload experiment and its verdict. |
| `tdom-spike/INTRINSICS.md` | The final write-up: how it works, schema rules, results, policy, gaps, next steps and reproduction. Its demo count (17) is off by one; see 5.2. |
| `pyrefly/lib/alt/tdom.rs` module documentation | The checker's invariants, including the element and role paths. |
| `pyrefly/lib/test/tdom_intrinsics.rs`, `pyrefly/lib/test/lsp/tdom_intrinsics.rs` | 47 element tests and 2 LSP tests. |
| `tdom-spike/intrinsics.py`, `gen_html.py`, `gen_aria.py`, `dump_html.py`, `dump_aria.js`, `data/html.json`, `data/aria.json` | The generated schema and its pipeline. Data sources and versions are in each JSON file's `source` field. |
| `tdom-spike/demo.py`, `tdom-spike/check_demo.py`, `tdom-spike/roles/` | The demo with 16 planted mistakes, its checker, and the overload probe. |
| `website/docs/tdom.mdx` ("Plain HTML Elements" with its "ARIA roles" subsection, and Limitations); `website/docs/error-kinds.mdx` (`unknown-html-attribute`) | User-facing rules. |
| `scripts/error_presets.json` | Which presets show each relevant error kind. |
| `reports/HTML schema for tdom intrinsic tags.md` (main checkout, untracked) | The proposal, with its "Corrections after review" section. |
| `research_notes/HTML schema for tdom intrinsic tags/` (main checkout, untracked) | Research notes: data sources, Python precedents, tdom and Pyrefly internals, typed HTML models. |
| `docs/research/2026-12-24-pyrefly-capture.md` (on `tdom`) | The base component checker this spike builds on. |
| `@markuplint/html-spec` 5.11.0 (MIT); `aria-query` 5.3.2 (Apache-2.0); html-validate 11.30.0 (MIT); tdom 0.1.20 on PyPI | Data sources, the rejected seed, and the runtime the rules were measured against. |
| Upstream references: tdom #114, discussion #115, PRs #181 and #187; python/typing #2272; ty #4212; t-linter v0.11.0 | Context for upstreaming and for other checkers. |

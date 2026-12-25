# HTML Intrinsic Element Checking Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Re-implement the earlier tdom HTML spike so Pyrefly checks plain HTML elements and ARIA roles in t-strings against an external `tdom.intrinsics` schema.

**Architecture:** Extend the existing t-string scanner in `pyrefly/lib/alt/tdom.rs` to recognize plain elements, gate them on balanced tags, and check each as a synthetic keyword call to `tdom.intrinsics.<tag>`. Explicit roles are checked with a second call to `tdom.intrinsics.role_<role>`. Add `unknown-html-attribute`, two small error-plumbing helpers, tests, schema/generator artifacts, and documentation.

**Tech Stack:** Rust/Cargo, Pyrefly test harness (`testcase!` and LSP state tests), Python 3.14 t-string fixtures, `@markuplint/html-spec` 5.11.0 and `aria-query` 5.3.2 schema data.

**Spec:** `docs/superpowers/specs/2026-12-25-html-intrinsics-design.md`

**Reference implementation:** `/Users/pauleveritt/PycharmProjects/pyrefly/.claude/worktrees/tdom-intrinsics`, branch `spike/tdom-intrinsics`. Use it as the behavioral reference and adapt its non-Rust schema artifacts; write the Rust integration and tests cleanly on this tree.

## Global Constraints

- Work on a new branch `feat/html-intrinsics` from the current `docs/extension-pages` branch.
- Follow the repository’s Rust style, top-of-file imports, visibility, and cross-platform rules.
- Do not add new Rust dependencies.
- Keep the schema external in `tdom-spike/`; do not bundle it into Pyrefly.
- Preserve the spike’s documented gaps and open defects: `<object data>` schema behavior, fallback role rejection, overload diagnostics, unconditional native ARIA states, and no validation against ty/Pyright/mypy.
- Before every commit, run:
  `python3 test.py --no-test --no-tensor-shapes --no-conformance --no-jsonschema --no-extension`

## Review Focus

- **Unicode and escaped literal tags:** literal text with non-ASCII characters or escapes must not panic or corrupt source ranges; add `test_intrinsic_unicode_text_preserves_value` and `test_intrinsic_error_after_escape_in_tag` to Task 1.
- **Character references in enum values:** a value containing `&`, such as `type="text&amp;"`, is an opaque `str`, not a literal keyword; add `test_intrinsic_character_reference_is_str` to Task 1.
- **`False`/`None` omission:** optional attributes accept `False` and `None`, while required attributes reject `None`; add `test_optional_attribute_accepts_false_and_none` and `test_required_attribute_rejects_none` to Task 2.
- **Hyphenated role names:** `role="doc-pagebreak"` must resolve to `role_doc_pagebreak`; add `test_role_hyphenated_name_resolves` to Task 3.
- **Native-state conditional gap:** the preserved spike behavior treats native states as unconditional, so `<input type="text" role="switch" />` passes; add `test_native_state_condition_gap_preserved` to Task 3.

---

### Task 1: Error plumbing, plain-tag parsing, and basic element checks

**Files:**
- Modify: `crates/pyrefly_config/src/error_kind.rs`
- Modify: `scripts/error_presets.json`
- Modify: `pyrefly/lib/error/collector.rs`
- Modify: `pyrefly/lib/error/error.rs`
- Modify: `pyrefly/lib/alt/expr.rs`
- Modify: `pyrefly/lib/alt/tdom.rs`
- Modify: `pyrefly/lib/test/mod.rs`
- Create: `pyrefly/lib/test/tdom_intrinsics.rs`

**Interfaces:**
- Consumes: existing `AnswersSolver::check_tdom_components`, `parse_components`, `TdomTag`, `TdomAttr`, `CallValue`, component call machinery.
- Produces:
  - `ErrorKind::UnknownHtmlAttribute`
  - `ErrorCollector::extend_filter_map(&self, other: ErrorCollector, f: impl FnMut(Error) -> Option<Error>)`
  - `Error::with_message_replaced(mut self, from: &str, to: &str) -> Self`
  - `AnswersSolver::check_tdom_tags(&self, x: &ExprTString, errors: &ErrorCollector) -> SmallSet<TextRange>`
  - `parse_tags(x: &ExprTString) -> (Vec<TdomTag<'_>>, SmallSet<TextRange>, bool)`
  - Test helper `env()` in `pyrefly/lib/test/tdom_intrinsics.rs`

- [ ] **Step 1: Create the failing test module**

Copy the `env()` helper and the listed test bodies from the reference file
`pyrefly/lib/test/tdom_intrinsics.rs` into the new test file, keeping their
expectations and adding the three Review Focus tests below. Add `mod tdom_intrinsics;`
to `pyrefly/lib/test/mod.rs` in alphabetical order so the tests are compiled.

Tests for this task:
`test_intrinsic_attr_type_mismatch`, `test_intrinsic_good_attrs`,
`test_intrinsic_literal_enum_value`, `test_intrinsic_bare_boolean`,
`test_intrinsic_declared_hyphenated_attr`, `test_intrinsic_names_are_case_insensitive`,
`test_intrinsic_class_sequence`, `test_intrinsic_class_bad_type`,
`test_intrinsic_data_bad_type`, `test_intrinsic_unknown_attr`,
`test_intrinsic_unknown_attr_value_still_inferred`,
`test_intrinsic_undeclared_hyphenated_attrs_unchecked`, `test_intrinsic_unknown_aria_attr`,
`test_intrinsic_tag_without_schema_unchecked`, `test_intrinsic_tag_without_schema_values_inferred`,
`test_intrinsic_python_keyword_tag`, `test_intrinsic_without_schema_module`,
`test_intrinsic_inside_component_children`, `test_component_inside_intrinsic`,
`test_intrinsic_raw_text_content_ignored`, `test_intrinsic_callback_format_spec`,
`test_callback_on_unchecked_tag_is_still_called`, `test_tag_inside_comment_is_ignored`,
`test_unbalanced_t_string_is_not_markup`, `test_balanced_t_string_is_markup`.

Add these new assertions:

```rust
testcase!(
    test_intrinsic_unicode_text_preserves_value,
    env(),
    r#"
from tdom import html
html(t'<a title="CAFÉ">café</a>')
"#,
);

testcase!(
    test_intrinsic_character_reference_is_str,
    env(),
    r#"
from tdom import html
html(t'<input type="text&amp;">')
"#,
);

testcase!(
    test_intrinsic_error_after_escape_in_tag,
    env(),
    r#"
from tdom import html
html(t"<a\threff='x'>x</a>")  # E: Unknown attribute `hreff` on `<a>`
"#,
);
```

- [ ] **Step 2: Run the tests to verify the failure**

Run: `cargo test -p pyrefly --lib tdom_intrinsics`
Expected: compile failure or missing diagnostics (`UnknownHtmlAttribute`,
`check_tdom_tags`, and element lookup do not exist yet).

- [ ] **Step 3: Add the error kind and plumbing**

- Add `UnknownHtmlAttribute` to `ErrorKind` after `UnknownFromError`, with the
  doc comment “A plain HTML element in a tdom t-string has an attribute its schema does not declare.”
- Add `"unknown-html-attribute": ["legacy", "default", "strict", "all"]` to
  `scripts/error_presets.json` in alphabetical order.
- Add `ErrorCollector::extend_filter_map` in `pyrefly/lib/error/collector.rs`
  with the exact signature above; it must only lock and extend when
  `self.is_active()`.
- Add `Error::with_message_replaced` in `pyrefly/lib/error/error.rs`, replacing
  the substring in both `msg_header` and `msg_details`.

- [ ] **Step 4: Extend parsing and basic checking**

Adapt `pyrefly/lib/alt/tdom.rs` from the reference:

- Change `TdomTag.callee` to `TdomCallee`, with `Component(&'a Expr)` and
  `Element(Name, TextRange)` variants.
- Add `INTRINSICS_MODULE = "tdom.intrinsics"` and `MAX_LISTED_KEYWORDS = 8`.
- Rename `check_tdom_components` to `check_tdom_tags` and update `expr.rs` to
  call it; update the surrounding comment to mention both component and element
  tags.
- Extract `call_values` for the shared attribute-value construction, extract
  `mapping_keyword` from `call_component` for unindexed `**` mappings, and keep
  component handling unchanged.
- Add `CHECK`-path helpers `schema_attrs` and `check_element`. In this task,
  implement: lookup through `try_get_from_export`, mapping `del` to `del_`,
  reject non-function/non-overload schema types, read declared names from
  TypedDict metadata, enforce the unknown-attribute policy, build the main
  keyword call, filter `bad-keyword-argument`/`potential-bad-keyword-argument`/
  `open-unpacking`, reword the schema function name to `` `<tag>` ``, and infer
  attrs and return `false` when no schema exists.
- Extend `parse_components` into `parse_tags`: record plain start tags when `<`
  is followed by an ASCII alphabetic byte, lowercase tag names while retaining
  hyphens, preserve component-specific name conversion, ASCII-lowercase literal
  values only for elements, skip raw-text content and comments as before, track
  open tags and `balanced`, and skip raw-text content up to its matching end
  tag. Components keep the existing “non-callable is text” behavior.
- For an element in an unbalanced t-string, infer all attrs and do not check it;
  for a balanced element call `check_element` and infer unconsumed attrs if it
  returns `false`.

- [ ] **Step 5: Run the focused tests**

Run:
`cargo test -p pyrefly --lib tdom_intrinsics tdom_components`
Expected: all new Task 1 tests and existing component tests pass.

- [ ] **Step 6: Run formatting/linting and commit**

Run:
`python3 test.py --no-test --no-tensor-shapes --no-conformance --no-jsonschema --no-extension`
Then:
```bash
git add crates/pyrefly_config/src/error_kind.rs scripts/error_presets.json \
  pyrefly/lib/error/collector.rs pyrefly/lib/error/error.rs \
  pyrefly/lib/alt/expr.rs pyrefly/lib/alt/tdom.rs \
  pyrefly/lib/test/mod.rs pyrefly/lib/test/tdom_intrinsics.rs
git commit -m "feat(tdom): check plain HTML element attributes"
```

---

### Task 2: Spreads, repeats, required attributes, and error wording

**Files:**
- Modify: `pyrefly/lib/alt/tdom.rs`
- Modify: `pyrefly/lib/test/tdom_intrinsics.rs`

**Interfaces:**
- Consumes: Task 1 `check_element`, `schema_attrs`, `call_values`, `parse_tags`, `override ErrorKind` entries, and test `env()`.
- Produces: complete element call handling in `check_element`; no new public API.

- [ ] **Step 1: Add the remaining element tests**

Copy the following test bodies and the `env_reexported()` helper from the
reference test file, plus the two new Review Focus tests below. Extend the fake
schema in `env()` with an optional `download` field typed
`Literal[True, "", "download"] | Literal[False] | None` for the omission test.

Tests to add:
`test_intrinsic_repeated_attr`, `test_intrinsic_literal_spread_checked_mapping_spread_opaque`,
`test_required_attribute_missing`, `test_spread_may_supply_required_attributes`,
`test_spread_must_be_a_mapping`, `test_repeated_attribute_does_not_lose_required_attributes`,
`test_error_names_the_tag`, `test_typed_dict_spread_is_checked`,
`test_bad_keyword_among_many_is_reported_without_the_list`,
`test_overloaded_schema_unknown_attribute`,
`test_repeated_attribute_before_required_ones`,
`test_named_attribute_overrides_spread_key`, `test_underscore_names_are_not_checked`,
`test_enumerated_values_ignore_case`, `test_error_names_the_tag_when_schema_is_reexported`.

New assertions:

```rust
testcase!(
    test_optional_attribute_accepts_false_and_none,
    env(),
    r#"
from tdom import html
html(t'<a download={False}>x</a>')
html(t'<a download={None}>x</a>')
html(t'<a download>x</a>')
"#,
);

testcase!(
    test_required_attribute_rejects_none,
    env(),
    r#"
from tdom import html
html(t'<img src="a.png" alt={None} />')  # E: not assignable to parameter `alt`
"#,
);
```

- [ ] **Step 2: Run the tests to verify the failure**

Run: `cargo test -p pyrefly --lib tdom_intrinsics`
Expected: spread/repeat/required/reword cases fail while Task 1 tests pass.

- [ ] **Step 3: Implement spread, repeat, required, and diagnostic handling**

In `check_element` in `pyrefly/lib/alt/tdom.rs`, implement the reference
behavior:

- Handle spreads: `TypedDict`/anonymous `TypedDict` spread passes through;
  other mappings pass as opaque `dict[str, Any]`; non-mappings pass as their
  type so `bad-unpacking` is reported; `Never` after removing `None` passes
  nothing.
- Filter `BadKeywordArgument`, `PotentialBadKeywordArgument`, and
  `OpenUnpacking` from the temporary call collector.
- Keep the first occurrence of each declared attribute in the main call and
  check each repeat in a separate call with an opaque spread, so repeats are
  type-checked without hiding required attributes.
- Add the `MAX_LISTED_KEYWORDS = 8` shortening path: for a literal text error
  on a field with more than 8 string literals, emit
  `` `<text>` is not a valid `<attr>` on `<tag>` `` with `Did you mean ...?`
  and the first three keyword examples.
- Reword using the resolved `FunctionKind::format` identity so re-exported or
  aliased schema functions still name the tag.
- Keep overload support: collect fields across all overloads and reword
  overload errors to `<tag>`.

- [ ] **Step 4: Run focused tests**

Run:
`cargo test -p pyrefly --lib tdom_intrinsics tdom_components`
Expected: all Task 1 and Task 2 tests pass.

- [ ] **Step 5: Run formatting/linting and commit**

Run the required lint command, then:
```bash
git add pyrefly/lib/alt/tdom.rs pyrefly/lib/test/tdom_intrinsics.rs
git commit -m "feat(tdom): handle element spreads, repeats, and diagnostics"
```

---

### Task 3: ARIA role checks, native states, and LSP coverage

**Files:**
- Modify: `pyrefly/lib/alt/tdom.rs`
- Modify: `pyrefly/lib/test/tdom_intrinsics.rs`
- Modify: `pyrefly/lib/test/lsp.rs`
- Create: `pyrefly/lib/test/lsp/tdom_intrinsics.rs`

**Interfaces:**
- Consumes: Task 2 `check_element`, `mapping_keyword`, `schema_attrs`, `extend_filter_map`, `with_message_replaced`.
- Produces: private `AnswersSolver::check_role(...)` and LSP test module `tdom_intrinsics`.

- [ ] **Step 1: Add failing role and LSP tests**

Copy these test bodies from the reference: `test_role_requires_its_states`,
`test_role_state_provided_natively`,
`test_role_rejects_unsupported_and_prohibited_states`,
`test_role_with_spread_or_aria_mapping_may_hold_required_states`,
`test_role_not_written_as_text_or_without_function_is_not_checked`,
`test_role_checks_unknown_aria_names_once`, `test_overloaded_schema_role_rules`.

Add Review Focus assertions:

```rust
testcase!(
    test_role_hyphenated_name_resolves,
    env(),
    r#"
from tdom import html
html(t'<div role="doc-pagebreak">x</div>')  # E: Missing argument `aria-label` in role `doc-pagebreak`
"#,
);

testcase!(
    test_native_state_condition_gap_preserved,
    env(),
    r#"
from tdom import html
html(t'<input type="text" role="switch" />')
"#,
);
```

Extend the fake schema’s `Role` literal with `doc-pagebreak` and add the role
function `role_doc_pagebreak` with a required `aria-label` field for the first
test.

Create `pyrefly/lib/test/lsp/tdom_intrinsics.rs` by adapting the two LSP tests
from the reference file:
`interpolation_in_checked_element_keeps_ide_features` and
`attribute_name_has_no_definition`. Add `mod tdom_intrinsics;` to
`pyrefly/lib/test/lsp.rs` in alphabetical order.

- [ ] **Step 2: Run the tests to verify the failure**

Run:
`cargo test -p pyrefly --lib tdom_intrinsics`
and
`cargo test -p pyrefly --lib lsp::tdom_intrinsics`
Expected: role tests and the new LSP module fail until the checker and module
registration exist.

- [ ] **Step 3: Implement `check_role`**

Add `check_role` to `pyrefly/lib/alt/tdom.rs` matching the reference:

- Find a literal `role` attribute; skip interpolated or non-string roles.
- Resolve `role_<role>` with `-` replaced by `_`, lowercase the role name, and
  skip if the export is missing or not a schema function/overload.
- Build a keyword call passing each declared `aria-*` field by name with type
  `object`; pass spreads and `aria` mappings opaquely; reject unsupported
  declared `aria-*` attributes with `unknown-html-attribute` and the message
  `Attribute <attr> is not supported by role <role>`.
- Add native states from the element call’s `Literal` return type only when
  supported and not already supplied.
- Call the role function in a temporary collector and replace
  `` function `<qualified-name>` `` with `` role `<role>` `` in messages.

Call `check_role` from `check_element` after the main and repeat element calls.

- [ ] **Step 4: Run focused tests**

Run:
`cargo test -p pyrefly --lib tdom_intrinsics tdom_components lsp::tdom_intrinsics`
Expected: all tests pass.

- [ ] **Step 5: Run formatting/linting and commit**

Run the required lint command, then:
```bash
git add pyrefly/lib/alt/tdom.rs pyrefly/lib/test/tdom_intrinsics.rs \
  pyrefly/lib/test/lsp.rs pyrefly/lib/test/lsp/tdom_intrinsics.rs
git commit -m "feat(tdom): check ARIA roles and native states"
```

---

### Task 4: Schema artifacts, generators, and demo

**Files:**
- Create: `tdom-spike/.gitignore`
- Create: `tdom-spike/INTRINSICS.md`
- Create: `tdom-spike/intrinsics.py`
- Create: `tdom-spike/dump_html.py`
- Create: `tdom-spike/data/html.json`
- Create: `tdom-spike/gen_html.py`
- Create: `tdom-spike/dump_aria.js`
- Create: `tdom-spike/data/aria.json`
- Create: `tdom-spike/gen_aria.py`
- Create: `tdom-spike/demo.py`
- Create: `tdom-spike/check_demo.py`

**Interfaces:**
- Consumes: none from Rust tasks.
- Produces: generated `tdom-spike/intrinsics.py` matching the `tdom.intrinsics` API expected by the checker; generator `--check` modes; demo runner.

- [ ] **Step 1: Restore the audited schema artifacts**

Adapt the reference files from
`/Users/pauleveritt/PycharmProjects/pyrefly/.claude/worktrees/tdom-intrinsics/tdom-spike/`.
Keep the pinned source metadata (`@markuplint/html-spec` 5.11.0 and
`aria-query` 5.3.2), generated markers, hand-written `Omit`/special attributes,
and the `.gitignore` excluding `__pycache__/`. Do not include the abandoned
`roles/` probe directory and do not commit `__pycache__` files.

- [ ] **Step 2: Verify generated blocks and module import**

Run:
```bash
python3 tdom-spike/gen_aria.py --check
python3 tdom-spike/gen_html.py --check
python3 -m py_compile tdom-spike/intrinsics.py
```
Expected: both `--check` commands exit 0 and compilation succeeds.

- [ ] **Step 3: Run the demo when the runtime is available**

Build a debug binary and run the demo against a Python 3.14 environment with
`tdom==0.1.20` and the generated schema overlaid as `tdom/intrinsics.py`:
```bash
cargo build -p pyrefly --bin pyrefly
python3 tdom-spike/check_demo.py target/debug/pyrefly <python-with-tdom-and-schema>
```
Expected: `missing: none` and `unexpected: none`; runtime rendering either
shows the expected raises/wrong HTML or the gap is recorded if the environment
is unavailable.

- [ ] **Step 4: Commit the schema artifacts**

Run the required lint command, then:
```bash
git add tdom-spike
git commit -m "feat(tdom): add generated HTML and ARIA schema artifacts"
```

---

### Task 5: Documentation and final verification

**Files:**
- Modify: `website/docs/html.mdx`
- Modify: `website/docs/tdom.mdx`
- Modify: `website/docs/error-kinds.mdx`

**Interfaces:**
- Consumes: implemented diagnostics and presets.
- Produces: user-facing docs that no longer describe HTML as a draft.

- [ ] **Step 1: Publish the HTML page**

In `website/docs/html.mdx`:

- Change front matter description to
  “Pyrefly support for checking plain HTML elements and ARIA roles in tdom templates.”
- Remove the `:::warning Draft: not available in this build` block.
- Replace “The design” with “Pyrefly” in current behavior sections. Keep the
  final CSS cross-reference as a draft link.

- [ ] **Step 2: Update the tdom page and error-kind reference**

In `website/docs/tdom.mdx`, replace the limitation that says HTML and CSS are
both unchecked with a statement that HTML elements and ARIA roles are checked
and linked to `html.mdx`, while CSS remains a draft in `css.mdx`.

In `website/docs/error-kinds.mdx`, insert this section before `## unknown-name`,
tagged `<Since version="1.6.0">`:

````mdx
## unknown-html-attribute

A plain HTML element in a [tdom](./html.mdx) t-string has an attribute that the
element's schema in `tdom.intrinsics` does not declare. Only HTML-like names,
a letter followed by letters, digits or `_`, and `aria-*` names are checked;
names such as `data-id`, `hx-get`, `@click` or `_` are left to frameworks.

```python
from tdom import html

html(t'<a hreff="/home">Home</a>')  # Unknown attribute `hreff` on `<a>`
html(t'<a data-id="7" hx-get="/home">Home</a>')  # OK
```

It is also reported for an `aria-*` attribute that the element's explicit
[ARIA role](./html.mdx#aria-roles) does not support or prohibits:

```python
html(t'<span role="generic" aria-label="Note">x</span>')  # Attribute `aria-label` is not supported by role `generic`
```
````

- [ ] **Step 3: Run documentation guards and build**

Run:
```bash
cd website
yarn test --runTestsByPath src/__tests__/versionTagGuards.test.ts \
  src/__tests__/docsSinceTags.test.ts src/__tests__/docsVersionBuild.test.ts
yarn build
```
Expected: all three tests pass and the site build completes.

- [ ] **Step 4: Run final implementation verification**

Run:
```bash
cargo test -p pyrefly --lib tdom
python3 tdom-spike/gen_aria.py --check
python3 tdom-spike/gen_html.py --check
python3 test.py --no-test --no-tensor-shapes --no-conformance --no-jsonschema --no-extension
```
Expected: all tdom tests pass, generators report up to date, and lint/format
passes with no new errors.

- [ ] **Step 5: Commit documentation**

```bash
git add website/docs/html.mdx website/docs/tdom.mdx website/docs/error-kinds.mdx
git commit -m "docs(tdom): document HTML element and ARIA checking"
```

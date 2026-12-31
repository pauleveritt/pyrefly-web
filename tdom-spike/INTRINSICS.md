# Checking plain HTML elements in tdom t-strings

`tdom-spike/` holds the external schema module `intrinsics.py` and the scripts
that generate and demo it. Pyrefly checks a plain element `<a href={x}>` as a
keyword call of `tdom.intrinsics.a` when that module is present; the schema is
maintainer material here and is not bundled into Pyrefly or its stubs.

This directory re-creates the schema, generators, demo and notes from the
earlier spike on the current `pyrefly-web` tree. The design is in
`docs/superpowers/specs/2026-12-25-html-intrinsics-design.md` and the plan in
`docs/superpowers/plans/2026-12-25-html-intrinsics.md`.

## How it works

A plain element `<a href={x}>` is checked as a keyword call of
`tdom.intrinsics.a`, whose `**attrs: Unpack[AAttrs]` declares the element's
attributes. It is the synthetic-call path components use, with no new
type-system code. Errors are collected and re-emitted with "function
`tdom.intrinsics.a`" replaced by "`<a>`".

When `role` is written as text, the element's `aria-*` attributes are checked a
second time as a call to `tdom.intrinsics.role_<role>`, which declares the
states that role supports (and requires). The element function's return type is
a `Literal` of the ARIA states the element provides natively, which count as
written.

| Template | Error |
| --- | --- |
| `<a hreff="/x">` | Unknown attribute `hreff` on `<a>` [unknown-html-attribute] |
| `<form method="put">` | Argument `Literal['put']` is not assignable to parameter `method` with type `Literal['dialog', 'get', 'post', False] \| None` in `<form>` [bad-argument-type] |
| `<input type="emial" />` | `emial` is not a valid `type` on `<input>` [bad-argument-type], details: Did you mean `email`? / `type` takes one of 22 keywords, such as … |
| `<div role="buton">` | `buton` is not a valid `role` on `<div>`, details: Did you mean `button`? |
| `<img src={src} />` | Missing argument `alt` in `<img>` [missing-argument] |
| `<img src={src} alt={None} />` | Argument `None` is not assignable to parameter `alt` with type `Literal[True] \| str` in `<img>` |
| `<div role="checkbox">` | Missing argument `aria-checked` in role `checkbox` [missing-argument] |
| `<span role="generic" aria-label="x">` | Attribute `aria-label` is not supported by role `generic` [unknown-html-attribute] |
| `<input type="checkbox" role="switch">` | none: the checkbox provides `aria-checked` |
| `<button {s}>` (`s: str`) | Expected argument after ** to be a mapping … in `<button>` [bad-unpacking] |

## The schema (`intrinsics.py`), generated

Two generators each rewrite a marked block; `--check` fails if a block is stale.
Only `Omit`, the tdom-specific attributes (`class`, `style`, `data`, `aria`)
and two aliases are written by hand.

- **HTML** (`dump_html.py` → `data/html.json` → `gen_html.py`): from
  @markuplint/html-spec 5.11.0 (MIT).
  - **Coverage:** 113 elements, plus the HTML global attributes and 94 event
    handlers. Dropped: SVG, MathML, obsolete and non-standard elements and
    attributes, and experimental elements.
  - **Value kinds:** markuplint's types reduce to boolean, enum, integer,
    number, text and any.
  - **Requirements:**
    - **Required:** attributes markuplint requires without a condition, plus
      `img` `alt` as an accessibility rule.
    - **Not required:** conditional requirements such as `input` `alt` for
      `type=image`, and `requiredEither` such as `img` `src`/`srcset`.
  - **Overrides of globals:** an element's own version of a global attribute
    (`bdo`'s required `dir`) gives way to the global. A TypedDict can't
    redeclare an inherited key.
  - **Native ARIA states:** each element's are read from markuplint's `without`
    rules and `implicitProperties`. Examples: `input` (checked, value*),
    `h1`–`h6` (level), `meter`, `progress`, `option`, `select`, `button`.
- **ARIA** (`dump_aria.js` → `data/aria.json` → `gen_aria.py`): from aria-query
  5.3.2 (WAI-ARIA 1.2, DPUB, Graphics).
  - `Role`: a literal of the 127 concrete roles.
  - `_Aria`: 51 attributes.
  - 127 `role_<name>` functions. Each takes the role's supported states minus
    the prohibited ones; required states are `Required`, and values are
    `object` because the element call has already checked them.
- **Value rules**, following how tdom renders:
  - `False`/`None` omit an optional attribute.
  - `True` (a bare name, which HTML reads as `""`) is accepted where the empty
    string is valid: presence booleans, enums listing `""`, and free text.
  - A Required attribute takes neither.
  - Numeric attributes also take `str`.
  - Enum values are lowercase, and Pyrefly lowercases literal attribute text.
- **Builtin shadowing:** element functions `object`, `input` and `map` shadow
  builtins. The module refers to `builtins.object` explicitly, and `del` is
  `del_`.
- **Size:** about 3,600 lines, 240 functions.

## Unknown-attribute policy

- **Declared name:** checked against its type.
- **Undeclared, HTML-like name** (a letter, then letters, digits or `_`):
  `unknown-html-attribute`.
- **Undeclared `aria-*` name:** `unknown-html-attribute`. ARIA is closed.
- **Other names** (`data-id`, `hx-get`, `@click`, `_`): not checked; they belong
  to frameworks.
- **An `aria-*` state the explicit role doesn't support or prohibits:**
  `unknown-html-attribute`, worded for the role.
- **Spreads:**
  - **A TypedDict:** its values are checked. Its keys aren't checked for
    unknown names: an attribute written alongside may override them, and tdom
    allows any key.
  - **Any other mapping:** opaque. It may supply any attribute, so neither
    required attributes nor required role states are reported missing.
  - **A non-mapping:** reported.
- **Repeated names:** tdom merges them. Only the first goes in the main call;
  each repeat is checked alone.
- **Only balanced t-strings are checked as markup.** tdom rejects unclosed tags,
  so `t"x <a AND {n}> 3"` is text.

## Verified on this tree

- **Unit tests:** 54 element tests in `pyrefly/lib/test/tdom_intrinsics.rs` and 2
  LSP tests in `pyrefly/lib/test/lsp/tdom_intrinsics.rs`. With the 81 component
  tests, `cargo test -p pyrefly --lib tdom_` passes 137.
- **Generators:** `gen_aria.py --check` and `gen_html.py --check` report the
  generated blocks up to date, and `intrinsics.py` compiles.
- **Demo:** `check_demo.py` runs Pyrefly on `demo.py` (17 planted mistakes plus
  clean templates) against tdom 0.1.20 with the generated schema. It reports
  exactly the marked lines (`missing: none / unexpected: none`). It then renders
  every template: only `class={42}`, a dict inside a `class` list, and the
  unbalanced `not_markup` raise. Every other mistake renders wrong HTML
  silently.

## Known gaps

1. **No IDE features on attribute names.** Hover, go-to-definition and
   completion need the LSP to map a cursor in literal t-string text to the
   synthetic keyword. This is shared with components.
2. **The opaque spread's range** is the tag's range. A hover-type side effect
   is possible but wasn't observed.
3. **ARIA version:** aria-query is ARIA 1.2. ARIA 1.3 changes some rules, such
   as `heading` no longer requiring `aria-level`.
4. **Token lists** (`aria-relevant`, `rel`, `sandbox`) are `str`.
5. **Not validated against other checkers:** ty, Pyright and mypy do not check
   the generated schema module.
6. **Not covered:** SVG/MathML, custom elements, and structural rules (label
   matching, nesting, heading order). For structural rules, run html-validate
   or axe on rendered output.

## Reproduce

```
cargo test -p pyrefly --lib tdom_
cargo build -p pyrefly --bin pyrefly
uv venv --python 3.14 /tmp/v && uv pip install --python /tmp/v/bin/python tdom==0.1.20
cp tdom-spike/intrinsics.py /tmp/v/lib/python3.14/site-packages/tdom/
python3 tdom-spike/check_demo.py $PWD/target/debug/pyrefly /tmp/v/bin/python
python3 tdom-spike/gen_aria.py --check && python3 tdom-spike/gen_html.py --check
# The entity table is generated from Python's html.entities.html5:
python3 tdom-spike/gen_entities.py
# CSS needs the unpacked mdn-data package; css-tree adds completeness information:
#   python3 tdom-spike/gen_css.py --check <mdn-data package dir>
#   python3 tdom-spike/gen_css.py --check --patch <css-tree patch.json> \
#       --css-tree <css-tree package dir> <mdn-data package dir>
# Regenerate the data (needs npm):
#   npm pack aria-query@5.3.2 && tar xzf aria-query-5.3.2.tgz
#   node tdom-spike/dump_aria.js $PWD/package/lib > tdom-spike/data/aria.json
#   npm pack @markuplint/html-spec@5.11.0 && tar xzf markuplint-html-spec-5.11.0.tgz
#   python3 tdom-spike/dump_html.py $PWD/package/index.json
```

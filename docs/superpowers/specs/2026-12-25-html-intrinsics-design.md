# HTML Intrinsic Element Checking Design

Date: 2026-12-25
Status: Proposed

## Intent and why

Pyrefly currently checks tdom component tags (`<{Card} ...>`) as Python calls, but
skips plain HTML elements (`<a ...>`, `<img ...>`, `<input ...>`). Mistakes in
those elements usually render silently as broken HTML. The earlier tdom
spike demonstrated a schema-driven checker that reports attribute, value, required
attribute, and ARIA role errors before render. This work re-implements the HTML
part of that spike in `pyrefly-web`, so agents and developers get the same
check-time diagnostics from the current tree.

## Goals and non-goals

### Goals

- Check plain HTML elements in tdom t-strings against a per-element attribute
  schema supplied by `tdom.intrinsics`.
- Report unknown HTML-like and `aria-*` attributes as
  `unknown-html-attribute`.
- Check literal and interpolated attribute values, including spreads, repeated
  attributes, and required attributes.
- Check explicit ARIA roles and their `aria-*` states, including native states
  provided by an element.
- Ship the schema data and generators as maintainer artifacts under `tdom-spike/`,
  not bundled inside Pyrefly.
- Update the existing HTML docs and error-kind documentation.
- Preserve the spike’s validated behavior and known gaps.

### Non-goals

- CSS checking in `style` attributes.
- Changing the `import tdom` activation gate.
- Bundling a fallback schema in Pyrefly or changing how `tdom.intrinsics` is
  packaged in tdom.
- Attribute-name completion, hover, go-to-definition, or rename in t-strings.
- New ARIA rules beyond the spike, such as `permittedRoles` or implicit role
  checking.
- Structural HTML validation such as label matching, nesting, or heading order.
- Fixing the spike’s documented gaps: unbalanced/schema-missing behavior beyond
  the existing gate, interpolated roles receiving no role check, conditional
  native states, token-list typing, or SVG/MathML.

## Constraints

- Follow the repository’s Rust style, import, visibility, and cross-platform rules.
- Do not add new Rust dependencies.
- Use the existing synthetic-call machinery used by tdom component checks rather
  than adding a second type-checking path.
- Keep the schema external: tdom 0.1.20 has no `tdom.intrinsics`, so checking is
  inactive unless that module is present.
- Documentation must stay concise and carry the `1.6.0` version tag.
- This is an independent re-implementation, not restoration of the old spike
  commits.
- Reference implementation: the previous spike is available locally in
  `/Users/pauleveritt/PycharmProjects/pyrefly` on `spike/tdom-intrinsics` and
  `integration`. Its non-Rust schema data, generators, demo, and expected
  messages may be reused or adapted as reference artifacts. The Rust integration
  and tests are written cleanly on the current tree.

## Approaches considered

1. **Clean re-implementation on the current tree** — chosen. Re-create the Rust
   checker, parser changes, tests, schema artifacts, and docs on a new branch
   from the current tree, using the old spike as a behavioral reference. Keeps
   the implementation reviewable in this repository and avoids inheriting old
   branch history.
2. **Port the spike commits directly** — faster, but restores the old branch
   shape and does not satisfy the re-implementation request.
3. **Redesign schema packaging at the same time** — would change the earlier
   decision that tdom owns the schema and make this feature substantially larger.

## Design

### Parity and preserved behavior

Behavioral parity with the previous spike is the target. Generated schema output
is recreated from the same pinned upstream data sources; exact text is not a
separate compatibility requirement. Error wording follows the validated messages
in the previous spike and current draft documentation.

This pass preserves the spike’s documented known gaps and open defects rather
than fixing them. In particular, it keeps the spike’s generated `<object data>`
type, which shadows tdom’s special `data` mapping; rejects fallback role lists;
uses the overload diagnostic for overloaded schema functions; and does not
validate the schema module against other Python type checkers.

### Working branch

Work is done on a new branch from the current `docs/extension-pages` branch so
the existing documentation updates remain with the feature. Unrelated changes to
`web` are not included.

### Activation and lookup

The existing per-module `imports_tdom` gate remains the activation condition.
Within an active module, plain start tags in a t-string are looked up as exports
of `tdom.intrinsics` using the existing on-demand export lookup. `del` maps to
`del_`. An element whose export is missing, or is not a function or overload
whose `**attrs` unpacks a `TypedDict`, is left unchecked. An entirely absent
`tdom.intrinsics` module therefore means no element checks.

The schema module is external. Its generated functions describe each element and
its attributes; the module is not added to Pyrefly’s bundled stubs.

### Parsing and balance gating

Extend the existing t-string scanner to record both component tags and plain
start tags:

- Plain tags start with `<` followed by an ASCII letter. The element name is
  lowercased and keeps hyphens, with its source range recorded.
- Attribute names on elements are lowercased but retain hyphens so keys such as
  `aria-label` match the schema. Component naming follows the existing rules.
- Literal text on elements is ASCII-lowercased before checking, matching HTML’s
  case-insensitive enumerated values. Values containing an interpolation or an
  `&` character reference are treated as `str`.
- The scanner tracks open tags. Elements are checked only when the t-string’s
  tags balance, because tdom rejects unbalanced templates. Components keep the
  existing behavior that a `<` before a non-callable value is text.
- The parser also reports the closed set of expression ranges consumed by the
  checker so `expr.rs` infers every remaining interpolation exactly once.

### Unknown attributes

Before constructing the element call, each written name is checked against the
schema’s `TypedDict` field names, read from class metadata without instantiating
field types.

- A declared name proceeds to the call.
- An undeclared HTML-like name is an `unknown-html-attribute` error. HTML-like
  means an ASCII letter followed by letters, digits, or `_`.
- Every undeclared `aria-*` name is an `unknown-html-attribute` error.
- Other undeclared names, such as `data-id`, `hx-get`, `@click`, `x-on:click`,
  or `_`, are left to frameworks. Their values are still inferred.

### Element calls

Declared names are checked through a synthetic keyword call to the element’s
schema function, reusing the component checking call path.

- Only attributes with an exact source range become named keywords; any other
  name goes into an unindexed `**` mapping so rename and find-references remain
  safe.
- Repeated names: the first occurrence goes into the main call; each repeat is
  checked in a separate call with an opaque mapping, so repeats are type-checked
  without hiding required attributes.
- Spreads:
  - a `TypedDict` spread passes through so its values are checked against fields;
  - any other mapping passes as opaque `dict[str, Any]`;
  - a non-mapping is passed through and reported as `bad-unpacking`;
  - an always-`None` spread passes nothing.
- Filter out `bad-keyword-argument`, `potential-bad-keyword-argument`, and
  `open-unpacking` from element calls, because written attributes override spreads
  and extra spread keys are valid tdom usage.
- Reword errors using the resolved function’s identity, replacing the qualified
  schema function name with the tag name (`<form>`, `<input>`, etc.).
- For an attribute whose type has more than eight string literals, use the short
  keyword diagnostic: report the bad text, the nearest suggestion, and a short
  “takes one of N keywords” summary instead of listing every value.
- Overloaded schema functions remain supported: declared names are the union of
  their fields, and failures use the overload diagnostic.

### Attribute value rules

Schema generation follows tdom’s serializer rather than pure HTML validity:

- `False` and `None` omit an optional attribute via `Omit`;
- `True` renders the bare name, which HTML reads as `""`, so it is accepted where
  empty string is valid: presence booleans, enumerations listing `""`, and free
  text;
- required attributes take neither `True` nor `Omit` unless their value kind
  allows it;
- numeric attributes also accept `str`;
- enumerated literal values are lowercase and compared ignoring ASCII case;
- pseudo-booleans such as `aria-expanded` take strings, not Python `bool`;
- `class`, `style`, `data`, and `aria` follow tdom’s special runtime handling.

### ARIA roles

When `role` is written as literal text, check the element’s `aria-*` attributes a
second time by calling `role_<role>` in the same schema module, converting
hyphens to underscores and lowercasing the role.

- Each declared `aria-*` attribute is passed by name with type `object`, since
  the element call already checked its value.
- Spreads and an `aria` mapping are passed opaquely so they can satisfy required
  states.
- An `aria-*` attribute the role does not declare is reported as
  `unknown-html-attribute`, worded against the role.
- Missing required states come from the role call, reworded as
  `Missing argument <state> in role <role>`.
- Elements may declare native ARIA states through their schema function’s return
  type, a `Literal` of state names; those states count as written.
- An interpolated `role` gets no role call, and a role with no function is
  skipped.

### Error plumbing and presets

- Add the `unknown-html-attribute` error kind.
- Enable it in `legacy`, `default`, `strict`, and `all`, but not `basic`, so it is
  available in the normal full checks while hidden from the minimal default.
- Add small error-crate helpers to import another collector’s errors through a
  filter/transform function and to replace a message substring throughout an
  error’s message and details.
- Update `expr.rs` to the renamed tag-checking entry point while preserving
  single inference of unconsumed interpolations.

### Schema artifacts and generators

Re-create the spike’s maintainer artifacts under `tdom-spike/`:

- `intrinsics.py`: the hand-written `Omit`, tdom-special attributes, aliases, and
  two generated blocks (HTML and ARIA).
- `dump_html.py`, `data/html.json`, `gen_html.py`: generated from
  `@markuplint/html-spec` 5.11.0 (MIT), covering HTML globals, events, elements,
  requirements, and native ARIA states.
- `dump_aria.js`, `data/aria.json`, `gen_aria.py`: generated from aria-query
  5.3.2 (Apache-2.0), covering roles, ARIA attributes, and role functions.
- `demo.py`, `check_demo.py`, and `INTRINSICS.md`: the planted-mistake corpus and
  reproduction notes.
- Both generators support `--check` and fail when their generated block is stale.

The demo verifies Pyrefly’s diagnostics. Its runtime render comparison runs when
Python 3.14 with tdom 0.1.20 is available; otherwise execution records that gap
rather than treating it as verified.

The schema artifacts are reference/maintainer material; the generated module is
not bundled into the Pyrefly binary or stubs.

### Documentation

- Replace the warning/draft text in `website/docs/html.mdx` with current support
  behavior and examples matching the implemented diagnostics.
- Update `website/docs/tdom.mdx` to link HTML support as available while leaving
  CSS marked as a draft.
- Add an `unknown-html-attribute` section with a concise example in
  `website/docs/error-kinds.mdx`, tagged `<Since version="1.6.0">`.
- Keep documentation concise and avoid expanding beyond the behavior implemented.

### Tests and verification

Add fresh tests for the current tree:

- element attribute types, literal enums, boolean/enum acceptance, case
  insensitivity, tdom special attributes, repeated attributes, and unknown
  attributes;
- spreads, `None` spreads, `TypedDict` spreads, opaque mappings, non-mapping
  errors, and required attributes;
- role checks, required role states, unsupported states, native states, and
  interpolated roles;
- balanced/unbalanced t-strings, raw-text/comment skipping, non-HTML text,
  format specs, interpolations inferred exactly once, and rename/find-reference
  safety;
- LSP hover/definition/references inside checked elements and absence of
  definition on attribute names;
- generator `--check` and the demo corpus against a build with the schema,
  including the tdom render comparison when the runtime is available.

Run targeted `cargo test -p pyrefly --lib tdom`, generator checks, and the
required formatting/lint command before handing off.

## What is left to the builder

- Decide the exact test file/case organization while preserving coverage.
- Implement the parser and checker changes cleanly against the current tree.
- Re-create the schema data/generator artifacts from the pinned sources and
  verify the generated output is stable.
- Update docs and error presets.
- Keep the work reviewable and avoid unrelated changes.

# pyrefly-web roadmap

The work that remains to finish re-implementing the tdom checks in this tree,
in three areas: tdom components, plain HTML elements and ARIA roles, and CSS.

Each item comes from a research record or from a gap the in-tree documentation
already states, and the source column names it. When an item is done, read the
source for anything it leaves behind; a closed item leaves this file.

Localpowers is the first project to use this build, to test whether
deterministic tools help with building Python web apps. Its cases come from
satyrn-evals. Satyrn Canvas comes later. The captures describe the open
decisions as Canvas's; Localpowers answers them first.

The first case is `agentclinic-01-home-page` in satyrn-evals: a FastAPI 0.115
app at the project root, Jinja2 templates, a `dataclass` model and pytest,
with `uv` and `uv.lock`. Its `pyproject.toml` allows Python 3.12 and later,
while the case's spec table names 3.14. It imports no `tdom` and writes no
t-strings, so none of the tdom checks this roadmap finishes can fire in it.
Before any tdom decision below matters, the build has to install in the case
sandbox and the project has to report type errors at all.

A tdom case follows later in the same case set. The tdom decisions (D1, D3),
the HTML and ARIA items, and the CSS work below serve that case.

Records:

- *Components capture*: [2026-12-24-pyrefly-capture.md](docs/research/2026-12-24-pyrefly-capture.md)
- *Intrinsics capture*: [2026-12-24-tdom-intrinsics-capture.md](docs/research/2026-12-24-tdom-intrinsics-capture.md)
- *CSS capture*: [2026-12-24-tdom-css-capture.md](docs/research/2026-12-24-tdom-css-capture.md)

Section numbers below refer to the capture named in the source column.

## Where the re-implementation stands

| Area | State in this tree | Record | Docs |
| --- | --- | --- | --- |
| tdom components | Implemented: a t-string component call is checked as an ordinary Python call. 81 tests, two of them `bug`-marked. | Components capture §2.1 | [tdom.mdx](website/docs/tdom.mdx) |
| HTML and ARIA | Implemented and merged into `web` at `cf2e8afca`: `unknown-html-attribute`, the `tdom.intrinsics` schema module, and its generators under `tdom-spike/`. 54 element tests and 2 LSP tests. | Intrinsics capture §2; design: [2026-12-25-html-intrinsics-design.md](docs/superpowers/specs/2026-12-25-html-intrinsics-design.md) | [html.mdx](website/docs/html.mdx) |
| CSS | Not implemented here. Published as a draft design that describes behavior this build does not have: `unknown-css-property` and `bad-css-value` exist in neither `error_kind.rs` nor `error_presets.json`. | CSS capture §2.3 | [css.mdx](website/docs/css.mdx) |

The CSS prototype is on `spike/tdom-css` in the original Pyrefly checkout at
`/Users/pauleveritt/PycharmProjects/pyrefly`, with `pyrefly/lib/alt/tdom_css.rs`
and `pyrefly/lib/test/tdom_css.rs`. That checkout's `integration` branch carries
a hand port of the checker onto the newer parsed-tag model.

## Decisions that gate work

| # | Decision | Why it gates work | Source |
| --- | --- | --- | --- |
| D1 | How modules that do not import `tdom` get checked: per t-string, a project setting, or by flow into `html()` or a `Template` return. | The import gate leaves modules that build markup without importing tdom unchecked, and wrappers such as `tdom_svcs` never turn checking on. The capture calls this the biggest practical gap. It decides one rule for components and elements together. In the Canvas prototype on `spike/web-shell` in `/Users/pauleveritt/projects/pauleveritt/swiftstar`, the gate covers `components.py`, which imports tdom, and skips the generated panel modules the agent writes, which import only the standard library. | Components capture §6, §7; Intrinsics capture §7; `tdom-spike/INTRINSICS.md` gap 1 |
| D2 | How a project in the first Localpowers case gets the errors that the `basic` preset hides. | With no configuration, Pyrefly runs `basic`, which reports `unexpected-keyword` and hides `missing-argument`, `bad-argument-type`, `bad-return` and `unknown-html-attribute`, and would hide the CSS kinds. A project configuration with a preset, or an explicit `--preset default`, is the fix. This one applies to a plain FastAPI project as much as to a tdom one. | Components capture §1, §7; CSS capture §6; [tdom.mdx](website/docs/tdom.mdx) |
| D3 | Where `tdom.intrinsics` comes from: a vendored module, a project package, or upstream tdom. | Element, role and CSS checking all read that module, tdom 0.1.20 ships none, and the version it describes must be pinned. The Localpowers app needs it for HTML, ARIA and CSS checking. | Intrinsics capture §7; [html.mdx](website/docs/html.mdx) |
| D4 | Whether the CSS checker is rebuilt from the `integration` port or from `spike/tdom-css`. | The capture recommends building further work on `integration`, which already carries the newer model. | CSS capture §6, §7 |
| D5 | Whether a neutral JSON form of the CSS data is emitted for t-linter and other tools. | Not started. | CSS capture §6 |
| D6 | Whether the tdom bugs in the CSS capture are reported upstream. | None was filed. | CSS capture §4.4, §6 |
| D7 | Whether the proposal report and probe files are committed. | They are untracked in the other checkout. | CSS capture §6 |

## HTML and ARIA

Done at `cf2e8afca`: the checker, the schema artifacts and generators, the
preset entry, and the documentation. What follows stays open.

### From the review of the re-implementation

These three come from the review of the re-implementation, not from a research
record.

| # | Work | Source |
| --- | --- | --- |
| H1 | Share the metadata `supported` lookup that `check_role` repeats from `check_element`. | Review of the re-implementation |
| H2 | `tdom-spike/demo.py` still describes itself as a demo for the intrinsic-element spike. | Review of the re-implementation |
| H3 | `check_element` keys `texts` by byte range, so a literal containing an escape collapses two text attributes into one entry and the shortened bad-keyword message can name the wrong attribute. | Review of the re-implementation |

### Preserved gaps

| # | Work | Source |
| --- | --- | --- |
| H4 | `<object data>`: the generator types `data` as text, which shadows tdom's special `data` mapping (`AttrMap`). Have the generator yield to tdom's specials. | `INTRINSICS.md` gap 8; Intrinsics capture §7 |
| H5 | Native ARIA states count as provided whatever the element's other attributes are, so `<input type="text" role="switch">` passes. Make them conditional where markuplint gives a condition, such as `input` by `type`. | `INTRINSICS.md` gap 5; Intrinsics capture §7 |
| H6 | A fallback role list such as `role="switch checkbox"` is rejected. | `INTRINSICS.md` gap 5 |
| H7 | A role given by an interpolation gets only the role-name check. | `INTRINSICS.md` gap 5 |
| H8 | `permittedRoles` and implicit roles are not checked, so `<button role="heading">` passes. markuplint carries both. | `INTRINSICS.md` gap 5; design non-goals |
| H9 | The data is ARIA 1.2 (aria-query). ARIA 1.3 changes rules, such as `heading` no longer requiring `aria-level`. | `INTRINSICS.md` gap 6 |
| H10 | Token lists such as `aria-relevant`, `rel` and `sandbox` are plain `str`. | `INTRINSICS.md` gap 7 |
| H11 | An overloaded schema function reports its own overload diagnostic instead of the per-attribute one. | `INTRINSICS.md` gap 9 |
| H12 | Unknown keys inside a `TypedDict` spread are not reported, so a misspelled key goes unnoticed. | Intrinsics capture §7 |
| H13 | A balanced t-string that is not HTML, such as `t"expected <img {n}> got"`, is still checked. | `INTRINSICS.md` gap 4; Intrinsics capture §7 |
| H14 | Run the generated schema module through ty, Pyright and mypy as part of the generator's check. | `INTRINSICS.md` gap 10; Intrinsics capture §7 |
| H15 | Audit the seed: an attribute-by-attribute diff of markuplint against html-validate. | Intrinsics capture §7 |
| H16 | The opaque mapping type is built in two places, and spread and callback values are rewritten in place and then guarded by `unreachable!`. A resolved-value type would make that state unrepresentable. | Intrinsics capture §7 |

### Editor support

| # | Work | Source |
| --- | --- | --- |
| H17 | Map a cursor in literal t-string text to the synthetic keyword, for hover, go-to-definition, completion and rename. Completion was called probably the most visible feature for users. Shared with components. | `INTRINSICS.md` gap 2; Intrinsics capture §7 |

### Not planned

- SVG, MathML and custom elements.
- Structural rules: label matching, nesting, heading order, duplicate ids. Run
  html-validate or axe-core on rendered output in tests instead.
- A field-wise fast path. It was not built because about 115 µs per tag was
  judged acceptable.

### Upstream to tdom

Nothing was proposed. Read tdom #114 and #115 first. The open points for the
tdom maintainers are the module name, a `.py` module or a `.pyi` stub, the
`role_<name>` naming, and encoding native states as a return type.

## CSS

Nothing of the CSS checker is in this tree. Rebuild it here, then close its
gaps.

### Rebuild

| # | Work | Source |
| --- | --- | --- |
| C1 | Settle D1, D2 and D4 first, then add the checker on the newer model: `pyrefly/lib/alt/tdom_css.rs`, its tests, the `unknown-css-property` and `bad-css-value` error kinds, their preset entries, `tdom-spike/gen_css.py` with the generated `css_properties` and `css_vocabulary` declarations, and the documentation, including removing the draft warning from [css.mdx](website/docs/css.mdx). | CSS capture §2.3, §7 |

### Gaps to close in the rebuild

| # | Work | Source |
| --- | --- | --- |
| C2 | Add a color kind marker, so `scrollbar-color: autoo` can say "or two colors". | CSS capture §6, §7 |
| C3 | Add hints for deprecated names, such as `grid-gap` to `gap`. | CSS capture §6, §7 |
| C4 | Report a CSS message, not Pyrefly's generic assignment error, for dicts whose value type is a union, such as `dict[str, str \| int]`. | CSS capture §6 |
| C5 | Check an f-string used as a dict value. | CSS capture §6 |
| C6 | Give token-precise ranges inside string literals that contain escape sequences; the whole string is underlined today. | CSS capture §6 |
| C7 | Fill the keywords for `text-autospace`, for example from css-tree's patched data. | CSS capture §6 |
| C8 | Close the 29-property gap where a kind is accepted alone but the grammar needs a partner. | CSS capture §6 |
| C9 | Answer "is this a complete value" in the generator with css-tree rather than by hand. | CSS capture §6, §7 |

### Measure

| # | Work | Source |
| --- | --- | --- |
| C10 | Add grammar-based fuzzing for false positives: generate valid values, confirm them with css-tree, require silence from the checker. | CSS capture §6, §7 |
| C11 | Run a held-out fix-loop benchmark on code the checker was not tuned against, and compare message wordings. | CSS capture §6 |
| C12 | Reach the evaluation size the review recommended: 50 to 100 components, two or three models, a real-page set, and precision and recall per mistake class. Keep the planted-mistake corpus as a regression test, and make its runner compare message text as well as line and kind. | CSS capture §6, §7 |

### Later and not planned

- Use the short property and keyword descriptions from `@vscode/web-custom-data`
  in messages. It is untested.
- A separate spike for `class=` names checked against `.css` files, and for
  `.css` files as a symbol source: class names, custom properties,
  go-to-definition and unknown-class checks. The review rated this the highest
  ceiling of the proposal, with a false-positive risk from utility-class
  frameworks such as Tailwind. It bears directly on Localpowers and Canvas if
  their agents style UI through classes.
- Typed `attr()` as a bridge from Python values in templates to CSS rules. A
  separate feature.
- Not planned: fine-tuning a model on grammar-generated data, which the capture
  says to try only if a target model fails the fuzz and benchmark above; linting
  `.css` files for their own sake; MPL-2.0 Rust dependencies.

### Not verified

The CSS work was never checked for release-build speed after round 2, in a
language server, in a browser or WKWebView, or against the full Pyrefly suite
and conformance.

## tdom components

The checker is in this tree. Its remaining work is the same import gate as
D1, plus the gaps below.

| # | Work | Source |
| --- | --- | --- |
| T1 | Settle D1. Component modules that never import `tdom`, and packages that wrap it such as `tdom_svcs`, are not checked. | Components capture §6; [tdom.mdx](website/docs/tdom.mdx) |
| T2 | Arguments a tdom extension adds at runtime, such as a component processor's `provided_attrs`, produce false missing-argument errors. Documented, not solved. | Components capture §6; [tdom.mdx](website/docs/tdom.mdx) |
| T3 | An overloaded component passes `children` if any overload declares it, while tdom decides from the implementation's signature. A `bug`-marked test pins this. | Components capture §6 |
| T4 | Report what tdom rejects but Pyrefly accepts: a component with `*args` or a positional-only parameter without a default, a component's return type, mismatched closing tags, and content dropped by a component without `children`. | Components capture §6 |
| T5 | Fix the wrong types: an empty interpolated `class` or `style` passes `None` at runtime but is typed `str`, and character references such as `&amp;` are not decoded, so a value cannot match a `Literal`. A `bug`-marked test covers the second. | Components capture §6 |
| T6 | For an overloaded component, `children` shows in "no matching overload" errors as `**dict[str, Template]` rather than by name. | Components capture §6 |
| T7 | Three crate-private helpers were made visible within the crate. An upstream maintainer may object. | Components capture §6 |
| T8 | Prove that each interpolation is inferred exactly once. Expressions are tracked by source range and duplicate errors are merged, so no direct test proves it. | Components capture §6 |
| T9 | Editor features inside tags: hover and go-to-definition work on component callees, and attribute names are partly indexed, but semantic tokens, inlay hints, signature help and completion were not exercised. An "extract into tdom component" refactoring is sketched but not built, and "extract into helper" probably appears for a selection inside a t-string. | Components capture §6, §7 |
| T10 | Upstream nothing yet. The drafts need the owner's wording, and the mypy_primer result is unknown because upstream CI has never run on the work. | Components capture §6 |

Not verified for components: Windows and Linux beyond the release workflow's
smoke test, and any wheel other than macOS arm64.

## Release and packaging

From the review of the pyrefly-web build. Check each against
[.github/workflows/web_release.yml](.github/workflows/web_release.yml) before
changing it. Localpowers is the first project to install this build, so these
items land before its web-app work can measure anything.

| # | Work | Source |
| --- | --- | --- |
| R1 | The file-name check runs after the prerelease is public. Create a draft, check it, then publish. | Components capture §6, §7 |
| R2 | A manual run with a `web-v` tag selected releases, despite the comment on the workflow. | Components capture §6 |
| R3 | Tie the static fork version in `pyrefly/pyproject.toml` to the Cargo version in CI, so a rebase cannot leave them apart. | Components capture §6, §7 |
| R4 | `pyrefly --version` looks like an upstream build. | Components capture §6 |
| R5 | The README's "unknown attributes" could read as Python attribute access. | Components capture §6 |
| R6 | The arm64 smoke test cannot catch a wrong jemalloc page size. | Components capture §6 |
| R7 | Offer a pip install command as well as the uv one. | Components capture §6 |
| R8 | The smoke test drops stderr when a `--version` check fails. | Components capture §6 |

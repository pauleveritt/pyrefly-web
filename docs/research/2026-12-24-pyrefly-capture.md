# Capture: tdom component checking in Pyrefly, and the pyrefly-web build

Date: 2026-12-24. Repository: a local checkout of `pyrefly-org/pyrefly`. Branches: `tdom` and `web`.

## How this record was assembled

The work ran over several days, and its working notes were condensed more than once along the way. This record is therefore rebuilt from durable sources, not from recollection:

- the commit history of `tdom`, `web` and the backup branch `tdom-pre-recut`;
- the plan, spec and draft files kept as local planning notes;
- the task log for the packaging work;
- the progress reports the work wrote as each step finished.

Each claim below was checked against one of those sources. Claims from the earlier phases (sections 2.1 to 2.3) rest on the commit messages and the saved progress reports only, because the intermediate code no longer exists on any branch except `tdom-pre-recut`.

## 1. Goal

**What the work set out to do.** tdom writes HTML with Python 3.14 t-strings. A tag whose name is an interpolation is a component, and at render time tdom calls it with the tag's attributes as keyword arguments. For example, a `Card` tag with a `title` attribute, a bare `featured` flag and some content becomes a call to `Card` with `title`, `featured=True` and `children`.

Before this work, a wrong attribute type, a missing attribute or a typo only showed up when the page rendered. The goal was to make Pyrefly report those mistakes statically, as ordinary call errors, in a form that could go upstream to `pyrefly-org/pyrefly`.

A second goal came later. The owner wanted a small audience to use the checker before upstreaming finishes. That means an installable build that needs no Rust toolchain, named and marked as unofficial.

**Why it matters to Satyrn Canvas.** Canvas renders its whole UI in Python with tdom, inside an ACP agent process, and shows it in a WKWebView shell. Agents, including small local models, write and edit those tdom components, panels for example. Three findings bear directly on that:

- **A component mistake becomes a check-time error, not a broken page.** A wrong prop type or a misspelled attribute is reported before render, at the offending value or name, and a missing prop at the component callee, in the same wording as any Python call error. A tool loop can feed that back to a model.
- **Pyrefly's default preset hides most of these errors.** In a project with no Pyrefly configuration file, Pyrefly runs a minimal preset called `basic`. It reports unknown attributes, but not missing or wrongly typed ones. Canvas must give its projects a configuration, or pass a preset explicitly, or agents will never see most component errors. See 4.3.
- **The checker only runs in modules that import tdom.** A component module that never imports tdom is not checked. See 6.

## 2. What was built

### 2.1 The `tdom` branch: the upstream candidate

The branch is cut from `origin/main` at `6f9b1a4406`, after `main` was fast-forwarded 6,036 commits and `origin` was pointed at the renamed repository `pyrefly-org/pyrefly`. It carries six commits:

| Commit | Content |
|---|---|
| `5a45caefcd` | The checker, with its tests. |
| `613be20ab0` | A user docs page, "tdom Support". |
| `f0b8def0cc` | `children` passed as a `Template`; union callees checked per member; scanner fixes. |
| `46272e492a` | Docs: shorter attribute rules; `children` is a `Template`. |
| `ed213ff588` | Rename safety; tdom's naming, format-spec and parsing rules. |
| `cf0834e550` | Docs: non-HTML t-strings and overloaded components. |

Against `main`, the branch changes 12 files, adding 2,061 lines and removing 5. The older working history, 17 commits in small steps, is kept on the local branch `tdom-pre-recut`. The branch started from a feature written months earlier on another local branch. That code no longer compiled against current upstream and was ported to new API names, with no change in behavior. Three unrelated features from that older branch were deliberately left out: an overlay-check command, cross-reference export data and an `assert_never` error code. None of them is needed for tdom.

**Where the pieces live:**

| Path | Role |
|---|---|
| `pyrefly/lib/alt/tdom.rs` | The checker: an HTML scanner and the call construction. |
| `pyrefly/lib/alt/expr.rs` | The t-string expression arm calls the checker, then infers every expression the checker did not consume. |
| `pyrefly/lib/binding/bindings.rs`, `pyrefly/lib/binding/stmt.rs` | During binding, any `import tdom` or `from tdom… import` sets a per-module flag that turns checking on. This includes imports inside functions or under `TYPE_CHECKING`. |
| `pyrefly/lib/alt/call.rs`, `callable.rs`, `narrow.rs` | Three existing helpers made visible inside the crate: deprecation reporting, union-call value collection and `None` narrowing. |
| `pyrefly/lib/test/tdom_components.rs` | 81 tests. |
| `website/docs/tdom.mdx`, `website/sidebars.ts` | The docs page, listed under "Third-Party Extensions" after Django and tagged `since: 1.6.0`. |

**How the checker works.**

*Scanning.* For each t-string in a module that imports tdom, a scanner walks the literal text and the interpolations as one stream of HTML. It finds component tags, meaning `<` followed directly by an interpolation. It reads attribute names and values the way Python's HTML parser does:

- quoted, unquoted and bare attributes;
- names with punctuation such as `@click` or `x-on:click`;
- non-ASCII text, with lowercasing by Python's `str.lower` rules;
- a `/` that is not part of `/>` is skipped;
- a `>` inside a quoted value does not end the tag.

It skips comments and the content of raw-text elements: `script`, `style`, `textarea`, `title`, `xmp`, `iframe`, `noembed` and `noframes`. It does this only when the element name matches exactly.

*Building the call.* Each component tag becomes the keyword call tdom will make:

| Attribute form | What is passed |
|---|---|
| A lone interpolation, quoted or not | The interpolated object, with its own type. |
| Mixed text and interpolations, any conversion (`!r` and the like), any non-empty format spec, or the debug form `{x=}` | `str`. |
| An empty format spec (`{x:}`) | The object. |
| The `callback` format spec | What calling the value returns. |
| A spread (`{attrs}`) | Checked as `**attrs`. A `None` spread passes nothing. |
| `class` and `style` | `str`. A repeated one merges, as tdom does. A bare `class` alone passes `True`, but yields to a later valued one. |
| A `data` or `aria` mapping | Expanded as `**dict[str, Any]`. |
| A bare flag | `True`. |

*Names and `children`.* Names follow tdom's rules for each callee. A kebab-case name becomes snake_case only when that snake_case name is one of the callee's named parameters; otherwise the hyphenated name goes to `**kwargs` unchanged. tdom passes `children`, always as a `Template`, only to a callable that declares a parameter named `children`. The checker decides this from the resolved call target, so callable objects, `type[C]`, `functools.partial` and overloads are covered. A union callee is called once per member, because tdom decides names and `children` per member at runtime. An attribute literally named `children` is reported, as tdom rejects it.

*Positions and rename safety.* Errors point at the attribute: an unknown attribute underlines its name, and a wrong type underlines its value. Every character of literal text carries its own source position. Only attribute names whose source range is exact are passed as named keywords. The call machinery indexes a keyword name as a reference to the field it sets, and that index drives rename and find-references. A name inside literal text that contains an escape, and the synthesized `children`, go into a separate `**` mapping that is not indexed.

*Every interpolation is still checked.* The checker returns the set of expression ranges it consumed. The expression pass infers every other interpolation exactly once, so hover and errors inside interpolations behave as before.

*A non-callable after `<` is plain text.* In a tdom-importing module, a t-string need not be HTML (SQL text, for example), so a `<` before a non-callable value is not treated as a component.

### 2.2 Records written alongside the branch

These files are local planning notes, kept outside git, so they exist only on disk in the local checkout.

- `plans/2026-12-20-tdom-upstream-readiness.md`: the nine-task plan that produced the current branch. It records decisions D1 to D6, which are in section 3.
- `drafts/2026-12-20-tdom-upstream-texts.md`: an outline for an upstream issue and PR. Pyrefly's `AI_POLICY.md` requires issue and PR text written by a person, so it is a set of notes for the owner to rewrite, not text to post. Its mypy_primer section is an empty placeholder until CI runs.
- `specs/2026-12-21-pyrefly-web-design.md` and `plans/2026-12-24-pyrefly-web.md`: the design and plan for the packaging in 2.4.

### 2.3 Changes to the local tdom checkout

The local tdom checkout in the t-strings workspace was moved to upstream `main` at `210d68b`, which is release v0.1.20 plus 9 unreleased commits. Its uncommitted work was not related to the owner's tdom fork, so it was kept on a local branch, `paul/wip-before-sync-2026-12-20`, rather than deleted. The local `specification` branch, which came from the owner's tdom fork, was deleted, along with an empty folder it had left behind. The copy of that branch on GitHub was not touched.

### 2.4 The `web` branch: the unofficial pyrefly-web build

`web` is `tdom` plus four packaging commits. These exist only for the fork and are not meant for upstream.

| Commit | Content |
|---|---|
| `b525fa1c4c` | `pyrefly/pyproject.toml`: the distribution is renamed `pyrefly-web`. Its description says it is unofficial and not affiliated with the Pyrefly project. Status is Alpha, and the URLs point to `pauleveritt/pyrefly-web`. A fixed version, `1.6.0.dev5+web.1`, replaces the version maturin would take from `Cargo.toml`. `pyrefly/python/pyrefly/__init__.py` now reads the version of the `pyrefly-web` distribution. Adds `.github/web/smoke_test.py`. |
| `cb90f7d4a0` | `.github/workflows/web_release.yml`: the release workflow. |
| `a8e96ad813` | A notice at the top of `README.md`. It is also the package's long description, because `pyrefly/README.md` links to it. |
| `3934d469c1` | Both install commands gain `--no-index`. |

**Packaging choices.**

- *The command and module are still `pyrefly`.* Editors, scripts and `python -m pyrefly` work without setup. The cost is that the fork replaces the official Pyrefly in any environment it is installed into.
- *`Cargo.toml` is untouched,* so upstream version bumps cause no rebase conflicts. As a result, `pyrefly --version` shows the upstream base version, `1.6.0-dev.5`, not the fork's version.

**The smoke test** takes the expected version and runs against an installed wheel. It checks four things:

- the `pyrefly --version` command;
- `python -m pyrefly --version`;
- that the distribution version and `pyrefly.__version__` both equal the expected one;
- a tdom check: it writes a tiny `tdom` stub and a module with one missing-argument component error into a temporary folder, runs `pyrefly check` with Python 3.14 and the `default` preset, and requires exactly one `missing-argument` error naming the missing attribute.

The test sources are held as string literals, so the repository's formatter, which targets Python 3.13, never parses a t-string.

**The release workflow** has three jobs:

- *A version job* reads `project.version` from `pyproject.toml`. On a tag push, it fails unless the tag is `web-v` followed by that version.
- *A build job* uses `PyO3/maturin-action` to build release wheels on five runners: macOS arm64 and x86-64, Linux x86-64 and aarch64 (manylinux), and Windows x86-64. It does no PGO or BOLT optimization. The jemalloc page-size settings match upstream: 14 on macOS arm64 and 16 on Linux aarch64. Each wheel is installed and smoke-tested on the machine that built it.
- *A release job*, on tags only, creates a GitHub prerelease with the wheels attached. It then compares the attached file names with the built ones, in case GitHub renamed a name that contains `+`.

Permissions are read-only, except for the release job. Checkouts do not keep credentials. Tag and version values reach the shell only through environment variables.

**Install.** Users install with `uv tool install pyrefly-web --no-index --find-links` and the release's `expanded_assets` page URL. The installer picks the wheel for the platform.

**Publishing.** The fork is public at `github.com/pauleveritt/pyrefly-web`, with `web` as its default branch, so its front page shows the unofficial notice. Only `main` and `web` are pushed; `tdom`, the spikes and `integration` stay local. Of upstream's workflows, only the release workflow is registered on the fork; the others run only on pushes to `main`, pull requests or schedules, and a fork runs no schedules by default. The tag `web-v1.6.0.dev5+web.1` points at `d0470ecd91`, and its run built all five wheels, passed every smoke test and created the prerelease "pyrefly-web 1.6.0.dev5+web.1 (unofficial)" with the five wheels attached. The commit IDs in this record are those of the published history.

**The README notice** says:

- the build is unofficial, what it adds, and where to report problems;
- how to install it;
- to uninstall the official `pyrefly` from the same environment first;
- that `pyrefly --version` shows the upstream base;
- that a project needs a `pyrefly.toml` or a `[tool.pyrefly]` table, because the minimal preset hides missing and wrongly typed attributes.

## 3. Decisions

O means the owner decided; W means the work proposed it and the owner accepted it, usually by approving the plan that contained it; W* means the work decided it during implementation and recorded it as a ruling.

| # | Decision | Alternatives | Reason | By |
|---|---|---|---|---|
| 1 | Branch carries only the tdom work | Carry the three unrelated fork features | None is used by tdom; smaller upstream surface | O, confirmed by W |
| 2 | Base on `pyrefly-org/pyrefly` `main` | Old repository name | Repository moved | O |
| 3 | Check only modules that import tdom (plan D2) | Check every 3.14 t-string with `<{…}` | Matches how built-in pytest support turns on; avoids surprises in unrelated code | O |
| 4 | Add a website docs page under Third-Party Extensions | Keep a separate markdown note | Upstream pattern for library support (issue #168: built-in support per library, no plugin system) | O |
| 5 | Do not open an upstream issue or PR yet | Open an issue first | Owner's call; the plan's D6 still recommends issue first, then small stacked PRs | O |
| 6 | Match tdom v0.1.20 (D1) | Older 0.1.13 notes | Current release; component rules unchanged on tdom `main` | W |
| 7 | Report duplicate attributes as an error, stricter than tdom (D3) | Keep the last value as tdom does | Almost always a mistake | W |
| 8 | Document, not model, arguments that tdom extensions supply via `provided_attrs` (D4) | Model the hook | Hook is runtime-pluggable; out of scope | W |
| 9 | Leave new diagnostics for later (D5): return type, mismatched closing tag, dropped children | Add now | Keep the first PR focused | W |
| 10 | Replace synthetic AST call nodes with a parsed-tag model | Keep synthetic nodes | Expected maintainer pushback; simpler | W |
| 11 | `children` is a `Template` at a real source range | An explicit `Any` | Matches tdom; catches wrong annotations; avoids `explicit-any-use` | W* |
| 12 | Only exact-range attribute names become named keywords; others and `children` go in an unindexed `**` mapping | Pass every name as a keyword | Rename was corrupting templates (see 5) | W* |
| 13 | A `<` before a non-callable value is text | Report it as a non-callable component | Removes false errors in SQL and other non-HTML t-strings; costs the error for a deliberately non-callable component | W* |
| 14 | Full Unicode lowercasing for names | ASCII only | Matches Python's `str.lower` | W* |
| 15 | Expressions tracked by source range to avoid double inference | Track by identity | Reuses the existing t-string walk | W* |
| 16 | Ship an unofficial fork, `pyrefly-web`, as GitHub release wheels; no PyPI; no Rust toolchain for users | PyPI under a new name; install from git (needs Rust) | Small audience; name on PyPI belongs to upstream | O |
| 17 | Keep the command and module named `pyrefly` | `pyrefly-web` command; both via a companion package | Tools and editors work unchanged; fork replaces official in that environment | O, on W's recommendation |
| 18 | Clearly unofficial; keep upstream licence, headers and development standards | — | Goal is to upstream as much as possible | O |
| 19 | `tdom` stays the clean upstream candidate; `web` sits on top | One branch | Upstreaming needs a clean stack | O (design approval) |
| 20 | Static version in `pyproject.toml`, `<upstream>+web.N` | Edit `Cargo.toml` | `Cargo.toml` changes every upstream release | W |
| 21 | Do not edit upstream workflows; disable unwanted ones in the fork's settings | Delete or edit them | Avoids rebase conflicts | W |
| 22 | Smoke test passes `--preset default` | Rely on no-config behavior | `basic` hid the very error under test | W* |
| 23 | `--no-index` in install commands | `--find-links` alone | `--find-links` adds to PyPI rather than replacing it, and the name is unregistered there | W* (from review) |
| 24 | Meta's MIT header on fork-written files | Another header | Upstream convention, as the spec asks | W* |
| 25 | `web` lives in the same working tree as `tdom` | A separate working tree | The environment refused git operations outside one working tree | W* |

## 4. Results

Marks: **measured** means a number was recorded from a run. **Verified** means a run or test confirmed it. **Inferred** means reasoned from code or documents without a run. n is the number of runs or cases. Unless stated, runs were on macOS arm64 with a debug build.

### 4.1 Checker correctness

| Claim | Mark | n and conditions |
|---|---|---|
| All tdom component tests pass. | verified | n = 81 tests, `cargo test -p pyrefly --lib tdom_components` |
| Full test suite: 12,825 passed, 0 failed, after the final fixes. | measured | n = 1 run, debug build, one test skipped (below) |
| `test_protocol_overloaded_generic_self_non_conforming_still_rejected` overflows the stack in a debug build and passes in a release build. It contains no t-strings. | verified | debug: repeated runs, including with a 64 MB stack; release: n = 1 |
| A code-lens timing test fails under heavy load and passes alone. | verified | failed in several full-suite runs; passed 3 of 3 alone |
| Lint is clean, apart from one existing clippy warning in `pyrefly_graph`. | verified | every commit |
| Each new test failed before its fix. Exceptions: tests that only added coverage, such as a plain alias and a union with a mismatched argument. | verified | per fix |
| The rename-corruption test catches the old code. On the pre-fix code, find-references on a dataclass field listed a bogus range spanning escaped markup. | verified | n = 1; the `children` half of that test was not separately run against the old code |
| Release build over tdom's own repository: 15 errors. None is a false positive from the checker on valid component code. | verified | n = 1 run, tdom at `210d68b` |

The 15 tdom-repository errors break down as follows:

- deliberate error cases in tdom's own tests;
- a genuine annotation bug in tdom's `processor_test.py`, near line 1953, where `**kws` is annotated as a `dict`;
- a correct float-versus-int report;
- `provided_attrs` extension-hook cases, as expected under decision 8;
- four errors not related to components: a `super` call, two unsafe-overlap reports and an `isinstance` call outside any t-string.

Fixes along the way removed two reports. One was a real false positive on non-HTML text in `parser_utils_test`. The other was tdom's own deliberate test of a non-callable component, removed by decision 13.

### 4.2 tdom runtime behavior the checker follows

Each row was settled by running tdom `main` at `210d68b` under Python 3.14.2.

| Behavior | Mark |
|---|---|
| `children` is always a `Template`, passed only when the callable has a named `children` parameter. | verified |
| A literal `children` attribute raises an error. | verified |
| Named parameters are positional-or-keyword and keyword-only ones. A positional-only parameter without a default, or `*args`, makes tdom raise. | verified |
| Kebab-case becomes snake_case, with lowercasing, only when the snake name is a named parameter. Otherwise the lowercased hyphenated name goes to `**kwargs`. | verified |
| An empty format spec passes the object; the debug form passes a `str`; a lone interpolation passes the object; mixed text, conversions and other specs give `str`; `callback` passes the call's result. | verified |
| Repeated `class` and `style` merge. A bare `class` alone passes `True`. | verified |
| A stray `/` inside a tag is skipped. | verified |
| `<title-x>` and `<style-foo>` are normal elements. `<title/>` closes itself. | verified |
| `</>` is invalid: a component must close with its own interpolated name. | verified |
| A comment ends at the first `-->` or `--!>`. Without either, `>` or `->` straight after `<!--` ends it. | verified |
| A non-HTML t-string such as `a <{limit}` is accepted at runtime. | verified |
| For an overloaded callable, tdom inspects the implementation's signature. | verified |
| Component rules are the same in v0.1.20 and on tdom `main`. | verified by reading the unreleased commits and running `main` |

### 4.3 Presets

| Claim | Mark | n and conditions |
|---|---|---|
| With no configuration file, Pyrefly uses the `basic` preset. It reports `unexpected-keyword` for a component but not `missing-argument` or `bad-argument-type`. It also hides a plain `int`-typed variable assigned a string. | verified | n = 3 files, release-built wheel, CLI |
| An empty `pyrefly.toml`, or a `[tool.pyrefly]` table in `pyproject.toml`, turns the full checks on. | verified | n = 2 projects |

### 4.4 Packaging

| Claim | Mark | n and conditions |
|---|---|---|
| maturin accepts the fixed version and produces `pyrefly_web-1.6.0.dev5+web.1-py3-none-macosx_11_0_arm64.whl` (sdist: `pyrefly_web-1.6.0.dev5+web.1.tar.gz`). | verified | n = 1 each |
| Release wheel build time. | measured | 7 min 45 s, n = 1, developer laptop, warm dependency cache |
| The smoke test fails against official Pyrefly from PyPI: the version check fails, and the tdom check reports 0 errors. It passes 4 of 4 against the built wheel. | verified | n = 1 each |
| The documented install command with `--no-index`, pointed at a local folder of wheels, installs a working `pyrefly`. | verified | n = 1, isolated tool folder |
| The release workflow passes actionlint with shellcheck. A deliberately broken copy is rejected. | verified | n = 1 each |
| GitHub keeps `+` in release file names. Tag URLs containing `+` resolve. uv and pip both read an `expanded_assets` page. | verified | on other projects' releases, then on the pyrefly-web release |
| All five wheels build and pass the smoke test on their own runner: macOS arm64 and x86-64, Linux x86-64 and aarch64, Windows x86-64. | verified | n = 1 release run |
| The macOS x86-64 build is by far the slowest job. | measured | n = 1; still building about 26 minutes after it started, when the other four had finished |
| Installing from the published release works with both installers: `uv tool install` with `--no-index --find-links`, and `pip install` with the same two options in a Python 3.14 virtual environment. The pip install passes the smoke test 4 of 4, and the uv-installed `pyrefly` reports the missing `title` of a component. | verified | n = 1 each, macOS arm64 |

### 4.5 Upstream context, as searched at the time

| Finding | Mark |
|---|---|
| No issue, PR, discussion or branch in `pyrefly-org/pyrefly` covers tdom or HTML inside t-strings. | verified (search) |
| Related items: #2295 (basic t-string support, closed); #168 (built-in support per library, no plugin system); #4726 (editor highlighting in t-strings); discussion #854 (a model for proposing library support). | verified |
| Signals for reception: #5309, a large unannounced integration, was moved to draft as a "prototype". #5972, Django keyword checking, is the closest analogue. pytest support landed as small PRs tied to issues. | verified (reading) |
| The branch sat 270 commits past `1.6.0-dev.5`, and none of those commits touched t-strings. Several touch `bindings.rs` and `stmt.rs`, where the import flag lives, so rebases may conflict there. | verified at the time |

## 5. Bugs and dead ends

| Problem | Root cause | Fix | Lesson for a rebuild |
|---|---|---|---|
| The old feature no longer compiled. | Months of upstream API changes. | Ported to new names, behavior unchanged. | Expect to port; keep the feature in one module with few touch points. |
| An unknown-attribute error underlined the whole attribute list, and an interpolated one underlined the value. | All literal text shared the range of the whole literal segment. | A position per character; names underline the name, types underline the value. | Carry source positions per character from the start. Escapes break the mapping, so plan a fallback. |
| A spread, a value with an interpolation inside it, or an unquoted value containing `/` stopped the tag, causing false "missing" errors. | The tokenizer stopped at the first unexpected piece. | A tokenizer that follows the HTML parser's rules. | Test against the real parser's rules, not intuition. |
| Non-ASCII values were corrupted (`café` became mojibake). | Byte versus character handling. | Split only at ASCII bytes and interpolations. | Make "decoded runs are whole UTF-8" an invariant. |
| `userName` did not match `username`; `{x!r}` was typed as `x`; `a="{n}"` passed an empty string; format specs were not `str`. | Rules guessed rather than measured. | Every disputed case was run against tdom. | Measure the runtime first and write the result into tests. |
| `</>` was used in docs, module docs and 31 test lines, but tdom rejects it. | Never run against tdom. | All switched to `</{Comp}>`; docs examples run under tdom. | Run every docs example through the real library. |
| Four tests passed for the wrong reason (no space before `/>`, which tdom rejects). | Malformed input. | Fixed the inputs. | Validate test inputs with the real library too. |
| Commented-out components were checked. | Comments were not skipped. | Skip comments. | Treat comments and raw-text elements as text. |
| `{f:callback}` caused a false error in tdom's own code. | The value type was `f`, not `f()`. | Use the call's result. | Run a release build over a real codebase before declaring done. |
| Renaming a dataclass field rewrote `{Card}` or deleted markup. Critical. | Keyword names are indexed as field references; the synthesized `children` used the callee's range, and an escaped name used the whole literal's range. | Exact-range names only; everything else in an unindexed mapping. | Any synthesized argument must not carry a real-looking source range. |
| `A if flag else B` gave a false `children` error. | `children` was decided for the union as a whole. | Call each member separately. | Mirror tdom's per-callable decision. |
| The `children` value was an explicit `Any` at offset 0, which tripped `explicit-any-use`. | Placeholder typing. | `Template` at a real range. | Type synthesized values as the runtime does. |
| A full-suite stack overflow. | A debug-build artifact in an unrelated protocol test. | Skipped in debug; passes in release. | Reproduce under a release build before investigating. |
| The first smoke-test run reported 0 errors. | The `basic` preset. | `--preset default`, plus a README instruction. | Check the preset whenever errors are missing. |
| A planned separate working tree for `web` was refused. | The environment limits git to one working tree. | Created `web` in place. | Check the environment's limits early. |
| `--find-links` alone could install a squatted PyPI package. | It adds an index rather than replacing it. | `--no-index`. | Pin the source for any name you do not own on PyPI. |
| Two shellcheck findings in the workflow. | A PowerShell step was read as bash; `ls` in a pipeline. | Set `shell: pwsh`; use `printf`. | Run actionlint with shellcheck installed; without it, shell checks are silently skipped. |

## 6. Open questions, not done, not verified

**Not done:**

- *Nothing has gone upstream.* No issue or PR is open, and the drafts still need the owner's own wording.
- *The mypy_primer result is unknown,* because upstream CI has never run on this work. The fork's release workflow is separate and does not run it.
- *An "extract into tdom component" refactoring was sketched but not built.* Pyrefly has about 22 refactorings and about 17 quick fixes, and none of them works inside f-strings or t-strings. The sketch:
  - accept only a complete HTML fragment;
  - reuse extract-function's parameter selection;
  - add annotations with the machinery that implementing abstract members uses;
  - copy the source text, so escapes are kept;
  - insert the new function before the enclosing statement.

  A related probable bug, from reading the code and not run: "extract into helper" appears for a selection inside a t-string.

**Open questions:**

- *The import gate.* Component modules without a tdom import, and packages that wrap tdom such as `tdom_svcs`, are not checked. An upstream maintainer is likely to ask about this, and Canvas's own component files may be affected.
- *Extension-supplied arguments* (`provided_attrs`) give false missing-argument errors. This is documented, not solved.
- *Overloads.* tdom inspects the implementation's signature, which Pyrefly's overload type does not keep. Pyrefly passes `children` if any overload declares it. A `bug`-marked test pins this.
- *Not reported yet:* components with `*args` or a positional-only parameter without a default, both of which tdom rejects; a component's return type; mismatched closing tags; content dropped by a component without `children`.
- *Wrong types:*
  - An empty interpolated `class` or `style` passes `None` at runtime but is typed `str`.
  - Character references such as `&amp;` are not decoded, so such a value cannot match a `Literal`. A `bug` test marks this.
- *Error wording.* For overloaded components, `children` now shows up in "no matching overload" errors as `**dict[str, Template]`, not by name.
- *Visibility.* Three crate-private helpers were made visible within the crate. A maintainer may object.
- *An extra fallback inference.* Expressions are tracked by source range. If two expressions ever shared a range, one would skip the fallback inference. No direct test proves each interpolation is inferred exactly once, because duplicate errors are merged.
- *Deferred packaging items from the final review:*
  - The file-name check runs after the prerelease is already public; use a draft first.
  - A manual run with a `web-v` tag selected does release, despite the comment.
  - Nothing ties the static version to `Cargo.toml` after a rebase.
  - `pyrefly --version` looks like an upstream build.
  - The README's "unknown attributes" could read as Python attribute access.
  - The arm64 smoke test cannot catch a wrong jemalloc page size.
  - Only a uv install command is given, not a pip one.
  - The smoke test drops stderr when a `--version` check fails.

**Not verified:**

- Running the checker on Windows or Linux beyond the release workflow's smoke test, and installing any wheel other than macOS arm64 from the release.
- Editor features beyond hover, go-to-definition and find-references.
- Editor support inside tags is partial. Hover and go-to-definition work on component callees, and hover on an attribute name showed `Template`. Exact-range attribute names are indexed for find-references and rename; escaped names and the synthesized `children` are deliberately not. Semantic tokens, inlay hints, signature help and completion inside tags were not exercised.

**Related work elsewhere in the same checkout, not part of this record.** Two spike branches extend the checker:

- `spike/tdom-intrinsics`: plain-HTML element and ARIA checking from generated schemas. It is based on `tdom` at `cf0834e550`.
- `spike/tdom-css`: CSS checking. It is based on the older `main` and carries older copies of the tdom files.

A local `integration` branch combines `web` with both spikes. The CSS checker was ported by hand onto the newer parsed-tag model there, and recorded as a merge so that later CSS commits merge cleanly. Whether `integration` becomes what pyrefly-web releases is undecided.

## 7. What a rebuild should keep, change or skip (suggestions)

**Keep:**

- Checking components as ordinary calls through Pyrefly's own call machinery. It gives familiar messages and handles unions, overloads, `partial` and callable objects for free.
- A parsed-tag model with no synthetic syntax tree.
- Per-character source positions.
- Exact-range keywords plus an unindexed mapping for everything else.
- The import gate as the default, so unrelated code is never affected.
- Measuring every runtime rule against tdom, and turning each result into a test.
- `bug`-marked tests for every known gap.
- For packaging: unchanged command and module names, a fixed version in `pyproject.toml`, a smoke test that proves the tdom support on every platform, and `--no-index`.

**Change:**

- Decide early how files that never import tdom get checked. A configuration key or an import of a wrapper package are the options seen so far. Canvas's own layout should drive this decision.
- Make the preset problem impossible to miss. Ship a configuration with every Canvas project, or always pass a preset.
- Create the release as a draft and publish only after the file-name check.
- Tie the fork version to the Cargo version in CI.

**Skip (suggestion):**

- The extract-component refactoring, until core support is upstream.
- Duplicate-attribute strictness, unless users ask for it.
- Fine-grained rules for rare constructs (`xmp`, `noembed`, odd comment endings). They matter for zero false positives on tdom's own repository, but less for agent-written panels.

## 8. Source records

| Record | What to check there |
|---|---|
| Commits `5a45caefcd`, `613be20ab0`, `f0b8def0cc`, `46272e492a`, `ed213ff588`, `cf0834e550` on `tdom` | Checker, tests and docs. Commit messages explain the reasons. |
| Commits `b525fa1c4c`, `cb90f7d4a0`, `a8e96ad813`, `3934d469c1` on `web` | Packaging, workflow, README, `--no-index`. |
| Branch `tdom-pre-recut` | The earlier 17-step history, including the first error-span fix and the parsed-tag refactor. |
| `pyrefly/lib/alt/tdom.rs` module documentation | The checker's invariants, stated in four points. |
| `pyrefly/lib/test/tdom_components.rs` | 81 tests, including bug-marked gaps and a find-references test. |
| `website/docs/tdom.mdx` | User-facing rules and Limitations. |
| `plans/2026-12-20-tdom-upstream-readiness.md` (local) | Nine-task plan, decisions D1 to D6. |
| `drafts/2026-12-20-tdom-upstream-texts.md` (local) | Issue and PR outline; the owner must rewrite it. |
| `specs/2026-12-21-pyrefly-web-design.md`, `plans/2026-12-24-pyrefly-web.md` (local) | pyrefly-web design and plan, including Review Focus and the maintenance steps. |
| Packaging task log (local) | Packaging task log: rulings, review findings, deferred items. |
| tdom checkout at `210d68b`; local branch `paul/wip-before-sync-2026-12-20` | The tdom version the rules were measured against, and the saved local work. |
| Upstream references: #168, #2295, #4726, discussion #854, #5309, #5972; `AI_POLICY.md` | Upstream context and constraints. |

/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Type-check the attributes of plain (lowercase) HTML elements in tdom t-strings
//! against the per-tag schema in `tdom.intrinsics`.
//!
//! `t'<a href={x}>'` is checked as the call `tdom.intrinsics.a(href=x)`, whose
//! `**attrs: Unpack[AAttrs]` declares the attributes `<a>` accepts.

use pyrefly_python::sys_info::PythonVersion;

use crate::test::util::TestEnv;
use crate::testcase;

/// A 3.14 environment with a minimal `tdom` and a small `tdom.intrinsics` schema,
/// shaped like the generated one: a functional TypedDict per group of attributes,
/// so names such as `class` and `aria-label` are keys, composed by class syntax.
fn env() -> TestEnv {
    let mut env = TestEnv::new_with_version(PythonVersion::new(3, 14, 0));
    env.add(
        "tdom",
        r#"
from string.templatelib import Template
class Node: ...
def html(template: Template) -> Node: ...
"#,
    );
    env.add(
        "tdom.intrinsics",
        r#"
from collections.abc import Mapping, Sequence
from typing import Literal, Required, TypedDict, Unpack

type ClassValue = str | Sequence[str | None] | Mapping[str, object] | None

_Globals = TypedDict("_Globals", {
    "class": ClassValue,
    "style": str | Mapping[str, object] | None,
    "data": Mapping[str, object] | None,
    "aria": Mapping[str, object] | None,
    "id": str | None,
    "title": str | None,
    "aria-label": str | None,
    "aria-checked": Literal["true", "false", "mixed"] | None,
    "aria-pressed": Literal["true", "false", "mixed"] | None,
    "role": Literal[
        "alert", "button", "checkbox", "dialog", "generic", "link", "presentation", "switch", "tab"
    ] | None,
}, total=False)
class GlobalAttrs(_Globals, total=False): ...

_AOwn = TypedDict("_AOwn", {
    "href": str | None,
    "target": Literal["_blank", "_self", "_parent", "_top"] | str | None,
}, total=False)
class AAttrs(GlobalAttrs, _AOwn, total=False): ...

_InputOwn = TypedDict("_InputOwn", {
    "type": Literal["text", "checkbox", "email", "number"] | None,
    "disabled": bool | Literal["", "disabled"] | None,
    "value": str | int | float | None,
}, total=False)
class InputAttrs(GlobalAttrs, _InputOwn, total=False): ...

_ImgOwn = TypedDict("_ImgOwn", {
    "src": Required[str],
    "alt": Required[str | Literal[True]],
}, total=False)
class ImgAttrs(GlobalAttrs, _ImgOwn, total=False): ...

def a(**attrs: Unpack[AAttrs]) -> None: ...
def img(**attrs: Unpack[ImgAttrs]) -> None: ...
def div(**attrs: Unpack[GlobalAttrs]) -> None: ...
# An element function returns the ARIA states the element provides natively.
def input(**attrs: Unpack[InputAttrs]) -> Literal["aria-checked"]: ...
def del_(**attrs: Unpack[GlobalAttrs]) -> None: ...

# The ARIA attributes each role supports and requires; the values are checked above.
_RoleGlobal = TypedDict("_RoleGlobal", {"aria-label": object}, total=False)
_RoleCheckboxOwn = TypedDict("_RoleCheckboxOwn", {"aria-checked": Required[object]}, total=False)
class _RoleCheckbox(_RoleGlobal, _RoleCheckboxOwn, total=False): ...
_RoleButtonOwn = TypedDict("_RoleButtonOwn", {"aria-pressed": object}, total=False)
class _RoleButton(_RoleGlobal, _RoleButtonOwn, total=False): ...
_RoleGeneric = TypedDict("_RoleGeneric", {}, total=False)
def role_checkbox(**attrs: Unpack[_RoleCheckbox]) -> None: ...
def role_button(**attrs: Unpack[_RoleButton]) -> None: ...
def role_generic(**attrs: Unpack[_RoleGeneric]) -> None: ...
def role_switch(**attrs: Unpack[_RoleCheckbox]) -> None: ...
"#,
    );
    env
}

testcase!(
    test_intrinsic_attr_type_mismatch,
    env(),
    r#"
from tdom import html
html(t'<a href={123}>x</a>')  # E: not assignable to parameter `href`
"#,
);

testcase!(
    test_intrinsic_good_attrs,
    env(),
    r#"
from tdom import html
url = "https://example.com"
html(t'<a href={url} target="_blank" id="home">x</a>')
"#,
);

testcase!(
    test_intrinsic_literal_enum_value,
    env(),
    r#"
from tdom import html
html(t'<input type="txet">')  # E: not assignable to parameter `type`
"#,
);

testcase!(
    test_intrinsic_bare_boolean,
    env(),
    r#"
from tdom import html
html(t'<input type="checkbox" disabled>')
"#,
);

testcase!(
    test_intrinsic_declared_hyphenated_attr,
    env(),
    r#"
from tdom import html
html(t'<div aria-label={1}></div>')  # E: not assignable to parameter `aria-label`
"#,
);

testcase!(
    test_intrinsic_names_are_case_insensitive,
    env(),
    r#"
from tdom import html
html(t'<A HREF={123}>x</A>')  # E: not assignable to parameter `href`
"#,
);

testcase!(
    test_intrinsic_class_sequence,
    env(),
    r#"
from tdom import html
html(t'<div class={["card", None]} style={ {"color": "red"} } data={ {"id": 1} }></div>')
"#,
);

testcase!(
    test_intrinsic_class_bad_type,
    env(),
    r#"
from tdom import html
html(t'<div class={3}></div>')  # E: not assignable to parameter `class`
"#,
);

testcase!(
    test_intrinsic_data_bad_type,
    env(),
    r#"
from tdom import html
html(t'<div data={3}></div>')  # E: not assignable to parameter `data`
"#,
);

testcase!(
    test_intrinsic_unknown_attr,
    env(),
    r#"
from tdom import html
html(t'<a hreff="/x">x</a>')  # E: Unknown attribute `hreff` on `<a>`
"#,
);

testcase!(
    test_intrinsic_unknown_attr_value_still_inferred,
    env(),
    r#"
from tdom import html
html(t'<a hreff={missing}>x</a>')  # E: Unknown attribute `hreff` on `<a>` # E: Could not find name `missing`
"#,
);

testcase!(
    test_intrinsic_undeclared_hyphenated_attrs_unchecked,
    env(),
    r#"
from tdom import html
html(t'<div data-id={1} hx-get="/rows" x-on:click="go()" @click="go()"></div>')
"#,
);

testcase!(
    test_intrinsic_unknown_aria_attr,
    env(),
    r#"
from tdom import html
html(t'<div aria-labell="x"></div>')  # E: Unknown attribute `aria-labell` on `<div>`
"#,
);

testcase!(
    test_intrinsic_tag_without_schema_unchecked,
    env(),
    r#"
from tdom import html
html(t'<my-widget size={1} hreff="x"></my-widget><span title={2}></span>')
"#,
);

testcase!(
    test_intrinsic_tag_without_schema_values_inferred,
    env(),
    r#"
from tdom import html
html(t'<span title={missing}></span>')  # E: Could not find name `missing`
"#,
);

testcase!(
    test_intrinsic_python_keyword_tag,
    env(),
    r#"
from tdom import html
html(t'<del title={1}>x</del>')  # E: not assignable to parameter `title`
"#,
);

testcase!(
    test_intrinsic_without_schema_module,
    {
        let mut env = TestEnv::new_with_version(PythonVersion::new(3, 14, 0));
        env.add(
            "tdom",
            "from string.templatelib import Template\ndef html(t: Template) -> None: ...",
        );
        env
    },
    r#"
from tdom import html
html(t'<a href={123} hreff="x">x</a>')
"#,
);

testcase!(
    test_intrinsic_inside_component_children,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, title: str, children: Template) -> Template: ...
html(t'<{Card} title="t"><a href={1}>x</a></{Card}>')  # E: not assignable to parameter `href`
"#,
);

testcase!(
    test_component_inside_intrinsic,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Badge(*, n: int) -> Template: ...
html(t'<div id={1}><{Badge} n={"x"} /></div>')  # E: not assignable to parameter `id` # E: not assignable to parameter `n`
"#,
);

testcase!(
    test_intrinsic_raw_text_content_ignored,
    env(),
    r#"
from tdom import html
html(t'<script>if (a <b) {{ go(); }}</script><a href="/">x</a>')
"#,
);

testcase!(
    test_intrinsic_callback_format_spec,
    env(),
    r#"
from tdom import html
def is_off() -> bool: ...
def label() -> int: ...
html(t'<input disabled={is_off:callback}>')
html(t'<a href={label:callback}></a>')  # E: Argument `int` is not assignable to parameter `href`
html(t'<a href={42:callback}></a>')  # E: Expected a callable, got `Literal[42]`
"#,
);

testcase!(
    test_callback_on_unchecked_tag_is_still_called,
    env(),
    r#"
from tdom import html
html(t'<svg width={42:callback}></svg>')  # E: Expected a callable, got `Literal[42]`
"#,
);

testcase!(
    test_tag_inside_comment_is_ignored,
    env(),
    r#"
from tdom import html
def f(n: int):
    html(t'<!-- <a hreff={n}> --><a href="/">x</a>')
"#,
);

testcase!(
    test_unbalanced_t_string_is_not_markup,
    env(),
    r#"
from tdom import html
def f(n: int):
    t"SELECT * FROM t WHERE x <a AND {n}> 3"
    t'<div><a hreff="x"></div>'
    t'<ul><li hreff="x">a</ul>'
    t'<a hreff="x">'
"#,
);

testcase!(
    test_balanced_t_string_is_markup,
    env(),
    r#"
from tdom import html
def Comp(children: object) -> str: ...
def f(n: int):
    t'<div><a hreff="x">a</a><img src="a" alt="" /><br></div>'  # E: Unknown attribute `hreff`
    t'<{Comp}><a hreff="x">a</a></{Comp}>'  # E: Unknown attribute `hreff`
    t'<p/><a hreff="x">a</a>'  # E: Unknown attribute `hreff`
    t'<script>if (a < b) {{}}</script><a hreff="x">a</a>'  # E: Unknown attribute `hreff`
"#,
);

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
html(t'<input type="text&amp;">')  # E: Argument `str` is not assignable to parameter `type`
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

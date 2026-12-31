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

use pyrefly_config::base::TdomCheck;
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
import builtins
from collections.abc import Mapping, Sequence
from typing import Literal, Required, TypedDict, Unpack

type ClassValue = str | Sequence[str | None] | Mapping[str, builtins.object] | None

_Globals = TypedDict("_Globals", {
    "class": ClassValue,
    "style": str | Mapping[str, builtins.object] | None,
    "data": Mapping[str, builtins.object] | None,
    "aria": Mapping[str, builtins.object] | None,
    "id": str | None,
    "title": str | None,
    "aria-label": str | None,
    "aria-checked": Literal["true", "false", "mixed"] | None,
    "aria-pressed": Literal["true", "false", "mixed"] | None,
    "role": Literal[
        "alert", "button", "checkbox", "dialog", "doc-pagebreak", "generic", "link",
        "presentation", "switch", "tab"
    ] | None,
}, total=False)
class GlobalAttrs(_Globals, total=False): ...

_AOwn = TypedDict("_AOwn", {
    "href": str | None,
    "target": Literal["_blank", "_self", "_parent", "_top"] | str | None,
    "download": Literal[True, "", "download"] | Literal[False] | None,
    "rel": Literal[
        "author", "bookmark", "external", "help", "license", "next", "nofollow",
        "noopener", "noreferrer", "opener", "prev", "tag"
    ] | None,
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

_ObjectOwn = TypedDict("_ObjectOwn", {
    "type": str | None,
    "name": str | None,
}, total=False)
class ObjectAttrs(GlobalAttrs, _ObjectOwn, total=False): ...

def object(**attrs: Unpack[ObjectAttrs]) -> None: ...
def a(**attrs: Unpack[AAttrs]) -> None: ...
def img(**attrs: Unpack[ImgAttrs]) -> None: ...
def div(**attrs: Unpack[GlobalAttrs]) -> None: ...
# An element function returns the ARIA states the element provides natively.
def input(**attrs: Unpack[InputAttrs]) -> Literal["aria-checked"]: ...
def del_(**attrs: Unpack[GlobalAttrs]) -> None: ...

# The ARIA attributes each role supports and requires; the values are checked above.
_RoleGlobal = TypedDict("_RoleGlobal", {"aria-label": builtins.object}, total=False)
_RoleCheckboxOwn = TypedDict("_RoleCheckboxOwn", {"aria-checked": Required[builtins.object]}, total=False)
class _RoleCheckbox(_RoleGlobal, _RoleCheckboxOwn, total=False): ...
_RoleButtonOwn = TypedDict("_RoleButtonOwn", {"aria-pressed": builtins.object}, total=False)
class _RoleButton(_RoleGlobal, _RoleButtonOwn, total=False): ...
_RoleGeneric = TypedDict("_RoleGeneric", {}, total=False)
def role_checkbox(**attrs: Unpack[_RoleCheckbox]) -> None: ...
def role_button(**attrs: Unpack[_RoleButton]) -> None: ...
def role_generic(**attrs: Unpack[_RoleGeneric]) -> None: ...
def role_switch(**attrs: Unpack[_RoleCheckbox]) -> None: ...
_RoleDocPagebreak = TypedDict("_RoleDocPagebreak", {"aria-label": Required[builtins.object]}, total=False)
def role_doc_pagebreak(**attrs: Unpack[_RoleDocPagebreak]) -> None: ...
"#,
    );
    env
}

/// `env()` plus a `section` whose overloads key the required and prohibited ARIA
/// attributes on `role`, the shape a schema would use to check role rules.
fn env_roles() -> TestEnv {
    let mut env = env();
    env.add(
        "tdom.intrinsics",
        r#"
from typing import Literal, Required, TypedDict, Unpack, overload

_Common = TypedDict("_Common", {"id": str | None}, total=False)
_Named = TypedDict("_Named", {"aria-label": str | None}, total=False)
_Checkbox = TypedDict("_Checkbox", {
    "role": Required[Literal["checkbox", "switch"]],
    "aria-checked": Required[Literal["true", "false", "mixed"]],
}, total=False)
_Presentational = TypedDict("_Presentational", {
    "role": Required[Literal["presentation", "none"]],
}, total=False)
_Other = TypedDict("_Other", {"role": Literal["button", "region"] | None}, total=False)
class RoleCheckbox(_Common, _Named, _Checkbox, total=False): ...
class RolePresentational(_Common, _Presentational, total=False): ...
class RoleOther(_Common, _Named, _Other, total=False): ...

@overload
def section(**attrs: Unpack[RoleCheckbox]) -> None: ...
@overload
def section(**attrs: Unpack[RolePresentational]) -> None: ...
@overload
def section(**attrs: Unpack[RoleOther]) -> None: ...
def section(**attrs: object) -> None: ...
"#,
    );
    env
}

/// `env()` with `tdom.intrinsics` re-exporting its functions from a private module,
/// and one function shared by two tags.
fn env_reexported() -> TestEnv {
    let mut env = env();
    env.add(
        "tdom._gen",
        r#"
from typing import Required, TypedDict, Unpack
_Img = TypedDict("_Img", {"src": Required[str], "alt": Required[str]}, total=False)
_Global = TypedDict("_Global", {"id": str | None}, total=False)
def img(**attrs: Unpack[_Img]) -> None: ...
def _global(**attrs: Unpack[_Global]) -> None: ...
"#,
    );
    env.add(
        "tdom.intrinsics",
        r#"
from tdom._gen import img as img, _global
div = _global
span = _global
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

testcase!(
    test_intrinsic_repeated_attr,
    env(),
    r#"
from tdom import html
extra = "wide"
html(t'<div class="card" class={extra}></div>')
"#,
);

testcase!(
    test_intrinsic_literal_spread_checked_mapping_spread_opaque,
    env(),
    r#"
from tdom import html
attrs = {"href": 1}
html(t'<a {attrs}>x</a>')  # E: Argument `int` is not assignable to parameter `href`
def f(mapping: dict[str, int]):
    html(t'<a {mapping}>x</a><a {missing}>y</a>')  # E: Could not find name `missing`
"#,
);

testcase!(
    test_required_attribute_missing,
    env(),
    r#"
from tdom import html
def f(url: str):
    html(t'<img src={url}>')  # E: Missing argument `alt` in `<img>`
    html(t'<img src={url} alt>')
    html(t'<img src={url} alt="A cat">')
"#,
);

testcase!(
    test_spread_may_supply_required_attributes,
    env(),
    r#"
from tdom import html
def f(attrs: dict[str, str], none: None):
    html(t'<img {attrs}>')
    html(t'<img src="a.png" {none}>')  # E: Missing argument `alt` in `<img>`
"#,
);

testcase!(
    test_spread_must_be_a_mapping,
    env(),
    r#"
from tdom import html
def f(n: int):
    html(t'<img src="a.png" alt="" {n}>')  # E: Expected argument after ** to be a mapping, got: int in `<img>`
"#,
);

testcase!(
    test_repeated_attribute_does_not_lose_required_attributes,
    env(),
    r#"
from tdom import html
html(t'<img src="a.png" alt="" class="x" class="y">')
"#,
);

testcase!(
    test_error_names_the_tag,
    env(),
    r#"
from tdom import html
html(t'<a href={1}></a>')  # E: Argument `Literal[1]` is not assignable to parameter `href` with type `str | None` in `<a>`
"#,
);

testcase!(
    test_typed_dict_spread_unknown_keys_reported,
    env(),
    r#"
from typing import TypedDict
from tdom import html
class Link(TypedDict):
    href: str
    hreff: str
def f(link: Link):
    html(t'<a {link}>x</a>')  # E: Unknown attribute `hreff` on `<a>`
    attrs = {"href": "/x", "hreff": "/y"}
    html(t'<a {attrs}>x</a>')  # E: Unknown attribute `hreff` on `<a>`
"#,
);

testcase!(
    test_non_literal_role_with_literal_attr_shared_range,
    env(),
    r#"
from tdom import html
html(t'<a rel="author" role="button &amp;">x\ty</a>')  # E: Argument `str` is not assignable to parameter `role`
"#,
);

testcase!(
    test_typed_dict_spread_is_checked,
    env(),
    r#"
from typing import TypedDict
from tdom import html
class Link(TypedDict):
    href: int
class Image(TypedDict):
    src: str
    alt: str
def f(link: Link, image: Image):
    html(t'<a {link}>x</a>')  # E: `int` is not assignable to parameter `href`
    html(t'<img {image}>')
"#,
);

testcase!(
    test_bad_keyword_among_many_is_reported_without_the_list,
    env(),
    r#"
from tdom import html
html(t'<div role="buton">x</div>')  # E: `buton` is not a valid `role` on `<div>`
html(t'<input type="emial" />')  # E: `Literal['emial']` is not assignable to parameter `type` with type `Literal['checkbox', 'email', 'number', 'text'] | None`
"#,
);

testcase!(
    test_overloaded_schema_unknown_attribute,
    env_roles(),
    r#"
from tdom import html
html(t'<section hreff="x"></section>')  # E: Unknown attribute `hreff` on `<section>`
"#,
);

testcase!(
    test_repeated_attribute_before_required_ones,
    env(),
    r#"
from tdom import html
html(t'<img class="a" class="b" src="x" alt="">')
html(t'<a href="/x" href={1}>x</a>')  # E: Argument `Literal[1]` is not assignable to parameter `href`
"#,
);

testcase!(
    test_named_attribute_overrides_spread_key,
    env()
        .enable_potential_bad_keyword_argument_error()
        .enable_open_unpacking_error(),
    r#"
from typing import TypedDict
from tdom import html
class Link(TypedDict, total=False):
    href: str
    title: str
class Closed(TypedDict, closed=True):
    href: str
def f(link: Link, closed: Closed):
    html(t'<a {link} href="/y">x</a>')
    html(t'<a {closed} href="/y">x</a>')
    html(t'<a {link}>x</a>')
"#,
);

testcase!(
    test_underscore_names_are_not_checked,
    env(),
    r#"
from tdom import html
html(t'<div _="on click toggle .open">x</div>')
html(t'<div _x="1">x</div>')
"#,
);

testcase!(
    test_enumerated_values_ignore_case,
    env(),
    r#"
from tdom import html
html(t'<input type="TEXT">')
html(t'<a target="_BLANK">x</a>')
html(t'<input type="EMIAL">')  # E: Argument `Literal['emial']` is not assignable to parameter `type`
"#,
);

testcase!(
    test_error_names_the_tag_when_schema_is_reexported,
    env_reexported(),
    r#"
from tdom import html
html(t'<img src="a">')  # E: Missing argument `alt` in `<img>`
html(t'<span id={1}>x</span>')  # E: Argument `Literal[1]` is not assignable to parameter `id` with type `str | None` in `<span>`
"#,
);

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

testcase!(
    test_role_requires_its_states,
    env(),
    r#"
from tdom import html
html(t'<div role="checkbox" aria-checked="true">x</div>')
html(t'<div role="checkbox">x</div>')  # E: Missing argument `aria-checked` in role `checkbox`
html(t'<div role="CheckBox">x</div>')  # E: Missing argument `aria-checked` in role `checkbox`
"#,
);

testcase!(
    test_role_state_provided_natively,
    env(),
    r#"
from tdom import html
html(t'<input type="checkbox" role="switch" />')
html(t'<input type="checkbox" role="button" aria-pressed="true" />')
html(t'<div role="switch">x</div>')  # E: Missing argument `aria-checked` in role `switch`
"#,
);

testcase!(
    test_role_rejects_unsupported_and_prohibited_states,
    env(),
    r#"
from tdom import html
html(t'<div role="button" aria-pressed="true" aria-label="Bold">B</div>')
html(t'<div role="checkbox" aria-checked="true" aria-pressed="true">x</div>')  # E: Attribute `aria-pressed` is not supported by role `checkbox`
html(t'<div role="generic" aria-label="x">x</div>')  # E: Attribute `aria-label` is not supported by role `generic`
"#,
);

testcase!(
    test_role_with_spread_or_aria_mapping_may_hold_required_states,
    env(),
    r#"
from tdom import html
def f(attrs: dict[str, str], on: bool):
    html(t'<div role="checkbox" {attrs}>x</div>')
    html(t'<div role="checkbox" aria={ {"checked": on} }>x</div>')
"#,
);

testcase!(
    test_role_not_written_as_text_or_without_function_is_not_checked,
    env(),
    r#"
from typing import Literal
from tdom import html
def f(role: Literal["checkbox"]):
    html(t'<div role={role}>x</div>')
    html(t'<div role="presentation" aria-label="x">x</div>')
    html(t'<div role="buton">x</div>')  # E: `buton` is not a valid `role` on `<div>`
"#,
);

testcase!(
    test_role_checks_unknown_aria_names_once,
    env(),
    r#"
from tdom import html
html(t'<div role="checkbox" aria-checked="true" aria-chekced="x">x</div>')  # E: Unknown attribute `aria-chekced` on `<div>`
"#,
);

testcase!(
    test_overloaded_schema_role_rules,
    env_roles(),
    r#"
from tdom import html
html(t'<section role="checkbox" aria-checked="true" id="x"></section>')
html(t'<section role="region" aria-label="Main"></section>')
html(t'<section></section>')
html(t'<section role="checkbox"></section>')  # E: Missing argument `aria-checked` in `<section>`
html(t'<section role="presentation" aria-label="x"></section>')  # E: Unexpected keyword argument `aria-label` in `<section>`
html(t'<section role="checkbox" aria-checked={1}></section>')  # E: is not assignable to parameter `aria-checked`
"#,
);

testcase!(
    test_role_fallback_list_across_overloads,
    env_roles(),
    r#"
from tdom import html
html(t'<section role="checkbox region" aria-checked="true"></section>')
"#,
);

testcase!(
    test_role_fallback_list_with_repeated_role,
    env(),
    r#"
from tdom import html
html(t'<div role="switch checkbox" role="bogustoken" aria-checked="true">x</div>')  # E: `bogustoken` is not a valid `role` on `<div>`
html(t'<div role="switch checkbox" role={3} aria-checked="true">x</div>')  # E: not assignable to parameter `role`
html(t'<div role={3} role="switch checkbox" aria-checked="true">x</div>')  # E: not assignable to parameter `role`
html(t'<div role="switch" role="switch checkbox" aria-checked="true">x</div>')
"#,
);

testcase!(
    test_role_fallback_list_freeform_schema_role,
    {
        let mut env = env();
        env.add(
            "tdom.intrinsics",
            r#"
from typing import Required, TypedDict, Unpack
_A = TypedDict("_A", {"role": str | None, "aria-checked": str | None}, total=False)
def div(**attrs: Unpack[_A]) -> None: ...
_R = TypedDict("_R", {"aria-checked": Required[object]}, total=False)
def role_switch(**attrs: Unpack[_R]) -> None: ...
"#,
        );
        env
    },
    r#"
from tdom import html
html(t'<div role="switch checkbox" aria-checked="true">x</div>')
html(t'<div role="switch checkbox">x</div>')  # E: Missing argument `aria-checked` in role `switch`
"#,
);

testcase!(
    test_role_fallback_list_mixed_freeform_overloads,
    {
        let mut env = env();
        env.add(
            "tdom.intrinsics",
            r#"
from typing import Literal, Required, TypedDict, Unpack, overload
_O1 = TypedDict("_O1", {"role": Literal["switch"]}, total=False)
_O2 = TypedDict("_O2", {"role": str | None, "aria-checked": str | None}, total=False)
@overload
def div(**attrs: Unpack[_O1]) -> None: ...
@overload
def div(**attrs: Unpack[_O2]) -> None: ...
def div(**attrs: object) -> None: ...
_R = TypedDict("_R", {"aria-checked": Required[object]}, total=False)
def role_switch(**attrs: Unpack[_R]) -> None: ...
"#,
        );
        env
    },
    r#"
from tdom import html
html(t'<div role="switch checkbox" aria-checked="true">x</div>')
html(t'<div role="switch checkbox">x</div>')  # E: Missing argument `aria-checked` in role `switch`
"#,
);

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

// A literal with an escape gives every byte the literal's range. One text attribute in
// such a literal is still named, because no other attribute shares its range.
testcase!(
    test_intrinsic_escaped_literal_shortens_the_only_text_attribute,
    env(),
    r#"
from tdom import html
html(t'<a rel="nope">x\ty</a>')  # E: `nope` is not a valid `rel` on `<a>`
"#,
);

// Two text attributes in that literal share a range, so neither may be named: the
// repeated `rel` must not be reported as the value of the one that follows it.
testcase!(
    test_intrinsic_escaped_literal_leaves_a_shared_range_alone,
    env(),
    r#"
from tdom import html
html(t'<a rel="nope" rel="author">x\ty</a>')  # E: not assignable to parameter `rel`
"#,
);

/// `env()` with a schema at another module name and `tdom-intrinsics` naming it.
/// The alternate schema gives `href` the type `int | None`.
fn env_alt_intrinsics() -> TestEnv {
    let mut env = env().with_tdom_intrinsics("tdom_svcs.intrinsics");
    env.add(
        "tdom_svcs.intrinsics",
        r#"
from typing import TypedDict, Unpack
_A = TypedDict("_A", {"href": int | None}, total=False)
def a(**attrs: Unpack[_A]) -> None: ...
"#,
    );
    env
}

testcase!(
    test_tdom_intrinsics_setting_names_the_schema_module,
    env_alt_intrinsics(),
    r#"
from tdom import html
html(t'<a href="x">x</a>')  # E: not assignable to parameter `href`
html(t'<a hreff="x">x</a>')  # E: Unknown attribute `hreff`
"#,
);

testcase!(
    test_tdom_check_markup_mode_checks_elements_without_an_import,
    env().with_tdom_check(TdomCheck::Markup),
    r#"
t'<a hreff="x">a</a>'  # E: Unknown attribute `hreff`
t'<a hreff="x">a'
t'plain text, no tags'
"#,
);

testcase!(
    test_markup_mode_skips_prose_before_first_tag,
    env().with_tdom_check(TdomCheck::Markup),
    r#"
def f(n: int):
    t"expected <img {n}> got"
    t'3 < 5 and <a hreff="x">link</a>'
    t'<a hreff="x">really markup</a>'  # E: Unknown attribute `hreff`
    t'  <a hreff="y">also markup</a>'  # E: Unknown attribute `hreff`
    t'<!-- comment --><a hreff="z">after comment</a>'  # E: Unknown attribute `hreff`
"#,
);

testcase!(
    test_role_fallback_list_checks_primary_role,
    env(),
    r#"
from tdom import html
html(t'<div role="switch checkbox" aria-checked="true">x</div>')
html(t'<div role="button checkbox">x</div>')
html(t'<div role="checkbox button">x</div>')  # E: Missing argument `aria-checked` in role `checkbox`
html(t'<div role="switch checkbox">x</div>')  # E: Missing argument `aria-checked` in role `switch`
"#,
);

testcase!(
    test_role_fallback_list_rejects_unknown_token,
    env(),
    r#"
from tdom import html
html(t'<div role="switch bogustoken" aria-checked="true">x</div>')  # E: `bogustoken` is not a valid `role` on `<div>`
"#,
);

testcase!(
    test_intrinsic_object_data_uses_special_mapping,
    env(),
    r#"
from tdom import html
def f(m: dict[str, object]):
    html(t'<object data={m}></object>')
    html(t'<object data={3}></object>')  # E: not assignable to parameter `data`
"#,
);

testcase!(
    test_overloaded_schema_valid_spread_not_retried_into_error,
    env_roles(),
    r#"
from typing import Literal, Never, TypedDict
from tdom import html
SpreadDefault = TypedDict("SpreadDefault", {
    "role": Literal["checkbox"],
    "aria-checked": Literal["true"],
})
SpreadClosed = TypedDict("SpreadClosed", {
    "role": Literal["checkbox"],
    "aria-checked": Literal["true"],
}, closed=True)
SpreadNever = TypedDict("SpreadNever", {
    "role": Literal["checkbox"],
    "aria-checked": Literal["true"],
}, extra_items=Never)
def f(a: SpreadDefault, b: SpreadClosed, c: SpreadNever):
    html(t'<section {a}></section>')
    html(t'<section {b}></section>')
    html(t'<section {c}></section>')
"#,
);

testcase!(
    test_overloaded_schema_closed_spread_matches_named_parity,
    env_roles(),
    r#"
from typing import Literal, TypedDict
from tdom import html
SpreadLabel = TypedDict("SpreadLabel", {
    "role": Literal["presentation"],
    "aria-label": str,
}, closed=True)
SpreadChecked = TypedDict("SpreadChecked", {
    "role": Literal["checkbox"],
    "aria-checked": int,
}, closed=True)
SpreadWrongRole = TypedDict("SpreadWrongRole", {
    "role": Literal["button"],
    "aria-checked": Literal["true"],
}, closed=True)
def f(a: SpreadLabel, b: SpreadChecked, c: SpreadWrongRole):
    html(t'<section {a}></section>')  # E: Unexpected keyword argument `aria-label` in `<section>`
    html(t'<section {b}></section>')  # E: is not assignable to parameter `aria-checked`
    html(t'<section {c}></section>')  # E: Argument `Literal['button']` is not assignable to parameter `role`
"#,
);

testcase!(
    test_typed_dict_spread_generic_and_inherited_extra_items,
    env(),
    r#"
from typing import Never, TypedDict
from tdom import html
class Link[T](TypedDict, extra_items=T):
    href: str
    hreff: str
class ClosedSub(Link[Never]):
    pass
def f(a: Link[Never], b: Link[str], c: ClosedSub):
    html(t'<a {a}>x</a>')  # E: Unknown attribute `hreff` on `<a>`
    html(t'<a {b}>x</a>')
    html(t'<a {c}>x</a>')  # E: Unknown attribute `hreff` on `<a>`
"#,
);

testcase!(
    test_typed_dict_union_spread_unknown_keys,
    env(),
    r#"
from typing import TypedDict
from tdom import html
class Link(TypedDict, closed=True):
    href: str
    hreff: str
class Other(TypedDict, closed=True):
    href: str
    hreff: str
class NoTypo(TypedDict, closed=True):
    href: str
class OpenExtra(TypedDict, extra_items=str):
    href: str
def f(a: Link | Other, b: Link | NoTypo, c: Link | OpenExtra):
    html(t'<a {a}>x</a>')  # E: Unknown attribute `hreff` on `<a>`
    html(t'<a {b}>x</a>')  # E: Unknown attribute `hreff` on `<a>`
    html(t'<a {c}>x</a>')
"#,
);

testcase!(
    test_overloaded_schema_named_expr_checked_once_on_failure,
    env_roles(),
    r#"
from tdom import html
def f(r: str, missing_expr):
    html(t'<section role={r} aria-checked="true"></section>')  # E: `str` is not assignable to parameter `role`
    html(t'<section role={missing}></section>')  # E: Could not find name `missing`
"#,
);

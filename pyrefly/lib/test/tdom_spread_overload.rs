/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Spread and overloaded-schema tests for plain HTML elements in tdom t-strings.

use crate::test::tdom_intrinsics::env;
use crate::test::tdom_intrinsics::env_roles;
use crate::testcase;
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
    test_overloaded_schema_unknown_attribute,
    env_roles(),
    r#"
from tdom import html
html(t'<section hreff="x"></section>')  # E: Unknown attribute `hreff` on `<section>`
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

testcase!(
    test_overloaded_schema_keeps_attribute_expr_diagnostics,
    env_roles(),
    r#"
from typing import overload
from tdom import html
@overload
def value(x: int) -> str: ...
@overload
def value(x: bytes) -> str: ...
def value(x: object) -> str: ...
html(t'<section id={value(1.0)}></section>')  # E: No matching overload found for function `value`
html(t'<section role="checkbox" id={value(1.0)}></section>')  # E: No matching overload found for function `value` # E: Missing argument `aria-checked`
"#,
);

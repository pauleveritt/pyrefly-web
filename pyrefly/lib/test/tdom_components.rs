/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Type-check the tdom HTML-component calling syntax embedded in a Python 3.14
//! t-string as if it were an ordinary keyword call.
//!
//! `t'<{Heading} name={x}>kids</{Heading}>'` is treated as `Heading(name=x, children=...)`.
//! By default, checking applies in modules that import tdom. The `tdom-imports`
//! and `tdom-check` settings configure activation.

use pyrefly_config::base::TdomCheck;
use pyrefly_python::sys_info::PythonVersion;
use ruff_text_size::Ranged;
use ruff_text_size::TextSize;

use crate::state::lsp::ReferenceOptions;
use crate::state::require::Require;
use crate::test::util::TestEnv;
use crate::test::util::mk_multi_file_state_with_env;
use crate::testcase;

/// A 3.14 environment with a minimal `tdom` stub to import.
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
    env
}

// --- Core: attribute values are checked as keyword arguments -----------------

testcase!(
    test_tdom_component_kwarg_type_mismatch,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Heading(*, name: str) -> Template: ...
html(t'<{Heading} name={123}>hello</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

testcase!(
    test_tdom_component_good_call,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Heading(*, name: str) -> Template: ...
name = "world"
html(t'<{Heading} name={name}>hello</{Heading}>')
"#,
);

testcase!(
    test_tdom_component_multiple_attrs,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, title: str, count: int) -> Template: ...
html(t'<{Card} title={"hi"} count={"oops"}>x</{Card}>')  # E: not assignable to parameter `count`
"#,
);

testcase!(
    test_tdom_self_closing,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Spacer(*, size: int) -> Template: ...
html(t'<{Spacer} size={"big"} />')  # E: not assignable to parameter `size`
"#,
);

// --- Missing / unknown attributes reuse the call machinery -------------------

testcase!(
    test_tdom_missing_required_attr,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Heading(*, name: str) -> Template: ...
html(t'<{Heading}>hello</{Heading}>')  # E: Missing argument `name`
"#,
);

testcase!(
    test_tdom_unknown_attr,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Heading(*, name: str) -> Template: ...
html(t'<{Heading} name={"a"} title={"b"}>x</{Heading}>')  # E: Unexpected keyword argument `title`
"#,
);

// tdom converts kebab-case attribute names to snake_case parameters.
testcase!(
    test_tdom_kebab_to_snake_attr,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Box(*, data_id: int) -> Template: ...
html(t'<{Box} data-id={"oops"} />')  # E: not assignable to parameter `data_id`
"#,
);

// --- Error spans map back to the offending interpolation, not the t-string ---

testcase!(
    test_tdom_error_span_points_at_interpolation,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Heading(*, name: str) -> Template: ...
x = t'''<{Heading}
  name={123}>hi</{Heading}>'''  # E: not assignable to parameter `name`
"#,
);

// --- Dataclass components are checked as constructor calls --------------------

testcase!(
    test_tdom_dataclass_component,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
from dataclasses import dataclass
@dataclass
class Heading:
    name: str
html(t'<{Heading} name={123}>x</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

// --- Literal-string attributes and bare (boolean) flags ----------------------

testcase!(
    test_tdom_literal_string_attr_ok,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Button(*, kind: str) -> Template: ...
html(t'<{Button} kind="primary">x</{Button}>')
"#,
);

testcase!(
    test_tdom_literal_string_attr_type_error,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Spacer(*, size: int) -> Template: ...
html(t'<{Spacer} size="big"/>')  # E: not assignable to parameter `size`
"#,
);

testcase!(
    test_tdom_bare_flag_attr,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Toggle(*, disabled: bool) -> Template: ...
html(t'<{Toggle} disabled>x</{Toggle}>')
"#,
);

testcase!(
    test_tdom_mixed_literal_and_hole_attrs,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, title: str, count: int) -> Template: ...
html(t'<{Card} title="hi" count={"oops"}>x</{Card}>')  # E: not assignable to parameter `count`
"#,
);

// --- Subcomponent tree: siblings and nesting are all type-checked ------------

testcase!(
    test_tdom_sibling_components_both_checked,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def A(*, x: int) -> Template: ...
def B(*, y: str) -> Template: ...
html(t'<{A} x={1} /><{B} y={2} />')  # E: not assignable to parameter `y`
"#,
);

testcase!(
    test_tdom_nested_component_checked,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Outer() -> Template: ...
def Inner(*, val: int) -> Template: ...
html(t'<{Outer}><{Inner} val={"bad"} /></{Outer}>')  # E: not assignable to parameter `val`
"#,
);

testcase!(
    test_tdom_component_inside_plain_element,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Heading(*, name: str) -> Template: ...
html(t'<div><{Heading} name={123} /></div>')  # E: not assignable to parameter `name`
"#,
);

testcase!(
    test_tdom_both_siblings_can_error,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def A(*, x: int) -> Template: ...
def B(*, y: str) -> Template: ...
html(t'<{A} x={"no"} /><{B} y={9} />')  # E: not assignable to parameter `x`  # E: not assignable to parameter `y`
"#,
);

// Interpolations in child/text position are still type-checked (inferred once).
testcase!(
    test_tdom_child_interpolation_checked,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Box() -> Template: ...
html(t'<{Box}>{undefined_name}</{Box}>')  # E: Could not find name `undefined_name`
"#,
);

// A plain-element attribute interpolation is still inferred (not dropped).
testcase!(
    test_tdom_plain_element_attr_interpolation_checked,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Box() -> Template: ...
html(t'<{Box}><div title={undefined_name}></div></{Box}>')  # E: Could not find name `undefined_name`
"#,
);

// --- Children: passed when the component declares a `children` parameter ------

// tdom passes the tag's content as `children` to a component that declares a
// `children` parameter, including for a self-closing tag (an empty `Template`).
testcase!(
    test_tdom_required_children_satisfied,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, title: str, children: Template) -> Template: ...
html(t'<{Card} title="hi">content</{Card}>')
html(t'<{Card} title="hi"/>')
"#,
);

// A dataclass component's `children` comes from its constructor signature.
testcase!(
    test_tdom_dataclass_required_children_satisfied,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
from dataclasses import dataclass
@dataclass
class Panel:
    title: str
    children: Template
html(t'<{Panel} title="hi">content</{Panel}>')
"#,
);

// tdom does not pass `children` to a component without a `children` parameter.
testcase!(
    test_tdom_no_children_param_not_injected,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Plain() -> Template: ...
html(t'<{Plain}>some text</{Plain}>')
"#,
);

// A component that takes `**kwargs` accepts content without error.
testcase!(
    test_tdom_kwargs_absorbs_children,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Box(**kwargs: object) -> Template: ...
html(t'<{Box}>content</{Box}>')
"#,
);

// Passing `children` does not hide an attribute error on the same call.
testcase!(
    test_tdom_children_injection_preserves_attr_checks,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Heading(*, name: str, children: Template) -> Template: ...
html(t'<{Heading} name={123}>x</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

// An optional `children` parameter is also accepted.
testcase!(
    test_tdom_optional_children_ok,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, title: str, children: Template | None = None) -> Template: ...
html(t'<{Card} title="hi">content</{Card}>')
"#,
);

// --- A `<` in text that does not start a tag --------------------------------

// Per HTML, `<` starts a tag only when it is immediately followed by `/`, `!`, an
// ASCII letter, or a hole. Otherwise it is text, and later components are found.
testcase!(
    test_tdom_lt_in_text_does_not_hide_sibling,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def A() -> Template: ...
def B(*, val: int) -> Template: ...
html(t'<{A}>x < y <{B} val={"bad"} /></{A}>')  # E: not assignable to parameter `val`
"#,
);

// --- Non-component t-strings keep their normal Template typing ----------------

testcase!(
    test_plain_html_tstring_is_template,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
x = 1
y = t'<div>{x}</div>'
def f(t: Template) -> None: ...
f(y)  # ok: still a Template
"#,
);

testcase!(
    test_non_html_tstring_is_template,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
x = 1
y = t'hello {x}'
def f(t: Template) -> None: ...
f(y)  # ok: still a Template
"#,
);

// --- Checking is gated on the module importing tdom ---------------------------

testcase!(
    test_tdom_not_checked_without_tdom_import,
    TestEnv::new_with_version(PythonVersion::new(3, 14, 0)),
    r#"
from string.templatelib import Template
def Heading(*, name: str) -> Template: ...
t'<{Heading} name={123}>hello</{Heading}>'
"#,
);

testcase!(
    test_tdom_checked_with_module_import,
    env(),
    r#"
from string.templatelib import Template
import tdom
def Heading(*, name: str) -> Template: ...
tdom.html(t'<{Heading} name={123}>hello</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

testcase!(
    test_tdom_imports_setting_triggers_on_a_wrapper_module,
    {
        let mut env = env().with_tdom_imports(&["tdom", "tdom_svcs"]);
        env.add("tdom_svcs", "from tdom import html as html\n");
        env
    },
    r#"
from string.templatelib import Template
import tdom_svcs
def Heading(*, name: str) -> Template: ...
tdom_svcs.html(t'<{Heading} name={123}>hello</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

testcase!(
    test_tdom_imports_setting_triggers_on_a_dotted_module,
    {
        let mut env = env().with_tdom_imports(&["acme.tdom"]);
        env.add("acme.tdom", "from tdom import html as html\n");
        env
    },
    r#"
from string.templatelib import Template
import acme.tdom
def Heading(*, name: str) -> Template: ...
acme.tdom.html(t'<{Heading} name={123}>hello</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

testcase!(
    test_tdom_imports_setting_triggers_on_a_dotted_submodule,
    {
        let mut env = env().with_tdom_imports(&["acme.tdom"]);
        env.add("acme.tdom.helpers", "from tdom import html as html\n");
        env
    },
    r#"
from string.templatelib import Template
import acme.tdom.helpers
def Heading(*, name: str) -> Template: ...
acme.tdom.helpers.html(t'<{Heading} name={123}>hello</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

testcase!(
    test_tdom_imports_setting_triggers_on_from_import_of_dotted_module,
    {
        let mut env = env().with_tdom_imports(&["acme.tdom"]);
        env.add("acme", "");
        env.add("acme.tdom", "from tdom import html as html\n");
        env
    },
    r#"
from string.templatelib import Template
from acme import tdom
def Heading(*, name: str) -> Template: ...
tdom.html(t'<{Heading} name={123}>hello</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

testcase!(
    test_tdom_imports_setting_replaces_the_default,
    env().with_tdom_imports(&["tdom_svcs"]),
    r#"
from string.templatelib import Template
import tdom
def Heading(*, name: str) -> Template: ...
tdom.html(t'<{Heading} name={123}>hello</{Heading}>')
"#,
);

testcase!(
    test_tdom_check_markup_mode_checks_components_without_an_import,
    env().with_tdom_check(TdomCheck::Markup),
    r#"
from string.templatelib import Template
def Heading(*, name: str) -> Template: ...
t'<{Heading} name={123}>hello</{Heading}>'  # E: not assignable to parameter `name`
t'<{Heading} name={123}>hello'
"#,
);

testcase!(
    test_tdom_checked_with_nested_import,
    env(),
    r#"
from string.templatelib import Template
def Heading(*, name: str) -> Template: ...
def page() -> None:
    from tdom import html
    html(t'<{Heading} name={123}>hello</{Heading}>')  # E: not assignable to parameter `name`
"#,
);

// --- Values tdom computes before the call ------------------------------------------

testcase!(
    test_tdom_spread_attrs,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def G(*, name: str) -> Template: ...
attrs = {"name": "x"}
html(t"<{G} {attrs} />")
"#,
);

// As in HTML, an unquoted value runs until whitespace or `>`, so in `a={n}/>` the
// value is `{n}/`. tdom rejects this tag as unclosed; the `str` error is reported instead.
testcase!(
    test_tdom_hole_then_slash_is_str,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def N(*, a: int) -> Template: ...
n = 5
html(t"<{N} a={n}/>")  # E: Argument `str` is not assignable to parameter `a`
"#,
);

testcase!(
    test_tdom_spread_then_attr_checked,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def B(*, b: int, **kwargs: int) -> Template: ...
attrs: dict[str, int] = {"x": 1}
html(t"<{B} {attrs} b={'bad'} />")  # E: not assignable to parameter `b`
"#,
);

// tdom passes nothing for a spread whose value is `None`.
testcase!(
    test_tdom_spread_none_ok,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def K(**kwargs: str) -> Template: ...
def f(maybe: dict[str, str] | None) -> None:
    html(t"<{K} {maybe} />")
    html(t"<{K} {None} />")
"#,
);

testcase!(
    test_tdom_templated_value_holes_inferred,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def A(*, a: str) -> Template: ...
html(t"<{A} a='x {undefined_name}' />")  # E: Could not find name `undefined_name`
"#,
);

testcase!(
    test_tdom_templated_attr_value,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Two(*, a: str, b: int) -> Template: ...
n = 5
html(t"<{Two} a='x {n}' b={1} />")
"#,
);

testcase!(
    test_tdom_quoted_single_hole_value,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def N(*, a: int) -> Template: ...
n = 5
html(t'<{N} a="{n}" />')
html(t'<{N} a="{"bad"}" />')  # E: Argument `Literal['bad']` is not assignable to parameter `a`
"#,
);

// An unquoted value ends only at whitespace or `>`, as in HTML.
testcase!(
    test_tdom_unquoted_value_with_slash,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Two(*, a: str, b: int) -> Template: ...
html(t"<{Two} a=/x/y b={1}></{Two}>")
"#,
);

testcase!(
    test_tdom_non_ascii_literal_value,
    env(),
    r#"
from typing import Literal
from string.templatelib import Template
from tdom import html
def K(*, kind: Literal["café"]) -> Template: ...
html(t"<{K} kind='café' />")
"#,
);

// tdom lowercases attribute names before matching parameters.
testcase!(
    test_tdom_uppercase_attr_name,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def U(*, username: str) -> Template: ...
html(t"<{U} userName='ada' />")
"#,
);

testcase!(
    test_tdom_conversion_and_format_spec,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def G(*, name: str) -> Template: ...
def I(*, n: int) -> Template: ...
html(t"<{G} name={1!r} />")
html(t"<{G} name={3.14:.2f} />")
html(t"<{I} n={1!r} />")  # E: Argument `str` is not assignable to parameter `n`
"#,
);

// tdom calls a value with the `callback` format spec and passes what it returns.
testcase!(
    test_tdom_callback_format_spec,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def R(*, count: int) -> Template: ...
def three() -> int: ...
def word() -> str: ...
html(t"<{R} count={three:callback} />")
html(t"<{R} count='{three:callback}' />")
html(t"<{R} count={word:callback} />")  # E: Argument `str` is not assignable to parameter `count`
html(t"<{R} count={5:callback} />")  # E: Expected a callable
"#,
);

// tdom applies `callback` before a spread or a special attribute uses the value.
testcase!(
    test_tdom_callback_spread_and_special_attrs,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def C(*, x: str = "", style: str = "", data_k: str = "") -> Template: ...
def get_attrs() -> dict[str, str]: ...
def get_style() -> dict[str, str]: ...
def get_data() -> dict[str, str]: ...
html(t"<{C} {get_attrs:callback} />")
html(t"<{C} style={get_style:callback} />")
html(t"<{C} data={get_data:callback} />")
html(t"<{C} {get_attrs!r} />")  # E: Expected argument after ** to be a mapping
"#,
);

// tdom passes a bare `class` as `True`, unless another `class` has a value.
testcase!(
    test_tdom_bare_class_then_value,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def K(**kwargs: str) -> Template: ...
html(t"<{K} class class='x' />")
html(t"<{K} style />")  # E: Keyword argument `style` with type `Literal[True]`
"#,
);

// tdom merges a repeated `class` or `style` into one `str`.
testcase!(
    test_tdom_class_style_duplicates_merge,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def S(*, style: str) -> Template: ...
def K(**kwargs: str) -> Template: ...
extra = "top: 1px"
html(t"<{S} style='color: red' style={extra} />")
html(t"<{K} class='a' class={['b']} />")
"#,
);

// tdom decodes character references such as `&amp;` to `&`.
testcase!(
    test_tdom_char_ref_value_into_literal,
    env(),
    r#"
from string.templatelib import Template
from typing import Literal
from tdom import html
def K(*, kind: Literal["a & b"]) -> Template: ...
def C(*, kind: Literal["©"]) -> Template: ...
def B(*, kind: Literal["Foo & Bar © 2025"]) -> Template: ...
def T(*, kind: Literal["AT&T & more"]) -> Template: ...
def N(*, kind: Literal["\u00a0 ' € \ufffd"]) -> Template: ...
def L(*, kind: Literal["&ampfoo;"]) -> Template: ...
html(t"<{K} kind='a &amp; b' />")
html(t"<{C} kind='&copy;' />")
html(t"<{B} kind='Foo & Bar &copy; 2025' />")
html(t"<{T} kind='AT&T &amp; more' />")
html(t"<{N} kind='&nbsp &#39 &#128; &#0;' />")
html(t"<{L} kind='&ampfoo;' />")
html(t"<{C} kind='&copy' />")
html(t"<{K} kind='a &#65; b' />")  # E: Argument `Literal['a A b']` is not assignable to parameter `kind`
"#,
);

// tdom turns an interpolated `style` mapping into a `str` before the call.
testcase!(
    test_tdom_special_attr_style_dict,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def S(*, style: str) -> Template: ...
sty = {"color": "red"}
html(t"<{S} style={sty} />")
"#,
);

testcase!(
    test_tdom_children_callable_instance,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
class Wrap:
    def __call__(self, *, children: Template) -> Template: ...
w = Wrap()
html(t"<{w}>x</{w}>")
"#,
);

// tdom joins a `class` sequence into a `str`.
testcase!(
    test_tdom_class_list_is_str,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def K(**kwargs: str) -> Template: ...
html(t"<{K} class={['x', 'y']} />")
"#,
);

// tdom expands a `data` or `aria` mapping into `data-*` or `aria-*` attributes.
testcase!(
    test_tdom_data_aria_dict_ok,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def C(*, data_k: str = "", aria_label: str = "") -> Template: ...
dat = {"k": "v"}
ari = {"label": "x"}
html(t"<{C} data={dat} aria={ari} />")
"#,
);

testcase!(
    test_tdom_children_type_of_class,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
class Card:
    def __init__(self, *, children: Template) -> None: ...
def render(card_cls: type[Card]) -> None:
    html(t"<{card_cls}>x</{card_cls}>")
"#,
);

testcase!(
    test_tdom_children_partial,
    env(),
    r#"
from functools import partial
from string.templatelib import Template
from tdom import html
def F(*, name: str, children: Template) -> Template: ...
p = partial(F, name="x")
html(t"<{p}>x</{p}>")
"#,
);

// tdom passes `children` only to a parameter named `children`, not to `**kwargs`.
testcase!(
    test_tdom_children_not_passed_to_kwargs_only,
    env(),
    r#"
from string.templatelib import Template
from typing import TypedDict, Unpack
from tdom import html
class Attrs(TypedDict, total=False):
    id: str
def Box(**kwargs: Unpack[Attrs]) -> Template: ...
html(t"<{Box}>content</{Box}>")
"#,
);

testcase!(
    test_tdom_no_unknown_argument_type_for_children,
    env().enable_unknown_argument_type_error(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, children: Template) -> Template: ...
html(t"<{Card}>x</{Card}>")
"#,
);

// tdom decides for each callable whether to pass `children`, so each member of a
// union callee is checked on its own.
testcase!(
    test_tdom_children_union_mixed,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def A(*, children: Template) -> Template: ...
def B() -> Template: ...
def C(*, n: int, children: Template) -> Template: ...
def f(flag: bool) -> None:
    comp = A if flag else B
    html(t"<{comp}>x</{comp}>")
    other = A if flag else C
    html(t"<{other}>x</{other}>")  # E: Missing argument `n`
"#,
);

testcase!(
    test_tdom_union_callee_checks_each_member,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def A(*, n: int) -> Template: ...
def B(*, n: str) -> Template: ...
def f(flag: bool) -> None:
    comp = A if flag else B
    html(t"<{comp} n={1.5} />")  # E: parameter `n` with type `int`  # E: parameter `n` with type `str`
"#,
);

// Pyrefly decides `children` by the overloads, and tdom by the implementation.
testcase!(
    bug = "tdom passes `children` here, as the implementation declares it",
    test_tdom_overload_children_mixed,
    env(),
    r#"
from string.templatelib import Template
from typing import overload
from tdom import html
@overload
def O(*, a: int) -> Template: ...
@overload
def O(*, b: str, children: Template) -> Template: ...
def O(*, a: int = 0, b: str = "", children: Template = t"") -> Template: ...
html(t"<{O} a={5} />")  # E: No matching overload
@overload
def P(*, a: int, children: Template) -> Template: ...
@overload
def P(*, b: str, children: Template) -> Template: ...
def P(*, a: int = 0, b: str = "", children: Template = t"") -> Template: ...
html(t"<{P} a={5}>x</{P}>")
"#,
);

// tdom passes the tag's content as a `Template`.
testcase!(
    test_tdom_children_is_template,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Box(*, children: str) -> Template: ...
html(t"<{Box}>x</{Box}>")  # E: Argument `Template` is not assignable to parameter `children`
"#,
);

testcase!(
    test_tdom_no_explicit_any_use_for_children,
    env().enable_explicit_any_use_error(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, children: Template) -> Template: ...
html(t"<{Card}>x</{Card}>")
"#,
);

// A component reached through a variable or an alias is checked as the component.
testcase!(
    test_tdom_component_alias,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Card(*, title: str, children: Template) -> Template: ...
Alias = Card
html(t"<{Alias} title={1}>x</{Alias}>")  # E: not assignable to parameter `title`
"#,
);

// A component inside an HTML comment is comment text, even when the comment contains `>`.
testcase!(
    test_tdom_commented_out_component_ignored,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Req(*, name: str) -> Template: ...
html(t"<div><!-- <{Req} /> --></div>")
html(t"<!-- a > b <{Req} /> --><{Req} name={1} />")  # E: not assignable to parameter `name`
"#,
);

// The content of `<script>` is text, so `<{n}` there is not a component.
testcase!(
    test_tdom_lt_hole_in_script,
    env(),
    r#"
from tdom import html
n = 5
html(t"<script>if (a <{n}) y()</script>")
"#,
);

testcase!(
    test_tdom_lt_hole_in_style_textarea_title,
    env(),
    r#"
from tdom import html
n = 5
html(t"<style>a <{n} b</style>")
html(t"<TEXTAREA><{n}</TEXTAREA>")
html(t"<title>x <{n}</title>")
"#,
);

// Only an element named exactly `script`, `style`, `textarea` or `title` has text
// content, and only its own end tag ends that text. `<title/>` closes itself.
testcase!(
    test_tdom_raw_text_needs_exact_tag_name,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def N(*, a: int) -> Template: ...
n = 5
html(t"<title-x><{N} a={'bad'} /></title-x>")  # E: not assignable to parameter `a`
html(t"<style-foo><{N} a={'bad'} /></style-foo>")  # E: not assignable to parameter `a`
html(t"<title>x</titlex><{n}</title>")
html(t"<title/><{N} a={'bad'} />")  # E: not assignable to parameter `a`
"#,
);

// Python's HTML parser also reads the content of these elements as text.
testcase!(
    test_tdom_lt_hole_in_other_raw_text_elements,
    env(),
    r#"
from tdom import html
hint = "h"
html(t"<xmp><{hint}></xmp>")
html(t"<iframe><{hint}></iframe>")
html(t"<noembed><{hint}></noembed>")
html(t"<noframes><{hint}></noframes>")
"#,
);

// A quoted attribute value of a plain element may contain `>` and `<`.
testcase!(
    test_tdom_quoted_gt_in_plain_element,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def N(*, a: int) -> Template: ...
hint = "h"
html(t'<a title="x > <{hint}>">k</a>')
html(t"<a title='>'><{N} a={'bad'} /></a>")  # E: not assignable to parameter `a`
"#,
);

// As in Python's HTML parser, `--!>` ends a comment, and so does `<!-->` when no
// later `-->` or `--!>` does.
testcase!(
    test_tdom_comment_terminators,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def N(*, a: int) -> Template: ...
html(t"<!-- a --!><{N} a={'bad'} />")  # E: not assignable to parameter `a`
html(t"<!--><{N} a={'bad'} />")  # E: not assignable to parameter `a`
"#,
);

// In a module that imports tdom, a t-string that is not HTML may still contain `<{x}`.
// A value that is not callable is not a component.
testcase!(
    test_tdom_non_callable_after_lt_is_text,
    env(),
    r#"
from tdom import html
limit = 10
q = t"SELECT * FROM t WHERE a <{limit} AND b >{limit}"
r = t"a <{limit} b={undefined}>"  # E: Could not find name `undefined`
"#,
);

testcase!(
    test_tdom_component_after_script_checked,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def N(*, a: int) -> Template: ...
n = 5
html(t"<script>x <{n}</script><{N} a={'bad'} />")  # E: not assignable to parameter `a`
"#,
);

testcase!(
    test_tdom_format_spec_holes_inferred,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Ch(*, children: Template) -> Template: ...
n = 5
html(t"<{Ch}>{n:{1 + 'a'}}</{Ch}>")  # E: is not supported between
"#,
);

// --- Attribute names and values follow HTML ------------------------------------

// Any character except whitespace, quotes, `>`, `/` and `=` can be part of a name.
// tdom passes names that match no parameter to `**kwargs`, or rejects them.
testcase!(
    test_tdom_attr_names_with_punctuation,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def KW(**kwargs: int) -> Template: ...
def G(*, name: str) -> Template: ...
html(t"<{KW} @click='go' />")  # E: Keyword argument `@click` with type
html(t"<{KW} x-on:click='go' />")  # E: Keyword argument `x-on:click` with type
html(t"<{KW} .prop='p' />")  # E: Keyword argument `.prop` with type
html(t"<{G} name='a' x-on:click='go' />")  # E: Unexpected keyword argument
"#,
);

testcase!(
    test_tdom_later_attr_checked_after_punctuated_name,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def B(*, b: int, **kwargs: str) -> Template: ...
html(t"<{B} x-on:click='go' b={'bad'} />")  # E: not assignable to parameter `b`
"#,
);

// As in HTML, a `/` that is not part of `/>` is skipped and the tag goes on.
testcase!(
    test_tdom_stray_slash_in_tag,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Two(*, a: str, b: int) -> Template: ...
def F(*, a: bool, b: str) -> Template: ...
html(t"<{Two} a='1' / b={2} />")
html(t"<{F} a/b='x' />")
html(t"<{Two} a='1' // b={'bad'} />")  # E: not assignable to parameter `b`
"#,
);

// tdom converts a kebab-case name to snake_case only to match a named parameter. A
// name passed to `**kwargs` keeps its hyphens.
testcase!(
    test_tdom_kebab_name_kept_for_kwargs,
    env(),
    r#"
from string.templatelib import Template
from typing import TypedDict, Unpack
from tdom import html
TD = TypedDict("TD", {"data-id": str})
def U(**kw: Unpack[TD]) -> Template: ...
def C(*, first_name: str, **kw: int) -> Template: ...
html(t'<{U} data-id="x" />')
html(t'<{C} first-name="x" other-thing={1} />')
"#,
);

// tdom rejects an attribute named `children`, which would clash with the content.
testcase!(
    test_tdom_children_attribute_rejected,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Ch(*, children: Template) -> Template: ...
def KW(**kw: object) -> Template: ...
html(t"<{Ch} children={1}>x</{Ch}>")  # E: `children` cannot be an attribute
html(t"<{KW} Children='x' />")  # E: `children` cannot be an attribute
html(t"<{KW} children={undefined} />")  # E: `children` cannot be an attribute  # E: Could not find name `undefined`
"#,
);

// tdom passes the object for an empty format spec, and a `str` for a debug specifier.
testcase!(
    test_tdom_empty_spec_and_debug_specifier,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def N(*, n: int) -> Template: ...
def T(*, title: str) -> Template: ...
name = 7
html(t"<{N} n={5:} />")
html(t"<{T} title={name=} />")
html(t"<{N} n={name=} />")  # E: Argument `str` is not assignable to parameter `n`
"#,
);

// tdom decodes character references such as `&amp;` in component attribute text.
testcase!(
    test_tdom_char_ref_value_decoded,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def K(*, kind: str) -> Template: ...
def I(*, n: int) -> Template: ...
html(t"<{K} kind='a &amp; b' />")
html(t"<{I} n='&#49;' />")  # E: Argument `Literal['1']` is not assignable to parameter `n`
"#,
);

testcase!(
    test_tdom_empty_interpolated_class_style_is_none,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def S(*, style: str) -> Template: ...
def C(*, style: str | None = None, class_: str | None = None, **kw: object) -> Template: ...
html(t"<{S} style={''} />")  # E: Argument `None` is not assignable to parameter `style`
html(t"<{S} style={None} />")  # E: Argument `None` is not assignable to parameter `style`
html(t"<{C} style={''} class_={''} />")
extra = "top: 1px"
html(t"<{S} style={extra} />")
"#,
);

// --- Errors on literal attributes underline that attribute --------------------

// An escape such as `\t` makes decoded offsets differ from source offsets, so the
// error falls back to the range of the whole literal text, but is still reported.
testcase!(
    test_tdom_attribute_error_with_escape_in_tag,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Greeting(*, name: str) -> Template: ...
html(t"<{Greeting}\tname='Ada' color='red'/>")  # E: Unexpected keyword argument `color`
"#,
);

/// Each error underlines the offending attribute name or value, not the whole
/// literal text of the tag.
#[test]
fn test_tdom_attribute_error_spans() {
    let code = r#"
from string.templatelib import Template
from tdom import html
def Greeting(*, name: str, count: int) -> Template: ...
def Box(*, children: int) -> Template: ...
html(t"<{Greeting} name='Ada' color='red' count='3' hidden naïve='x' extra={1} />")
html(t"<{Box}>x</{Box}>")
"#;
    let mut env = env();
    env.add("main", code);
    let (state, handle) = env.to_state();
    let mut errors = state
        .transaction()
        .get_errors([&handle("main")])
        .collect_display_errors();
    errors.sort_by_key(|error| error.range().start());
    let spans = errors
        .iter()
        .map(|error| {
            let range = error.range();
            (
                error.error_kind().to_name(),
                &code[usize::from(range.start())..usize::from(range.end())],
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        spans,
        [
            ("unexpected-keyword", "color"),
            ("bad-argument-type", "'3'"),
            ("unexpected-keyword", "hidden"),
            ("unexpected-keyword", "naïve"),
            ("unexpected-keyword", "extra"),
            ("bad-argument-type", "Box"),
        ]
    );
}

/// Find-references on a dataclass field lists an attribute in a template only where its
/// name has an exact source range, and never lists the callee as `children`.
#[test]
fn test_tdom_dataclass_field_references() {
    let code = r#"
from dataclasses import dataclass
from string.templatelib import Template
from tdom import html
@dataclass
class Card:
    title: str
    children: Template
html(t'<{Card} title="x">kids</{Card}>')
html(t'<{Card}\ttitle="y">kids</{Card}>')
"#;
    let (handles, state) =
        mk_multi_file_state_with_env(env(), &[("main", code)], Require::Exports, true);
    let transaction = state.transaction();
    let references = |field: &str| {
        let position =
            TextSize::try_from(code.find(&format!("    {field}:")).unwrap() + 4).unwrap();
        let mut ranges = transaction.find_local_references(
            &handles["main"],
            position,
            ReferenceOptions::all(true),
        );
        ranges.sort_by_key(|range| range.start());
        ranges
            .iter()
            .map(|range| {
                (
                    code[..usize::from(range.start())].lines().count(),
                    &code[*range],
                )
            })
            .collect::<Vec<_>>()
    };
    // The escape in the second template leaves `title` there without an exact range.
    assert_eq!(references("title"), [(7, "title"), (9, "title")]);
    assert_eq!(references("children"), [(8, "children")]);
}

testcase!(
    test_tdom_component_required_positional_rejected,
    env(),
    r#"
from string.templatelib import Template
from tdom import html
def Star(*args: object) -> Template: ...
def Pos(a: str, /) -> Template: ...
def PosDef(a: str = "x", /) -> Template: ...
class ClsArgs:
    def __init__(self, *args: object) -> None: ...
class CallArgs:
    def __call__(self, *args: object) -> Template: ...
call_args = CallArgs()
html(t"<{Star} />")  # E: Component callable cannot have required positional arguments
html(t"<{ClsArgs} />")  # E: Component callable cannot have required positional arguments
html(t"<{call_args} />")  # E: Component callable cannot have required positional arguments
html(t"<{Pos} a='x' />")  # E: Expected argument `a` to be positional
html(t"<{PosDef} />")
"#,
);

testcase!(
    test_tdom_overloaded_component_varargs_rejected,
    env(),
    r#"
from string.templatelib import Template
from typing import overload
from tdom import html
@overload
def Ov(name: str) -> Template: ...
@overload
def Ov(*args: object) -> Template: ...
def Ov(name: str = "", *args: object) -> Template: ...
html(t"<{Ov} name='x' />")  # E: Component callable cannot have required positional arguments
"#,
);

testcase!(
    test_tdom_component_must_return_template_or_callable,
    env(),
    r#"
from collections.abc import Callable
from string.templatelib import Template
from tdom import html
def RetStr() -> str: ...
def RetTemplate() -> Template: ...
def RetCallable() -> Callable[..., Template]: ...
html(t"<{RetStr} />")  # E: Component returns `str`, but tdom requires a `Template` or callable
html(t"<{RetTemplate} />")
html(t"<{RetCallable} />")
"#,
);

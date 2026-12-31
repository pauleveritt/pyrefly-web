/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Type-check the CSS in the `style` attribute of plain elements in tdom t-strings
//! against `tdom.intrinsics.CSSProperties`, the TypedDict that
//! `tdom.intrinsics.css_properties(**props)` unpacks.

use crate::test::tdom_intrinsics::env;
use crate::testcase;

// --- Property names in a dict literal ----------------------------------------

testcase!(
    test_css_dict_snake_case_name,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"background_color": "red"} }></div>')  # E: Unknown CSS property `background_color`. Did you mean `background-color`?
"#,
);

testcase!(
    test_css_dict_camel_case_name,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"backgroundColor": "red"} }></div>')  # E: Unknown CSS property `backgroundColor`. Did you mean `background-color`?
"#,
);

testcase!(
    test_css_dict_typo_name,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"colr": "red"} }></div>')  # E: Unknown CSS property `colr`. Did you mean `color`?
"#,
);

testcase!(
    test_css_dict_custom_property,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"--gap": "4px", "--cols": 3} }></div>')
"#,
);

// --- Values in a dict literal --------------------------------------------------

testcase!(
    test_css_dict_unitless_int,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"width": 10} }></div>')  # E: CSS property `width` got the number `10`, which tdom renders with no unit
"#,
);

testcase!(
    test_css_dict_numbers_where_allowed,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"z-index": 10, "opacity": 0.5} }></div>')
"#,
);

testcase!(
    test_css_dict_bool,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"display": False} }></div>')  # E: CSS property `display` got a `bool`, which tdom renders as `False`. Use a CSS value chosen by a condition, such as `"block" if cond else None` (`None` omits the property). Valid values include: `block`, `contents`, `flex`, `flow-root`, `grid`, `inline`, `inline-block`, `none`
"#,
);

testcase!(
    test_css_dict_none_omits,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"color": None, "display": "flex"} }></div>')
"#,
);

testcase!(
    test_css_dict_bad_keyword,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"display": "flx"} }></div>')  # E: `flx` is not a valid value for CSS property `display`. Did you mean `flex`? Valid values include: `block`, `contents`, `flex`
"#,
);

testcase!(
    test_css_dict_unitless_string,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"width": "10"} }></div>')  # E: CSS property `width` has the unitless value `10`
"#,
);

testcase!(
    test_css_dict_var_and_dynamic_values,
    env(),
    r#"
from tdom import html
def f(mode: str, w: str):
    html(t'<div style={ {"display": "var(--d)", "width": w} }></div>')
    html(t'<div style={ {"display": mode, "z-index": "inherit"} }></div>')
"#,
);

// --- Declarations in a style string --------------------------------------------

testcase!(
    test_css_string_unknown_name,
    env(),
    r#"
from tdom import html
html(t'<div style="color: red; colr: blue"></div>')  # E: Unknown CSS property `colr`. Did you mean `color`?
"#,
);

testcase!(
    test_css_string_unitless,
    env(),
    r#"
from tdom import html
html(t'<div style="width: 10"></div>')  # E: CSS property `width` has the unitless value `10`
"#,
);

testcase!(
    test_css_string_valid,
    env(),
    r#"
from tdom import html
html(t'<div style="width: 0; margin-top: 4px !important; display: flex; --x: a"></div>')
"#,
);

testcase!(
    test_css_string_missing_colon,
    env(),
    r#"
from tdom import html
html(t'<div style="color red"></div>')  # E: CSS declaration `color red` has no `:`, so the browser ignores it
"#,
);

testcase!(
    test_css_interpolated_string_literal,
    env(),
    r#"
from tdom import html
html(t'<div style={"display: flx"}></div>')  # E: `flx` is not a valid value for CSS property `display`
"#,
);

// --- Other values fall back to the schema's `style` type ---------------------

testcase!(
    test_css_mapping_variable,
    env(),
    r#"
from tdom import html
def f(d: dict[str, list[str]]):
    html(t'<div style={d}></div>')  # E: not assignable to parameter `style`
"#,
);

testcase!(
    test_css_zero_needs_no_unit,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"width": 0, "margin-top": 0} }></div>')
"#,
);

testcase!(
    test_css_vendor_prefixes_unchecked,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"display": "-webkit-box", "-webkit-box-orient": "vertical"} }></div>')
"#,
);

testcase!(
    test_css_keyword_suggestion,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"display": "flexbox"} }></div>')  # E: `flexbox` is not a valid value for CSS property `display`. Did you mean `flex`?
html(t'<div style={ {"display": "blok"} }></div>')  # E: Did you mean `block`?
"#,
);

testcase!(
    test_css_int_variable_message,
    env(),
    r#"
from tdom import html
def f(w: int):
    html(t'<div style={ {"width": w} }></div>')  # E: CSS property `width` got a value of type `int`, which tdom renders with no unit
"#,
);

// --- Round 2: review fixes -----------------------------------------------------

testcase!(
    test_css_non_ascii_text,
    env(),
    r#"
from tdom import html
html(t'<div style="font-family: \'Ünïcödé Sans\', serif !important"></div>')
"#,
);

testcase!(
    test_css_any_value,
    env(),
    r#"
from typing import Any
from tdom import html
def f(x, y: Any):
    html(t'<div style={ {"color": x, "width": y} }></div>')
"#,
);

testcase!(
    test_css_hoisted_dicts,
    env(),
    r#"
from tdom import html
from tdom.intrinsics import CSSProperties
styles = {"z-index": 10, "opacity": 0.5}
typed: CSSProperties = {"display": "flex", "opacity": 0.5}
html(t'<div style={styles}></div>')
html(t'<div style={typed}></div>')
"#,
);

testcase!(
    test_css_unit_advice_follows_the_property,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"transition-duration": 200} }></div>')  # E: such as `"200ms"`
html(t'<div style={ {"rotate": 45} }></div>')  # E: such as `"45deg"`
html(t'<div style={ {"display": 1} }></div>')  # E: CSS property `display` does not take a number such as `1`
html(t'<div style={ {"z-index": 1.5} }></div>')  # E: CSS property `z-index` takes a whole number
html(t'<div style={ {"margin": 0.0} }></div>')
"#,
);

testcase!(
    test_css_text_is_case_insensitive_and_skips_comments,
    env(),
    r#"
from tdom import html
html(t'<div style="DISPLAY: FLEX ! important; /* note */ color: /* c */ red"></div>')
"#,
);

testcase!(
    test_css_multi_token_values,
    env(),
    r#"
from tdom import html
html(t'<div style="margin: 10 20px"></div>')  # E: CSS property `margin` has the unitless value `10`
html(t'<div style="width: 100 px"></div>')  # E: CSS value `100 px` has a space before its unit, so the browser ignores it. Write `100px`
html(t'<div style="margin: 0 auto; width: calc(100% - 2rem)"></div>')
"#,
);

testcase!(
    test_css_open_grammar_keywords,
    env(),
    r#"
from tdom import html
html(t'<div style="align-items: centre"></div>')  # E: `centre` is not a valid value for CSS property `align-items`. Did you mean `center`?
html(t'<div style="color: redd"></div>')  # E: Did you mean `red`?
html(t'<div style="font-family: Inter, sans-serif; position: absolute"></div>')
"#,
);

testcase!(
    test_css_units,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"transition-duration": "200px"} }></div>')  # E: `200px` is a length, but CSS property `transition-duration` takes a time, such as `200ms`
html(t'<div style="width: 10pz"></div>')  # E: `10pz` has an unknown CSS unit `pz`. Did you mean `10px`?
html(t'<div style="width: 50%; transition-duration: .2s; rotate: 45deg"></div>')
"#,
);

testcase!(
    test_css_templated_text,
    env(),
    r#"
from tdom import html
def f(w: int, c: str | None, on: bool, name: str):
    html(t'<div style="widht: {w}px"></div>')  # E: Unknown CSS property `widht`. Did you mean `width`?
    html(t'<div style="width: {w}"></div>')  # E: CSS property `width` got a value of type `int`, which tdom renders with no unit
    html(t'<div style="color: {c}"></div>')  # E: CSS property `color` got `None`, which tdom renders as the text `None`
    html(t'<div style="display: {on}"></div>')  # E: CSS property `display` got a `bool`, which tdom renders as `True` or `False`
    html(t'<div style="width: {w}px; color: {name}; {name}: red; z-index: {w}"></div>')
"#,
);

testcase!(
    test_css_f_string,
    env(),
    r#"
from tdom import html
def f(c: str):
    html(t'<div style={f"colr: {c}"}></div>')  # E: Unknown CSS property `colr`. Did you mean `color`?
"#,
);

testcase!(
    test_css_suggestions_prefer_swapped_letters,
    env(),
    r#"
from tdom import html
html(t'<div style="widht: 10px"></div>')  # E: Unknown CSS property `widht`. Did you mean `width`?
html(t'<div style="width: 10xp"></div>')  # E: `10xp` has an unknown CSS unit `xp`. Did you mean `10px`?
"#,
);

testcase!(
    test_css_dashed_idents_and_exponents,
    env(),
    r#"
from tdom import html
html(t'<div style="anchor-name: --menu; top: 1e3"></div>')  # E: CSS property `top` has the unitless value `1e3`
"#,
);

testcase!(
    test_css_rule_braces,
    env(),
    r#"
from tdom import html
html(t'<div style="{{color: red}}"></div>')  # E: A `style` attribute holds declarations without braces, so the browser ignores `{color: red}`. Write `color: red`
"#,
);

testcase!(
    test_css_unquoted_string,
    env(),
    r#"
from tdom import html
html(t'<div style={ {"content": "x"} }></div>')  # E: `x` is not a valid value for CSS property `content`. Valid values include: `none`, `normal`, or a quoted string
html(t'<div style={ {"content": "\'x\'"} }></div>')
"#,
);

testcase!(
    test_css_part_keywords,
    env(),
    r#"
from tdom import html
html(t'<div style="align-items: safe center"></div>')
html(t'<div style="align-items: unsaf center"></div>')  # E: `unsaf` is not a valid value for CSS property `align-items`. Did you mean `unsafe`?
html(t'<div style="align-items: centre"></div>')  # E: Did you mean `center`? Valid values include: `baseline`, `center`, `end`, `flex-end`, `flex-start`, `normal`, `start`, `stretch`
"#,
);

testcase!(
    test_css_dict_non_string_keys_and_spreads_checked_by_schema,
    env(),
    r#"
from tdom import html
def f(w: int, v: list[int], m: dict[str, list[int]]):
    html(t'<div style={ {123: "10px"} }></div>')  # E: not assignable to parameter `style`
    html(t'<div style={ {w: v} }></div>')  # E: not assignable to parameter `style`
    html(t'<div style={ {**m} }></div>')  # E: not assignable to parameter `style`
"#,
);

testcase!(
    test_css_color_kind_listed_as_two_colors,
    env(),
    r#"
from tdom import html
html(t'<div style="scrollbar-color: autoo"></div>')  # E: or two colors
"#,
);

testcase!(
    test_css_fstring_dict_value_checked,
    env(),
    r#"
from tdom import html
def f(d: str, w: int):
    html(t'<div style={ {"display": f"flx"} }></div>')  # E: `flx` is not a valid value for CSS property `display`
    html(t'<div style={ {"width": f"{w}"} }></div>')  # E: CSS property `width`
    html(t'<div style={ {"width": f"{w}px"} }></div>')
"#,
);

testcase!(
    test_css_union_mapping_value_gets_css_message,
    env(),
    r#"
from tdom import html
def f(d: dict[str, str | list[int]]):
    html(t'<div style={d}></div>')  # E: style mapping with values of type
"#,
);

testcase!(
    test_css_valid_str_number_mapping_not_flagged,
    env(),
    r#"
from tdom import html
def f(a: dict[str, str | int], b: dict[str, str | float]):
    html(t'<div style={a}></div>')
    html(t'<div style={b}></div>')
"#,
);

testcase!(
    test_css_fragment_kind_not_accepted_alone,
    env(),
    r#"
from tdom import html
html(t'<div style="box-shadow: 10px"></div>')  # E: is not a complete value for CSS property `box-shadow`
html(t'<div style="box-shadow: 0 0 10px red"></div>')
html(t'<div style="box-shadow: none"></div>')
"#,
);

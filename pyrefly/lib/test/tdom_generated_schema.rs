/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Element and role checks run against the real generated `tdom-spike` schema.

use pyrefly_python::sys_info::PythonVersion;

use crate::test::util::TestEnv;
use crate::testcase;

fn env() -> TestEnv {
    let mut env = TestEnv::new_with_version(PythonVersion::new(3, 14, 0));
    env.add(
        "tdom",
        "from string.templatelib import Template\ndef html(t: Template) -> object: ...\n",
    );
    env.add(
        "tdom.intrinsics",
        include_str!("../../../tdom-spike/intrinsics.py"),
    );
    env
}

testcase!(
    test_real_schema_native_and_permitted_roles,
    env(),
    r#"
from typing import Any
from tdom import html
def dyn(t: Any):
    html(t'<button type={t} role="heading">x</button>')  # E: Role `heading` is not permitted on `<button>`
    html(t'<input type={t} role="switch" />')
html(t'<button aria-controls="p" role="combobox">b</button>')  # E: Missing argument `aria-expanded` in role `combobox`
html(t'<button popovertarget="p" role="combobox" aria-controls="p">b</button>')
html(t'<input type="hidden" role="button" />')  # E: Role `button` is not permitted on `<input>`
html(t'<summary role="button">s</summary>')  # E: Role `button` is not permitted on `<summary>`
html(t'<label role="button">l</label>')  # E: Role `button` is not permitted on `<label>`
html(t'<button role="heading">x</button>')  # E: Role `heading` is not permitted on `<button>`
html(t'<form aria-label="Search" role="form"></form>')
html(t'<input type="checkbox" aria-pressed="true" role="button" />')
html(t'<main><header role="generic">h</header></main>')
html(t'<input type="checkbox" role="switch" />')
"#,
);

testcase!(
    test_real_schema_condition_predicates,
    env(),
    r#"
from tdom import html
html(t'<input type="email" role="heading" aria-level="2" />')  # E: Role `heading` is not permitted on `<input>`
html(t'<input type="search" role="heading" aria-level="2" />')  # E: Role `heading` is not permitted on `<input>`
html(t'<input type="tel" role="heading" aria-level="2" />')  # E: Role `heading` is not permitted on `<input>`
html(t'<input type="url" role="heading" aria-level="2" />')  # E: Role `heading` is not permitted on `<input>`
html(t'<input type="email" role="textbox" />')  # E: Role `textbox` is not permitted on `<input>`
html(t'<input type="search" role="searchbox" />')  # E: Role `searchbox` is not permitted on `<input>`
html(t'<input type="tel" role="textbox" />')  # E: Role `textbox` is not permitted on `<input>`
html(t'<input type="url" role="textbox" />')  # E: Role `textbox` is not permitted on `<input>`
html(t'<input type="email" list="items" role="combobox" />')  # E: Role `combobox` is not permitted on `<input>`
html(t'<input type="search" list="items" role="searchbox" />')  # E: Role `searchbox` is not permitted on `<input>`
html(t'<input type={None} role="switch" />')  # E: Role `switch` is not permitted on `<input>`
html(t'<input role="switch" />')  # E: Role `switch` is not permitted on `<input>`
html(t'<button popovertarget={None} role="combobox" aria-controls="p">b</button>')  # E: Missing argument `aria-expanded` in role `combobox`
html(t'<input type="checkbox" role="button" />')  # E: Role `button` is not permitted on `<input>`
html(t'<input type="checkbox" aria-pressed="true" role="button" />')
html(t'<button commandfor="x" role="combobox" aria-controls="p">b</button>')  # E: Missing argument `aria-expanded` in role `combobox`
html(t'<button commandfor="x" command="other" role="combobox" aria-controls="p">b</button>')  # E: Missing argument `aria-expanded` in role `combobox`
html(t'<button commandfor="x" command="toggle-popover" role="combobox" aria-controls="p">b</button>')
"#,
);

testcase!(
    test_real_schema_negated_and_false_conditions,
    env(),
    r#"
from tdom import html
html(t'<a href="/" role="heading" aria-level="2">x</a>')  # E: Role `heading` is not permitted on `<a>`
html(t'<area href="/" role="button">')  # E: Role `button` is not permitted on `<area>`
html(t'<a role="heading" aria-level="2">x</a>')
html(t'<input type={False} role="switch" />')  # E: Role `switch` is not permitted on `<input>`
html(t'<button popovertarget={False} role="combobox" aria-controls="p">b</button>')  # E: Missing argument `aria-expanded` in role `combobox`
html(t'<button commandfor="x" command={False} role="combobox" aria-controls="p">b</button>')  # E: Missing argument `aria-expanded` in role `combobox`
html(t'<input type="checkbox" aria-pressed={False} role="button" />')  # E: Role `button` is not permitted on `<input>`
"#,
);

testcase!(
    test_real_schema_css_rules,
    env(),
    r#"
from tdom import html
html(t'<div style="position: absolue"></div>')  # E: is not a valid value for CSS property `position`
html(t'<div style="transition-duration: 200px"></div>')  # E: is a length, but CSS property `transition-duration` takes a time
html(t'<div style="z-index: 1.5"></div>')  # E: takes a whole number
html(t'<div style="colr: red"></div>')  # E: Unknown CSS property `colr`
html(t'<div style={ {"width": 100} }></div>')  # E: got the number `100`
html(t'<div style="width: 10px; opacity: 0.5; transition-duration: 200ms"></div>')
html(t'<div style="-webkit-user-select: none; --brand: seafoam"></div>')
"#,
);

testcase!(
    test_real_schema_deprecated_and_text_autospace,
    env(),
    r#"
from tdom import html
html(t'<div style="grid-gap: 4px"></div>')  # E: CSS property `grid-gap` is deprecated; write `gap` instead
html(t'<div style="grid-column-gap: 4px"></div>')  # E: CSS property `grid-column-gap` is deprecated; write `column-gap` instead
html(t'<div style="gap: 4px; column-gap: 4px"></div>')
html(t'<div style="scrollbar-color: autoo"></div>')  # E: or two colors
html(t'<div style="color: redd"></div>')  # E: or a color
html(t'<div style="box-shadow: 10px"></div>')  # E: is not a complete value for CSS property `box-shadow`
html(t'<div style="box-shadow: 0 2px 4px black"></div>')
html(t'<div style="rotate: 45deg"></div>')
html(t'<div style="text-autospace: ideograph-alpha"></div>')
html(t'<div style="text-autospace: normal"></div>')
html(t'<div style="text-autospace: ideograph-alphaa"></div>')  # E: is not a valid value for CSS property `text-autospace`
"#,
);

testcase!(
    test_real_schema_path_length_lone_length,
    env(),
    r#"
from tdom import html
html(t'<div style="path-length: 10px"></div>')
html(t'<div style="path-length: none"></div>')
"#,
);

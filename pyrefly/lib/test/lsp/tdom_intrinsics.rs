/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! IDE features on plain elements checked against `tdom.intrinsics`.

use lsp_types::Contents;
use lsp_types::Hover;
use pyrefly_build::handle::Handle;
use pyrefly_python::sys_info::PythonVersion;
use ruff_text_size::TextSize;

use crate::lsp::wasm::hover::get_hover;
use crate::state::lsp::ReferenceOptions;
use crate::state::require::Require;
use crate::state::state::State;
use crate::test::util::TestEnv;
use crate::test::util::code_frame_of_source_at_range;
use crate::test::util::extract_cursors_for_test;
use crate::test::util::mk_multi_file_state_with_env;

const TDOM: &str = r#"
from string.templatelib import Template
class Node: ...
def html(template: Template) -> Node: ...
"#;

const INTRINSICS: &str = r#"
from typing import Literal, Required, TypedDict, Unpack
_A = TypedDict("_A", {"href": str | None, "aria-label": str | None}, total=False)
_Img = TypedDict("_Img", {"alt": Required[str]}, total=False)
def a(**attrs: Unpack[_A]) -> None: ...
def img(**attrs: Unpack[_Img]) -> None: ...
_RoleButton = TypedDict("_RoleButton", {"aria-label": object}, total=False)
def role_button(**attrs: Unpack[_RoleButton]) -> None: ...
"#;

/// For each cursor in `code`, the hover text, the definitions, and the local
/// references a rename would rewrite.
fn report(code: &str) -> String {
    let (handles, state) = mk_multi_file_state_with_env(
        TestEnv::new_with_version(PythonVersion::new(3, 14, 0)),
        &[
            ("tdom", TDOM),
            ("tdom.intrinsics", INTRINSICS),
            ("main", code),
        ],
        Require::Exports,
        false,
    );
    let handle = handles.get("main").unwrap();
    extract_cursors_for_test(code)
        .into_iter()
        .map(|position| at(&state, handle, position))
        .collect::<Vec<_>>()
        .join("\n----\n")
}

fn at(state: &State, handle: &Handle, position: TextSize) -> String {
    let transaction = state.transaction();
    let hover = match get_hover(&transaction, handle, position, true) {
        Some(Hover {
            contents: Contents::MarkupContent(markup),
            ..
        }) => markup.value,
        _ => "None".to_owned(),
    };
    let defs = transaction
        .goto_definition(handle, position)
        .unwrap_or_default()
        .into_iter()
        .map(|d| code_frame_of_source_at_range(d.module.contents(), d.range))
        .collect::<Vec<_>>();
    let refs = transaction
        .find_local_references(handle, position, ReferenceOptions::textual_only(true))
        .into_iter()
        .map(|r| {
            code_frame_of_source_at_range(
                transaction.get_module_info(handle).unwrap().contents(),
                r,
            )
        })
        .collect::<Vec<_>>();
    format!(
        "Hover: {hover}\nDefinitions:\n{}\nReferences:\n{}",
        defs.join("\n"),
        refs.join("\n")
    )
}

/// An interpolation inside a checked element keeps its hover, definition and
/// references, so renaming a variable rewrites its use in the template.
#[test]
fn interpolation_in_checked_element_keeps_ide_features() {
    let code = r#"
from tdom import html
def f(url: str):
    html(t'<a href={url} aria-label="x" role="button">x</a>')
#                    ^
    print(url)
"#;
    let report = report(code);
    assert!(
        report.contains("Hover: ```python\n(parameter) url: str"),
        "{report}"
    );
    assert!(
        report.contains("3 | def f(url: str):\n          ^^^"),
        "{report}"
    );
    assert!(report.matches("^^^").count() == 4, "{report}");
}

/// Attribute names are not Python syntax, so they have no hover or definition yet,
/// for elements as for components: the cursor finds only the enclosing t-string.
#[test]
fn attribute_name_has_no_definition() {
    let code = r#"
from tdom import html
html(t'<a href="/x">x</a>')
#          ^
"#;
    let report = report(code);
    assert!(report.contains("string.templatelib.Template"), "{report}");
    assert!(report.contains("Definitions:\n\nReferences:\n"), "{report}");
}

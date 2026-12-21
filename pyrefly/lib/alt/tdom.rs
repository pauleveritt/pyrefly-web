/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Type-checking for tdom HTML components written in t-strings.
//!
//! tdom calls a component tag `t'<{Comp} a={v} b="text" flag>content</{Comp}>'` as
//! `Comp(a=v, b="text", flag=True, children=...)`. We scan each t-string as HTML,
//! turn every component tag into keyword arguments following tdom's rules, and
//! check them with the ordinary call machinery.
//!
//! Invariants:
//! - The scanner splits literal text only at ASCII bytes and at interpolations, so
//!   every run of text it decodes is whole UTF-8.
//! - An interpolation is consumed, meaning inferred while checking its tag, only
//!   when tdom passes its value as-is or computes the value from it: a callee, a
//!   spread, a `callback` value, or a lone attribute value. The final pass over the
//!   t-string infers every other expression exactly once.
//! - tdom passes the tag's content as `children` exactly when the resolved call
//!   target declares a parameter named `children`. We type that value `Any`: the
//!   user never writes it, and `Any` is assignable to any `children` annotation.

use pyrefly_types::callable::Callable;
use pyrefly_types::callable::Param;
use pyrefly_types::callable::Params;
use pyrefly_types::literal::Lit;
use pyrefly_types::types::Type;
use pyrefly_util::visit::Visit;
use ruff_python_ast::ConversionFlag;
use ruff_python_ast::Expr;
use ruff_python_ast::ExprTString;
use ruff_python_ast::Identifier;
use ruff_python_ast::InterpolatedElement;
use ruff_python_ast::InterpolatedStringElement;
use ruff_python_ast::name::Name;
use ruff_text_size::Ranged;
use ruff_text_size::TextRange;
use ruff_text_size::TextSize;
use starlark_map::small_set::SmallSet;

use crate::alt::answers::LookupAnswer;
use crate::alt::answers_solver::AnswersSolver;
use crate::alt::call::CallTarget;
use crate::alt::call::CallTargetLookup;
use crate::alt::call::TargetWithTParams;
use crate::alt::callable::CallKeyword;
use crate::alt::callable::CallValue;
use crate::alt::expr::TypeOrExpr;
use crate::error::collector::ErrorCollector;

/// A component invocation `<{callee} ...>` found in a t-string.
struct TdomTag<'a> {
    callee: &'a Expr,
    attrs: Vec<TdomAttr<'a>>,
}

/// One attribute of a component tag.
enum TdomAttr<'a> {
    /// `name=value` or a bare `name`. The name is already converted to the parameter
    /// name tdom matches, and its range is the attribute name's source range.
    Named(Identifier, TdomValue<'a>),
    /// An interpolation in attribute-name position, as in `<{Comp} {attrs}>`, with the
    /// value tdom computes from it. tdom passes the items of a mapping as keyword
    /// arguments, and nothing for `None`.
    Spread(TdomValue<'a>),
    /// A `data` or `aria` attribute whose value is an interpolation, with the
    /// attribute's range. tdom expands the mapping into `data-*` or `aria-*`
    /// attributes, whose names are not known statically.
    OpaqueSpread(TextRange),
}

/// The value tdom passes for an attribute.
enum TdomValue<'a> {
    /// A lone interpolation passed as-is, as in `a={v}` or `a="{v}"`.
    Expr(&'a Expr),
    /// A lone interpolation with tdom's `callback` format spec, as in `a={f:callback}`.
    /// tdom calls it with no arguments and passes the result.
    Callback(&'a Expr),
    /// A value whose type is known from the source text, as in `b="text"` or the
    /// `True` of a bare `flag`, with the range its errors point at.
    Type(Type, TextRange),
    /// A `str` whose exact text is not known statically, as in `a="x {v}"`, with its
    /// source range.
    Str(TextRange),
}

impl Ranged for TdomValue<'_> {
    fn range(&self) -> TextRange {
        match self {
            TdomValue::Expr(e) | TdomValue::Callback(e) => e.range(),
            TdomValue::Type(_, range) | TdomValue::Str(range) => *range,
        }
    }
}

impl<'ctx, 'answer, Ans: LookupAnswer> AnswersSolver<'ctx, 'answer, Ans> {
    /// Type-check the tdom component invocations inside a t-string, in a module that
    /// imports tdom. Returns `true` if the t-string contains a component, in which case
    /// every interpolation has been inferred here; otherwise returns `false` and the
    /// caller infers the interpolations.
    pub(crate) fn check_tdom_components(&self, x: &ExprTString, errors: &ErrorCollector) -> bool {
        if !self.bindings().imports_tdom() {
            return false;
        }
        let Some((tags, consumed)) = parse_components(x) else {
            return false;
        };
        let str_ty = self.heap.mk_class_type(self.stdlib.str().clone());
        let any_ty = self.heap.mk_any_explicit();
        let opaque_ty = self
            .heap
            .mk_class_type(self.stdlib.dict(str_ty.clone(), any_ty.clone()));
        for tag in &tags {
            let callee_ty = self.expr_infer(tag.callee, errors);
            let callee_range = tag.callee.range();
            let value_ty = |value: &TdomValue| match value {
                TdomValue::Expr(e) => self.expr_infer(e, errors),
                TdomValue::Callback(e) => {
                    let callback_ty = self.expr_infer(e, errors);
                    let outcome = self.freeform_call_infer(
                        callback_ty,
                        &[],
                        &[],
                        e.range(),
                        e.range(),
                        None,
                        errors,
                    );
                    outcome.ty
                }
                TdomValue::Type(ty, _) => ty.clone(),
                TdomValue::Str(_) => str_ty.clone(),
            };
            // The types of the spreads and callback values, in attribute order. tdom
            // passes nothing for a `None` spread, so only the rest of its type is checked.
            let computed_tys: Vec<Type> = tag
                .attrs
                .iter()
                .filter_map(|attr| match attr {
                    TdomAttr::Spread(value) => {
                        Some(self.narrow_is_not(&value_ty(value), &Type::None))
                    }
                    TdomAttr::Named(_, value @ TdomValue::Callback(_)) => Some(value_ty(value)),
                    TdomAttr::Named(..) | TdomAttr::OpaqueSpread(_) => None,
                })
                .collect();
            let mut computed_tys = computed_tys.iter();
            let children;
            let mut kws: Vec<CallKeyword> = tag
                .attrs
                .iter()
                .map(|attr| match attr {
                    TdomAttr::Named(name, value) => CallKeyword {
                        range: name.range.cover(value.range()),
                        arg: Some(name),
                        value: CallValue::Plain(match value {
                            TdomValue::Expr(e) => TypeOrExpr::Expr(e),
                            TdomValue::Callback(e) => TypeOrExpr::Type(
                                computed_tys.next().expect("one type per callback"),
                                e.range(),
                            ),
                            TdomValue::Type(ty, range) => TypeOrExpr::Type(ty, *range),
                            TdomValue::Str(range) => TypeOrExpr::Type(&str_ty, *range),
                        }),
                    },
                    TdomAttr::Spread(value) => CallKeyword {
                        range: value.range(),
                        arg: None,
                        value: CallValue::Plain(TypeOrExpr::Type(
                            computed_tys.next().expect("one type per spread"),
                            value.range(),
                        )),
                    },
                    TdomAttr::OpaqueSpread(range) => CallKeyword {
                        range: *range,
                        arg: None,
                        value: CallValue::Plain(TypeOrExpr::Type(&opaque_ty, *range)),
                    },
                })
                .collect();
            let accepts_children = match self.as_call_target(callee_ty.clone()) {
                CallTargetLookup::Ok(target) => self.accepts_children(&target),
                // The call reports that the callee is not callable.
                CallTargetLookup::Error(..) | CallTargetLookup::CircularCall(_) => false,
            };
            if accepts_children {
                children = Identifier::new(Name::new_static("children"), callee_range);
                // The empty range keeps this value out of the callee's LSP type trace.
                kws.push(CallKeyword {
                    range: callee_range,
                    arg: Some(&children),
                    value: CallValue::Plain(TypeOrExpr::Type(
                        &any_ty,
                        TextRange::empty(TextSize::new(0)),
                    )),
                });
            }
            self.freeform_call_infer(
                callee_ty,
                &[],
                &kws,
                callee_range,
                callee_range,
                None,
                errors,
            );
        }
        // Infer every other expression, including those in format specs, as the
        // caller does for a t-string without components.
        x.visit(&mut |e| {
            if !consumed.contains(&e.range()) {
                self.expr_infer(e, errors);
            }
        });
        true
    }

    /// Whether tdom passes `children` to this call target: it declares a parameter
    /// named `children` that can be passed by keyword. A union or intersection passes
    /// it if any member does.
    fn accepts_children(&self, target: &CallTarget) -> bool {
        let has_children = |sig: &Callable| {
            matches!(&sig.params, Params::List(plist) | Params::Partial(plist) if plist.items().iter().any(|p| matches!(
                p,
                Param::Pos(name, ..) | Param::KwOnly(name, ..) if name.as_str() == "children"
            )))
        };
        match target {
            CallTarget::Callable(TargetWithTParams(_, sig)) => has_children(sig),
            CallTarget::Function(TargetWithTParams(_, func))
            | CallTarget::BoundMethod(_, TargetWithTParams(_, func)) => {
                has_children(&func.signature)
            }
            CallTarget::FunctionOverload(funcs, _)
            | CallTarget::BoundMethodOverload(_, funcs, _) => funcs
                .iter()
                .any(|TargetWithTParams(_, func)| has_children(&func.signature)),
            CallTarget::Class(cls, ..) => self
                .constructor_to_callable(cls)
                .toplevel_callable_signatures()
                .any(|(sig, _)| has_children(sig)),
            CallTarget::Union(targets) => targets.iter().any(|t| self.accepts_children(t)),
            CallTarget::Intersect(members) => {
                members.iter().any(|m| self.accepts_children(&m.target))
            }
            CallTarget::TypedDict(_) | CallTarget::Any(_) | CallTarget::Never(_) => false,
        }
    }
}

/// One unit of a t-string scanned as HTML: a byte of literal text with its source
/// range, or an interpolation.
enum HtmlAtom<'a> {
    Ch(u8, TextRange),
    Hole(&'a InterpolatedElement),
}

impl Ranged for HtmlAtom<'_> {
    fn range(&self) -> TextRange {
        match self {
            HtmlAtom::Ch(_, range) => *range,
            HtmlAtom::Hole(interp) => interp.range,
        }
    }
}

/// The elements whose content is text up to their end tag, as tdom parses them.
const RAW_TEXT_ELEMENTS: [&[u8]; 4] = [b"script", b"style", b"textarea", b"title"];

/// Whether `atoms` starts with the ASCII text `text`, ignoring case.
fn starts_with_ignore_case(atoms: &[HtmlAtom], text: &[u8]) -> bool {
    atoms.len() >= text.len()
        && atoms
            .iter()
            .zip(text)
            .all(|(a, t)| matches!(a, HtmlAtom::Ch(c, _) if c.eq_ignore_ascii_case(t)))
}

/// The value tdom passes for a lone interpolation: the object as-is, the result of
/// calling it for the `callback` format spec, or a `str` for any other conversion or
/// format spec. An interpolation whose value is passed as-is or called is consumed.
fn hole_value<'a>(
    interp: &'a InterpolatedElement,
    consumed: &mut SmallSet<TextRange>,
) -> TdomValue<'a> {
    let is_callback = interp.format_spec.as_ref().is_some_and(|spec| {
        matches!(&*spec.elements, [InterpolatedStringElement::Literal(lit)] if &*lit.value == "callback")
    });
    match (interp.conversion, &interp.format_spec) {
        (ConversionFlag::None, None) => {
            consumed.insert(interp.expression.range());
            TdomValue::Expr(&interp.expression)
        }
        (ConversionFlag::None, Some(_)) if is_callback => {
            consumed.insert(interp.expression.range());
            TdomValue::Callback(&interp.expression)
        }
        _ => TdomValue::Str(interp.range),
    }
}

/// Scan a t-string as HTML and return its component tags, including nested and
/// sibling ones, plus the ranges of the expressions they consume (callees and the
/// interpolations that `hole_value` consumes). Returns `None` when there is no
/// component.
///
/// As in HTML, `<` starts a tag only when it is immediately followed by `/`, `!`,
/// an ASCII letter, or an interpolation; otherwise it is text. Comments and the
/// content of a `<script>`, `<style>`, `<textarea>` or `<title>` element are text.
fn parse_components(x: &ExprTString) -> Option<(Vec<TdomTag<'_>>, SmallSet<TextRange>)> {
    let mut atoms: Vec<HtmlAtom> = Vec::new();
    for e in x.value.elements() {
        match e {
            InterpolatedStringElement::Literal(lit) => {
                // When the decoded text is as long as its source, the literal has no
                // escapes (such as `\n` or `{{`), so byte `j` is at `start + j`. Otherwise
                // decoded and source offsets differ, and each byte gets the literal's range.
                let exact = lit.value.len() == lit.range.len().to_usize();
                for (j, &byte) in lit.value.as_bytes().iter().enumerate() {
                    let range = if exact {
                        let offset = TextSize::try_from(j).expect("a literal fits in TextSize");
                        TextRange::at(lit.range.start() + offset, 1.into())
                    } else {
                        lit.range
                    };
                    atoms.push(HtmlAtom::Ch(byte, range));
                }
            }
            InterpolatedStringElement::Interpolation(interp) => {
                atoms.push(HtmlAtom::Hole(interp));
            }
        }
    }

    let mut tags: Vec<TdomTag> = Vec::new();
    let mut consumed: SmallSet<TextRange> = SmallSet::new();
    let mut k = 0;
    while k < atoms.len() {
        if !matches!(atoms[k], HtmlAtom::Ch(b'<', _)) {
            k += 1;
            continue;
        }
        match atoms.get(k + 1) {
            Some(HtmlAtom::Hole(callee)) => {
                consumed.insert(callee.expression.range());
                let (tag, next_k) = parse_tag(&atoms, k + 2, &callee.expression, &mut consumed);
                tags.push(tag);
                k = next_k;
            }
            // A comment may contain `>`, so skip to its `-->`.
            Some(HtmlAtom::Ch(b'!', _)) if starts_with_ignore_case(&atoms[k..], b"<!--") => {
                k += 4;
                while k < atoms.len() && !starts_with_ignore_case(&atoms[k..], b"-->") {
                    k += 1;
                }
                k += 3;
            }
            // A close tag or a plain element: skip to its `>`. Interpolations inside
            // a plain element, as in `<div title={x}>`, stay unconsumed.
            Some(HtmlAtom::Ch(c, _)) if *c == b'/' || c.is_ascii_alphabetic() || *c == b'!' => {
                let raw_text = RAW_TEXT_ELEMENTS.iter().find(|name| {
                    starts_with_ignore_case(&atoms[k + 1..], name)
                        && !matches!(atoms.get(k + 1 + name.len()), Some(HtmlAtom::Ch(c, _)) if c.is_ascii_alphanumeric())
                });
                k += 1;
                while k < atoms.len() && !matches!(atoms[k], HtmlAtom::Ch(b'>', _)) {
                    k += 1;
                }
                k += 1;
                // Skip a raw-text element's content up to its end tag, which the next
                // iteration skips as a close tag.
                if let Some(name) = raw_text {
                    while k < atoms.len()
                        && !(matches!(atoms[k], HtmlAtom::Ch(b'<', _))
                            && matches!(atoms.get(k + 1), Some(HtmlAtom::Ch(b'/', _)))
                            && starts_with_ignore_case(&atoms[k + 2..], name))
                    {
                        k += 1;
                    }
                }
            }
            _ => {
                k += 1;
            }
        }
    }

    if tags.is_empty() {
        None
    } else {
        Some((tags, consumed))
    }
}

/// Parse the attributes of one component tag, starting just after its callee.
/// Returns the tag and the index of the atom after the tag's closing `>`.
fn parse_tag<'a>(
    atoms: &[HtmlAtom<'a>],
    mut k: usize,
    callee: &'a Expr,
    consumed: &mut SmallSet<TextRange>,
) -> (TdomTag<'a>, usize) {
    let is_ws =
        |a: Option<&HtmlAtom>| matches!(a, Some(HtmlAtom::Ch(c, _)) if c.is_ascii_whitespace());
    // The source range covered by `atoms[from..to]`, which must be non-empty.
    let span = |from: usize, to: usize| atoms[from].range().cover(atoms[to - 1].range());
    // Text runs end at ASCII delimiters or interpolations, so they are whole UTF-8.
    let decode = |bytes: Vec<u8>| {
        String::from_utf8(bytes).expect("text runs end only at ASCII bytes or interpolations")
    };
    let mut attrs: Vec<TdomAttr> = Vec::new();
    loop {
        while is_ws(atoms.get(k)) {
            k += 1;
        }
        match atoms.get(k) {
            None => break,
            Some(HtmlAtom::Ch(b'>', _)) => {
                k += 1;
                break;
            }
            Some(HtmlAtom::Ch(b'/', _)) => {
                // Self-closing `/>`.
                k += 1;
                if matches!(atoms.get(k), Some(HtmlAtom::Ch(b'>', _))) {
                    k += 1;
                }
                break;
            }
            Some(HtmlAtom::Hole(interp)) => {
                attrs.push(TdomAttr::Spread(hole_value(interp, consumed)));
                k += 1;
            }
            Some(HtmlAtom::Ch(..)) => {
                // As in HTML, a name runs until whitespace, a quote, `>`, `/` or `=`.
                let name_start = k;
                let mut name = Vec::new();
                while let Some(HtmlAtom::Ch(c, _)) = atoms.get(k)
                    && !(c.is_ascii_whitespace() || matches!(c, b'"' | b'\'' | b'>' | b'/' | b'='))
                {
                    name.push(*c);
                    k += 1;
                }
                if name.is_empty() {
                    // A character that cannot start a name: skip to the end of the tag.
                    while k < atoms.len() && !matches!(atoms[k], HtmlAtom::Ch(b'>', _)) {
                        k += 1;
                    }
                    k += 1;
                    break;
                }
                let name_range = span(name_start, k);
                // tdom lowercases a name and converts it from kebab-case before matching
                // parameters.
                let name = Identifier::new(
                    Name::new(decode(name).to_lowercase().replace('-', "_")),
                    name_range,
                );
                while is_ws(atoms.get(k)) {
                    k += 1;
                }
                if !matches!(atoms.get(k), Some(HtmlAtom::Ch(b'=', _))) {
                    // A bare flag, as in `disabled`, passes `True`.
                    let value = TdomValue::Type(Lit::Bool(true).to_implicit_type(), name_range);
                    attrs.push(TdomAttr::Named(name, value));
                    continue;
                }
                k += 1;
                while is_ws(atoms.get(k)) {
                    k += 1;
                }
                // As in HTML, a quoted value runs to its closing quote and an unquoted
                // value runs until whitespace or `>`.
                let quote_start = k;
                let quote = match atoms.get(k) {
                    Some(HtmlAtom::Ch(q @ (b'"' | b'\''), _)) => {
                        k += 1;
                        Some(*q)
                    }
                    _ => None,
                };
                let ends_value = |c: u8| match quote {
                    Some(q) => c == q,
                    None => c.is_ascii_whitespace() || c == b'>',
                };
                let value_start = k;
                while let Some(atom) = atoms.get(k)
                    && !matches!(atom, HtmlAtom::Ch(c, _) if ends_value(*c))
                {
                    k += 1;
                }
                let run = &atoms[value_start..k];
                if quote.is_some() && k < atoms.len() {
                    k += 1;
                }
                let range = if quote.is_some() {
                    span(quote_start, k)
                } else if k > value_start {
                    span(value_start, k)
                } else {
                    // An empty unquoted value (`count=>`) has no text of its own.
                    name_range
                };
                let text: Vec<u8> = run
                    .iter()
                    .filter_map(|atom| match atom {
                        HtmlAtom::Ch(c, _) => Some(*c),
                        HtmlAtom::Hole(..) => None,
                    })
                    .collect();
                let value = match (name.id.as_str(), run) {
                    // tdom turns a `class` or `style` value into a `str`, merging a repeated
                    // one into the first, and expands a `data` or `aria` mapping into
                    // attributes. Their interpolations stay unconsumed.
                    ("class" | "style", _) => {
                        if attrs
                            .iter()
                            .any(|a| matches!(a, TdomAttr::Named(n, _) if n.id == name.id))
                        {
                            continue;
                        }
                        TdomValue::Str(range)
                    }
                    ("data" | "aria", [HtmlAtom::Hole(_)]) => {
                        attrs.push(TdomAttr::OpaqueSpread(name_range.cover(range)));
                        continue;
                    }
                    (_, [HtmlAtom::Hole(interp)]) => hole_value(interp, consumed),
                    // Text with interpolations, which stay unconsumed, joins into a `str`.
                    // tdom also decodes character references such as `&amp;`, so text with
                    // `&` is known only to be a `str`.
                    _ if text.len() < run.len() || text.contains(&b'&') => TdomValue::Str(range),
                    _ => TdomValue::Type(Lit::Str(decode(text).into()).to_implicit_type(), range),
                };
                attrs.push(TdomAttr::Named(name, value));
            }
        }
    }
    (TdomTag { callee, attrs }, k)
}

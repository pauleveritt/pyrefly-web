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
//!   spread, a `callback` value, or a lone attribute value. The caller infers every
//!   other expression exactly once.
//! - tdom decides each parameter name, and whether to pass the tag's content as a
//!   `Template` named `children`, from the callable's named parameters. A union
//!   callee is therefore called once per member.
//! - The call machinery indexes a keyword's name as a reference to the parameter
//!   it names. Only an attribute name with an exact source range is passed as a
//!   named keyword. Any other attribute, and the `children` that tdom adds, is
//!   passed in a `**` mapping of its own, which is not indexed.

use pyrefly_config::error_kind::ErrorKind;
use pyrefly_types::callable::Callable;
use pyrefly_types::callable::Param;
use pyrefly_types::callable::Params;
use pyrefly_types::literal::Lit;
use pyrefly_types::typed_dict::AnonymousTypedDictInner;
use pyrefly_types::typed_dict::TypedDictField;
use pyrefly_types::types::Type;
use pyrefly_util::owner::Owner;
use ruff_python_ast::ConversionFlag;
use ruff_python_ast::Expr;
use ruff_python_ast::ExprTString;
use ruff_python_ast::Identifier;
use ruff_python_ast::InterpolatedElement;
use ruff_python_ast::InterpolatedStringElement;
use ruff_python_ast::InterpolatedStringFormatSpec;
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
use crate::alt::callable::CallWithTypes;
use crate::alt::expr::TypeOrExpr;
use crate::error::collector::ErrorCollector;

/// A component invocation `<{callee} ...>` found in a t-string.
struct TdomTag<'a> {
    callee: &'a Expr,
    attrs: Vec<TdomAttr<'a>>,
}

/// The name of an attribute, lowercased as tdom does, with its source range.
struct TdomName {
    name: Name,
    range: TextRange,
    /// Whether `range` is exactly the name's text. It is not when the literal text
    /// around the name has an escape, which gives every byte the literal's range.
    exact: bool,
}

/// One attribute of a component tag.
enum TdomAttr<'a> {
    /// `name=value` or a bare `name`.
    Named(TdomName, TdomValue<'a>),
    /// An interpolation in attribute-name position, as in `<{Comp} {attrs}>`, with the
    /// value tdom computes from it. tdom passes the items of a mapping as keyword
    /// arguments, and nothing for `None`.
    Spread(TdomValue<'a>),
    /// A `data` or `aria` attribute whose value is an interpolation, with the
    /// attribute's range. tdom expands the mapping into `data-*` or `aria-*`
    /// attributes, whose names are not known statically.
    OpaqueSpread(TextRange),
    /// An attribute named `children`, with its name's range. tdom rejects it because
    /// it would clash with the content. Its value is not consumed.
    Children(TextRange),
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
    /// imports tdom. Returns the ranges of the expressions inferred here; the caller
    /// infers every other expression in the t-string.
    pub(crate) fn check_tdom_components(
        &self,
        x: &ExprTString,
        errors: &ErrorCollector,
    ) -> SmallSet<TextRange> {
        // Before Python 3.14 there is no `Template`, and a t-string is an error.
        let (true, Some(template)) = (self.bindings().imports_tdom(), self.stdlib.template())
        else {
            return SmallSet::new();
        };
        let (tags, consumed) = parse_components(x);
        let template_ty = self.heap.mk_class_type(template.clone());
        let str_ty = self.heap.mk_class_type(self.stdlib.str().clone());
        let opaque_ty = self.heap.mk_class_type(
            self.stdlib
                .dict(str_ty.clone(), self.heap.mk_any_explicit()),
        );
        // Owns the types computed from interpolations, which the call values borrow.
        let computed: Owner<Type> = Owner::new();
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
            // Each attribute's name, `None` for a mapping, and the value passed for it.
            let attrs: Vec<(Option<&TdomName>, CallValue)> = tag
                .attrs
                .iter()
                .filter_map(|attr| match attr {
                    TdomAttr::Named(name, value) => Some((
                        Some(name),
                        CallValue::Plain(match value {
                            TdomValue::Expr(e) => TypeOrExpr::Expr(e),
                            TdomValue::Callback(e) => {
                                TypeOrExpr::Type(computed.push(value_ty(value)), e.range())
                            }
                            TdomValue::Type(ty, range) => TypeOrExpr::Type(ty, *range),
                            TdomValue::Str(range) => TypeOrExpr::Type(&str_ty, *range),
                        }),
                    )),
                    // tdom passes nothing for a `None` spread, so only the rest of its type
                    // is checked.
                    TdomAttr::Spread(value) => Some((
                        None,
                        CallValue::Plain(TypeOrExpr::Type(
                            computed.push(self.narrow_is_not(&value_ty(value), &Type::None)),
                            value.range(),
                        )),
                    )),
                    TdomAttr::OpaqueSpread(range) => {
                        Some((None, CallValue::Plain(TypeOrExpr::Type(&opaque_ty, *range))))
                    }
                    TdomAttr::Children(range) => {
                        self.error(
                            errors,
                            *range,
                            ErrorKind::UnexpectedKeyword,
                            "`children` cannot be an attribute: tdom passes a component's \
                             content as `children`"
                                .to_owned(),
                        );
                        None
                    }
                })
                .collect();
            match self.as_call_target(callee_ty) {
                CallTargetLookup::Ok(target) => {
                    self.report_call_deprecation(&target, callee_range, errors, None);
                    self.call_component(*target, &attrs, &template_ty, callee_range, errors);
                }
                // A t-string in a module that imports tdom need not be HTML, as in
                // `t"a <{limit}"`, so a callee that cannot be called is not a component.
                CallTargetLookup::Error(..) | CallTargetLookup::CircularCall(_) => {
                    for (_, value) in &attrs {
                        value.infer(self, errors);
                    }
                }
            }
        }
        consumed
    }

    /// Call a component's target with the arguments from its tag, adding `children`
    /// when tdom passes it. tdom decides each parameter name and `children` for each
    /// callable, so each member of a union is called on its own, with the values
    /// inferred once.
    fn call_component<'v>(
        &self,
        target: CallTarget,
        attrs: &[(Option<&TdomName>, CallValue<'v>)],
        template_ty: &Type,
        range: TextRange,
        errors: &ErrorCollector,
    ) {
        if let CallTarget::Union(targets) = target {
            let call = CallWithTypes::new();
            let attrs: Vec<_> = attrs
                .iter()
                .map(|(name, value)| (*name, call.call_value(*value, name.is_none(), self, errors)))
                .collect();
            for target in targets {
                self.call_component(target, &attrs, template_ty, range, errors);
            }
            return;
        }
        let mut params = SmallSet::new();
        self.collect_named_params(&target, &mut params);
        let names: Owner<Identifier> = Owner::new();
        let mappings: Owner<Type> = Owner::new();
        // A keyword passed in a `**` mapping of its own, which is not indexed.
        let mapping_keyword = |name: Name, ty: Type, range: TextRange| CallKeyword {
            range,
            arg: None,
            value: CallValue::Plain(TypeOrExpr::Type(
                mappings.push(self.heap.mk_anonymous_typed_dict(AnonymousTypedDictInner {
                    fields: vec![(
                        name,
                        TypedDictField {
                            ty,
                            required: true,
                            read_only_reason: None,
                        },
                    )],
                })),
                range,
            )),
        };
        let mut kws: Vec<CallKeyword> = attrs
            .iter()
            .map(|(name, value)| {
                let Some(name) = name else {
                    return CallKeyword {
                        range: value.range(),
                        arg: None,
                        value: *value,
                    };
                };
                // tdom converts a name to snake_case only to match a named parameter, and
                // passes any other name to `**kwargs` as written.
                let snake = Name::new(name.name.replace('-', "_"));
                let id = if params.contains(&snake) {
                    snake
                } else {
                    name.name.clone()
                };
                let range = name.range.cover(value.range());
                if name.exact {
                    CallKeyword {
                        range,
                        arg: Some(names.push(Identifier::new(id, name.range))),
                        value: *value,
                    }
                } else {
                    mapping_keyword(id, value.infer(self, errors), range)
                }
            })
            .collect();
        if params.contains("children") {
            kws.push(mapping_keyword(
                Name::new_static("children"),
                template_ty.clone(),
                range,
            ));
        }
        self.call_infer_with_callee_range(
            target,
            &[],
            &kws,
            range,
            Some(range),
            errors,
            errors,
            errors,
            None,
            None,
            None,
        );
    }

    /// Add the parameters of a call target that tdom can pass by name, its
    /// positional-or-keyword and keyword-only parameters, to `params`. For overloads
    /// and intersections, add those of every member.
    fn collect_named_params(&self, target: &CallTarget, params: &mut SmallSet<Name>) {
        let mut add = |sig: &Callable| match &sig.params {
            Params::List(list) | Params::Partial(list) => {
                params.extend(list.items().iter().filter_map(|param| match param {
                    Param::Pos(name, ..) | Param::KwOnly(name, ..) => Some(name.clone()),
                    Param::PosOnly(..) | Param::Varargs(..) | Param::Kwargs(..) => None,
                }))
            }
            Params::Ellipsis | Params::Materialization | Params::ParamSpec(..) => {}
        };
        match target {
            CallTarget::Callable(TargetWithTParams(_, sig)) => add(sig),
            CallTarget::Function(TargetWithTParams(_, func))
            | CallTarget::BoundMethod(_, TargetWithTParams(_, func)) => add(&func.signature),
            CallTarget::FunctionOverload(funcs, _)
            | CallTarget::BoundMethodOverload(_, funcs, _) => {
                for TargetWithTParams(_, func) in funcs {
                    add(&func.signature);
                }
            }
            CallTarget::Class(cls, ..) => {
                for (sig, _) in self
                    .constructor_to_callable(cls)
                    .toplevel_callable_signatures()
                {
                    add(sig);
                }
            }
            // `call_component` splits a union callee, but an intersection may have a
            // union member.
            CallTarget::Union(targets) => {
                for target in targets {
                    self.collect_named_params(target, params);
                }
            }
            CallTarget::Intersect(members) => {
                for member in members {
                    self.collect_named_params(&member.target, params);
                }
            }
            CallTarget::TypedDict(_) | CallTarget::Any(_) | CallTarget::Never(_) => {}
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

/// The elements whose content Python's HTML parser, which tdom uses, reads as text
/// up to their end tag.
const RAW_TEXT_ELEMENTS: [&[u8]; 8] = [
    b"script",
    b"style",
    b"xmp",
    b"iframe",
    b"noembed",
    b"noframes",
    b"textarea",
    b"title",
];

/// Whether `atoms` starts with the ASCII text `text`, ignoring case.
fn starts_with_ignore_case(atoms: &[HtmlAtom], text: &[u8]) -> bool {
    atoms.len() >= text.len()
        && atoms
            .iter()
            .zip(text)
            .all(|(a, t)| matches!(a, HtmlAtom::Ch(c, _) if c.eq_ignore_ascii_case(t)))
}

/// Whether `atoms` starts with the tag name `name`, ignoring case. As in HTML, a tag
/// name ends at whitespace, `/` or `>`.
fn starts_with_tag_name(atoms: &[HtmlAtom], name: &[u8]) -> bool {
    starts_with_ignore_case(atoms, name)
        && matches!(
            atoms.get(name.len()),
            Some(HtmlAtom::Ch(c, _)) if c.is_ascii_whitespace() || matches!(c, b'/' | b'>')
        )
}

/// The index of the `>` that ends the plain tag whose content starts at `k`, or the
/// end of `atoms`. As in HTML, a `>` in a quoted attribute value does not end it.
fn plain_tag_end(atoms: &[HtmlAtom], mut k: usize) -> usize {
    let mut after_eq = false;
    while let Some(atom) = atoms.get(k) {
        match atom {
            HtmlAtom::Ch(b'>', _) => break,
            HtmlAtom::Ch(b'=', _) => after_eq = true,
            HtmlAtom::Ch(quote @ (b'"' | b'\''), _) if after_eq => {
                k += 1;
                while k < atoms.len() && !matches!(atoms[k], HtmlAtom::Ch(c, _) if c == *quote) {
                    k += 1;
                }
                after_eq = false;
            }
            HtmlAtom::Ch(c, _) if c.is_ascii_whitespace() => {}
            HtmlAtom::Ch(..) | HtmlAtom::Hole(_) => after_eq = false,
        }
        k += 1;
    }
    k
}

/// The index just past the comment whose `<!--` starts at `k`. As in Python's HTML
/// parser, a comment ends at the first `-->` or `--!>`, or else at a `>` or `->`
/// right after `<!--`.
fn comment_end(atoms: &[HtmlAtom], k: usize) -> usize {
    let start = k + 4;
    let ending_at = |i: usize, ends: [&[u8]; 2]| {
        ends.iter()
            .find(|end| starts_with_ignore_case(&atoms[i..], end))
            .map(|end| i + end.len())
    };
    (start..atoms.len())
        .find_map(|i| ending_at(i, [b"-->", b"--!>"]))
        .or_else(|| ending_at(start, [b">", b"->"]))
        .unwrap_or(atoms.len())
}

/// The value tdom passes for a lone interpolation: the object as-is, the result of
/// calling it for the `callback` format spec, or a `str` for a conversion, any other
/// non-empty format spec, or a debug specifier (`{x=}`). An interpolation whose
/// value is passed as-is or called is consumed.
fn hole_value<'a>(
    interp: &'a InterpolatedElement,
    consumed: &mut SmallSet<TextRange>,
) -> TdomValue<'a> {
    let is_callback = |spec: &InterpolatedStringFormatSpec| match &*spec.elements {
        [InterpolatedStringElement::Literal(lit)] => &*lit.value == "callback",
        _ => false,
    };
    let spec = interp
        .format_spec
        .as_deref()
        .filter(|spec| !spec.elements.is_empty());
    match (interp.conversion, spec, &interp.debug_text) {
        (ConversionFlag::None, None, None) => {
            consumed.insert(interp.expression.range());
            TdomValue::Expr(&interp.expression)
        }
        (ConversionFlag::None, Some(spec), None) if is_callback(spec) => {
            consumed.insert(interp.expression.range());
            TdomValue::Callback(&interp.expression)
        }
        _ => TdomValue::Str(interp.range),
    }
}

/// Scan a t-string as HTML and return its component tags, including nested and
/// sibling ones, plus the ranges of the expressions they consume (callees and the
/// interpolations that `hole_value` consumes).
///
/// As in HTML, `<` starts a tag only when it is immediately followed by `/`, `!`,
/// an ASCII letter, or an interpolation; otherwise it is text. Comments and the
/// content of a raw-text element such as `<script>` are text.
fn parse_components(x: &ExprTString) -> (Vec<TdomTag<'_>>, SmallSet<TextRange>) {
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
            Some(HtmlAtom::Ch(b'!', _)) if starts_with_ignore_case(&atoms[k..], b"<!--") => {
                k = comment_end(&atoms, k);
            }
            // A close tag or a plain element: skip past its `>`. Interpolations inside
            // a plain element, as in `<div title={x}>`, stay unconsumed.
            Some(HtmlAtom::Ch(c, _)) if *c == b'/' || c.is_ascii_alphabetic() || *c == b'!' => {
                let raw_text = RAW_TEXT_ELEMENTS
                    .iter()
                    .find(|name| starts_with_tag_name(&atoms[k + 1..], name));
                let gt = plain_tag_end(&atoms, k + 1);
                let self_closing = matches!(atoms.get(gt - 1), Some(HtmlAtom::Ch(b'/', _)));
                k = gt + 1;
                // Skip a raw-text element's content up to its end tag, which the next
                // iteration skips as a close tag.
                if let Some(name) = raw_text
                    && !self_closing
                {
                    while k < atoms.len()
                        && !(matches!(atoms[k], HtmlAtom::Ch(b'<', _))
                            && matches!(atoms.get(k + 1), Some(HtmlAtom::Ch(b'/', _)))
                            && starts_with_tag_name(&atoms[k + 2..], name))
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
    (tags, consumed)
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
            // `/>` closes the tag. As in HTML, any other `/` is skipped.
            Some(HtmlAtom::Ch(b'/', _)) => {
                k += 1;
                if matches!(atoms.get(k), Some(HtmlAtom::Ch(b'>', _))) {
                    k += 1;
                    break;
                }
            }
            Some(HtmlAtom::Hole(interp)) => {
                attrs.push(TdomAttr::Spread(hole_value(interp, consumed)));
                k += 1;
            }
            Some(HtmlAtom::Ch(..)) => {
                // As in HTML, a name runs until whitespace, a quote, `>`, `/` or `=`.
                let name_start = k;
                let mut name_bytes = Vec::new();
                while let Some(HtmlAtom::Ch(c, _)) = atoms.get(k)
                    && !(c.is_ascii_whitespace() || matches!(c, b'"' | b'\'' | b'>' | b'/' | b'='))
                {
                    name_bytes.push(*c);
                    k += 1;
                }
                if name_bytes.is_empty() {
                    // A character that cannot start a name: skip to the end of the tag.
                    while k < atoms.len() && !matches!(atoms[k], HtmlAtom::Ch(b'>', _)) {
                        k += 1;
                    }
                    k += 1;
                    break;
                }
                let name_range = span(name_start, k);
                let name = TdomName {
                    // An exact range has one source byte per name byte, and a literal's
                    // range is longer than its decoded text.
                    exact: name_range.len().to_usize() == name_bytes.len(),
                    name: Name::new(decode(name_bytes).to_lowercase()),
                    range: name_range,
                };
                while is_ws(atoms.get(k)) {
                    k += 1;
                }
                // The value's atoms and source range, or `None` for a bare attribute.
                let value = if matches!(atoms.get(k), Some(HtmlAtom::Ch(b'=', _))) {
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
                    Some((run, range))
                } else {
                    None
                };
                let bare = || TdomValue::Type(Lit::Bool(true).to_implicit_type(), name_range);
                let value = match (name.name.as_str(), value) {
                    ("children", _) => {
                        attrs.push(TdomAttr::Children(name_range));
                        continue;
                    }
                    // tdom turns a `class` or `style` value into a `str`, merging a repeated
                    // one into the first, and passes a bare one as `True` unless another has
                    // a value. Their interpolations stay unconsumed.
                    ("class" | "style", value) => {
                        let value = match value {
                            Some((_, range)) => TdomValue::Str(range),
                            None => bare(),
                        };
                        let first = attrs.iter_mut().find_map(|attr| match attr {
                            TdomAttr::Named(n, v) if n.name == name.name => Some(v),
                            _ => None,
                        });
                        match first {
                            // A `class` or `style` is passed as a type only when it is bare.
                            Some(first @ TdomValue::Type(..)) => *first = value,
                            Some(_) => {}
                            None => attrs.push(TdomAttr::Named(name, value)),
                        }
                        continue;
                    }
                    // A bare attribute, as in `disabled`, passes `True`.
                    (_, None) => bare(),
                    ("data" | "aria", Some(([HtmlAtom::Hole(_)], range))) => {
                        attrs.push(TdomAttr::OpaqueSpread(name_range.cover(range)));
                        continue;
                    }
                    (_, Some(([HtmlAtom::Hole(interp)], _))) => hole_value(interp, consumed),
                    (_, Some((run, range))) => {
                        let text: Vec<u8> = run
                            .iter()
                            .filter_map(|atom| match atom {
                                HtmlAtom::Ch(c, _) => Some(*c),
                                HtmlAtom::Hole(..) => None,
                            })
                            .collect();
                        // Text with interpolations, which stay unconsumed, joins into a
                        // `str`. tdom also decodes character references such as `&amp;`,
                        // so text with `&` is known only to be a `str`.
                        if text.len() < run.len() || text.contains(&b'&') {
                            TdomValue::Str(range)
                        } else {
                            TdomValue::Type(Lit::Str(decode(text).into()).to_implicit_type(), range)
                        }
                    }
                };
                attrs.push(TdomAttr::Named(name, value));
            }
        }
    }
    (TdomTag { callee, attrs }, k)
}

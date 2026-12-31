/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Type-checking for tdom HTML components and elements written in t-strings.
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
//!
//! A plain element `t'<a href={v}>'` is checked the same way, as a call to the
//! function of the same name in the schema module `tdom.intrinsics`, whose
//! `**attrs: Unpack[...]` declares the attributes the element accepts. A tag with
//! no schema entry is not checked. An attribute the schema does not declare is an
//! error, except a name that is not a Python identifier, such as `data-id`,
//! `hx-get` or `@click`, which frameworks add freely; `aria-*` names are a closed
//! set, so an undeclared one is still an error.
//!
//! An element whose `role` is written as text has its `aria-*` attributes checked
//! a second time, as a call to `role_<role>` in the same module, which declares the
//! states the role supports and requires. The element's function returns a
//! `Literal` of the states the element provides natively, which count as written.

use dupe::Dupe;
use pyrefly_config::base::TdomCheck;
use pyrefly_config::error_kind::ErrorKind;
use pyrefly_types::callable::Callable;
use pyrefly_types::callable::Param;
use pyrefly_types::callable::Params;
use pyrefly_types::class::Class;
use pyrefly_types::class::ClassType;
use pyrefly_types::function::FunctionKind;
use pyrefly_types::literal::Lit;
use pyrefly_types::typed_dict::AnonymousTypedDictInner;
use pyrefly_types::typed_dict::ExtraItems;
use pyrefly_types::typed_dict::TypedDictField;
use pyrefly_types::types::OverloadType;
use pyrefly_types::types::Type;
use pyrefly_util::owner::Owner;
use pyrefly_util::suggest::Candidate;
use pyrefly_util::suggest::best_suggestion;
use ruff_python_ast::ConversionFlag;
use ruff_python_ast::Expr;
use ruff_python_ast::ExprStringLiteral;
use ruff_python_ast::ExprTString;
use ruff_python_ast::Identifier;
use ruff_python_ast::InterpolatedElement;
use ruff_python_ast::InterpolatedStringElement;
use ruff_python_ast::InterpolatedStringFormatSpec;
use ruff_python_ast::StringFlags;
use ruff_python_ast::name::Name;
use ruff_text_size::Ranged;
use ruff_text_size::TextRange;
use ruff_text_size::TextSize;
use starlark_map::small_map::SmallMap;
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
use crate::alt::html_entities;
use crate::error::collector::ErrorCollector;
use crate::error::error::Error;

/// A start tag found in a t-string.
struct TdomTag<'a> {
    callee: TdomCallee<'a>,
    attrs: Vec<TdomAttr<'a>>,
}

/// What a start tag invokes.
enum TdomCallee<'a> {
    /// A component, as in `<{Comp} ...>`.
    Component(&'a Expr),
    /// A plain element, as in `<a ...>`: its lowercased name and the name's range.
    Element(Name, TextRange),
}

/// The name of an attribute, lowercased as tdom does, with its source range.
struct TdomName {
    name: Name,
    range: TextRange,
    /// Whether `range` is exactly the name's text. It is not when the literal text
    /// around the name has an escape, which gives every byte the literal's range.
    exact: bool,
}

/// One attribute of a tag.
enum TdomAttr<'a> {
    /// `name=value` or a bare `name`.
    Named(TdomName, TdomValue<'a>),
    /// An interpolation in attribute-name position, as in `<{Comp} {attrs}>`, with the
    /// value tdom computes from it. tdom passes the items of a mapping as keyword
    /// arguments, and nothing for `None`.
    Spread(TdomValue<'a>),
    /// A `data` or `aria` attribute of a component whose value is an interpolation,
    /// with the attribute's range. tdom expands the mapping into `data-*` or `aria-*`
    /// attributes, whose names are not known statically.
    OpaqueSpread(TextRange),
    /// An attribute named `children` of a component, with its name's range. tdom
    /// rejects it because it would clash with the content. Its value is not consumed.
    Children(TextRange),
}

/// The value tdom passes for an attribute.
pub(super) enum TdomValue<'a> {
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
    /// CSS text of a plain element's `style` attribute, as in `style="width: {w}px"`,
    /// with its source range.
    Css(Vec<HtmlAtom<'a>>, TextRange),
}

impl Ranged for TdomValue<'_> {
    fn range(&self) -> TextRange {
        match self {
            TdomValue::Expr(e) | TdomValue::Callback(e) => e.range(),
            TdomValue::Type(_, range) | TdomValue::Str(range) | TdomValue::Css(_, range) => *range,
        }
    }
}

/// An attribute that takes more keywords than this, such as `role`, is reported for
/// bad text without listing them all.
const MAX_LISTED_KEYWORDS: usize = 8;

impl<'ctx, 'answer, Ans: LookupAnswer> AnswersSolver<'ctx, 'answer, Ans> {
    /// Type-check the tags inside a t-string when tdom checking is enabled. Returns
    /// the ranges of the expressions inferred here; the caller infers every other
    /// expression in the t-string.
    pub(crate) fn check_tdom_tags(
        &self,
        x: &ExprTString,
        errors: &ErrorCollector,
    ) -> SmallSet<TextRange> {
        // Before Python 3.14 there is no `Template`, and a t-string is an error.
        let Some(template) = self.stdlib.template() else {
            return SmallSet::new();
        };
        let tdom = self.bindings().tdom();
        if tdom.check == TdomCheck::Imports && !self.bindings().imports_tdom() {
            return SmallSet::new();
        }
        let (tags, mut consumed, balanced, leading_text) = parse_tags(x);
        // In `markup` mode a t-string that is not balanced markup, or whose markup
        // follows literal prose, is not checked.
        if tdom.check == TdomCheck::Markup && (tags.is_empty() || !balanced || leading_text) {
            return SmallSet::new();
        }
        let template_ty = self.heap.mk_class_type(template.clone());
        let str_ty = self.heap.mk_class_type(self.stdlib.str().clone());
        let opaque_ty = self.heap.mk_class_type(
            self.stdlib
                .dict(str_ty.clone(), self.heap.mk_any_explicit()),
        );
        // Owns the types computed from interpolations, which the call values borrow.
        let computed: Owner<Type> = Owner::new();
        for tag in &tags {
            match &tag.callee {
                TdomCallee::Component(callee) => {
                    let callee_ty = self.expr_infer(callee, errors);
                    let callee_range = callee.range();
                    let attrs =
                        self.call_values(tag.attrs.iter(), &computed, &str_ty, &opaque_ty, errors);
                    match self.as_call_target(callee_ty) {
                        CallTargetLookup::Ok(target) => {
                            self.report_call_deprecation(&target, callee_range, errors, None);
                            self.call_component(
                                *target,
                                &attrs,
                                &template_ty,
                                callee_range,
                                errors,
                            );
                        }
                        // A t-string in a module that imports tdom need not be HTML, as in
                        // `t"a <{limit}"`, so a callee that cannot be called is not a
                        // component.
                        CallTargetLookup::Error(..) | CallTargetLookup::CircularCall(_) => {
                            for (_, value) in &attrs {
                                value.infer(self, errors);
                            }
                        }
                    }
                }
                TdomCallee::Element(name, range) => {
                    // A `style` whose CSS is known statically is checked as CSS on
                    // balanced markup, on any plain element.
                    let css = if balanced { self.css_schema() } else { None };
                    let mut rest = Vec::new();
                    for attr in &tag.attrs {
                        let checked = match (&css, attr) {
                            (Some(css), TdomAttr::Named(name, value)) if name.name == "style" => {
                                self.check_style(css, value, &mut consumed, errors)
                            }
                            _ => false,
                        };
                        if !checked {
                            rest.push(attr);
                        }
                    }
                    let attrs =
                        self.call_values(rest.into_iter(), &computed, &str_ty, &opaque_ty, errors);
                    // tdom rejects a t-string whose tags do not balance, so such a
                    // t-string is text rather than markup, as in `t"x <a AND {n}> 3"`.
                    if !(balanced && self.check_element(name, *range, &attrs, &opaque_ty, errors)) {
                        for (_, value) in &attrs {
                            value.infer(self, errors);
                        }
                    }
                }
            }
        }
        consumed
    }

    /// The name of each attribute of a tag, `None` for a mapping, with the value passed
    /// for it. The values tdom computes, of spreads and `callback`s, are inferred here
    /// and owned by `computed`.
    fn call_values<'v>(
        &self,
        attrs: impl Iterator<Item = &'v TdomAttr<'v>>,
        computed: &'v Owner<Type>,
        str_ty: &'v Type,
        opaque_ty: &'v Type,
        errors: &ErrorCollector,
    ) -> Vec<(Option<&'v TdomName>, CallValue<'v>)> {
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
            TdomValue::Str(_) | TdomValue::Css(..) => str_ty.clone(),
        };
        attrs
            .filter_map(|attr| match attr {
                TdomAttr::Named(name, value) => Some((
                    Some(name),
                    CallValue::Plain(match value {
                        TdomValue::Expr(e) => TypeOrExpr::Expr(e),
                        TdomValue::Callback(e) => {
                            TypeOrExpr::Type(computed.push(value_ty(value)), e.range())
                        }
                        TdomValue::Type(ty, range) => TypeOrExpr::Type(ty, *range),
                        TdomValue::Str(range) | TdomValue::Css(_, range) => {
                            TypeOrExpr::Type(str_ty, *range)
                        }
                    }),
                )),
                // tdom passes nothing for a `None` spread, so only the rest of its type is
                // checked.
                TdomAttr::Spread(value) => Some((
                    None,
                    CallValue::Plain(TypeOrExpr::Type(
                        computed.push(self.narrow_is_not(&value_ty(value), &Type::None)),
                        value.range(),
                    )),
                )),
                TdomAttr::OpaqueSpread(range) => {
                    Some((None, CallValue::Plain(TypeOrExpr::Type(opaque_ty, *range))))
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
            .collect()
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
        if self.component_has_varargs(&target) {
            self.error(
                errors,
                range,
                ErrorKind::BadArgumentType,
                "Component callable cannot have required positional arguments".to_owned(),
            );
        }
        let mut params = SmallSet::new();
        self.collect_named_params(&target, &mut params);
        let names: Owner<Identifier> = Owner::new();
        let mappings: Owner<Type> = Owner::new();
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
                    self.mapping_keyword(&mappings, id, value.infer(self, errors), range)
                }
            })
            .collect();
        if params.contains("children") {
            kws.push(self.mapping_keyword(
                &mappings,
                Name::new_static("children"),
                template_ty.clone(),
                range,
            ));
        }
        let class_target = matches!(&target, CallTarget::Class(..));
        let outcome = self.call_infer_with_callee_range(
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
        let bad_return = outcome.ty.as_unions().iter().any(|member| {
            !(member.is_any()
                || member.is_never()
                || self.is_subset_eq(member, template_ty)
                || matches!(self.as_call_target(member.clone()), CallTargetLookup::Ok(_)))
        });
        if bad_return && !class_target {
            self.error(
                errors,
                range,
                ErrorKind::BadReturn,
                format!(
                    "Component returns `{}`, but tdom requires a `Template` or callable",
                    self.display(outcome.ty)
                ),
            );
        }
    }

    /// Whether any callable `target` accepts `*args`, which tdom rejects for
    /// components ("required positional arguments").
    fn component_has_varargs(&self, target: &CallTarget) -> bool {
        let has = |sig: &Callable| match &sig.params {
            Params::List(list) | Params::Partial(list) => list
                .items()
                .iter()
                .any(|param| matches!(param, Param::Varargs(..))),
            _ => false,
        };
        match target {
            CallTarget::Callable(TargetWithTParams(_, sig)) => has(sig),
            CallTarget::Function(TargetWithTParams(_, func))
            | CallTarget::BoundMethod(_, TargetWithTParams(_, func)) => has(&func.signature),
            CallTarget::FunctionOverload(funcs, _)
            | CallTarget::BoundMethodOverload(_, funcs, _) => funcs
                .iter()
                .any(|TargetWithTParams(_, f)| has(&f.signature)),
            CallTarget::Class(cls, ..) => self
                .constructor_to_callable(cls)
                .toplevel_callable_signatures()
                .any(|(sig, _)| has(sig)),
            CallTarget::Union(targets) => targets
                .iter()
                .any(|target| self.component_has_varargs(target)),
            CallTarget::Intersect(members) => members
                .iter()
                .any(|member| self.component_has_varargs(&member.target)),
            CallTarget::TypedDict(_) | CallTarget::Any(_) | CallTarget::Never(_) => false,
        }
    }

    /// A keyword passed in a `**` mapping of its own, which the call does not index as
    /// a reference to the parameter it sets.
    fn mapping_keyword<'m>(
        &self,
        mappings: &'m Owner<Type>,
        name: Name,
        ty: Type,
        range: TextRange,
    ) -> CallKeyword<'m> {
        CallKeyword {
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
        }
    }

    /// Check a plain element `<tag ...>` as a keyword call of the function of the same
    /// name in `tdom.intrinsics`. Returns `false`, having inferred nothing, if there is
    /// no such function.
    fn check_element(
        &self,
        tag: &Name,
        tag_range: TextRange,
        attrs: &[(Option<&TdomName>, CallValue)],
        opaque_ty: &Type,
        errors: &ErrorCollector,
    ) -> bool {
        // `del` is the only element named like a Python keyword.
        let export = if tag == "del" {
            Name::new_static("del_")
        } else {
            tag.clone()
        };
        let Some(schema) = self.try_get_from_export(self.bindings().tdom().intrinsics, export)
        else {
            return false;
        };
        let Some((typed_dicts, kind)) = self.schema_attrs(schema) else {
            return false;
        };
        let declared = |name: &Name| self.schema_declares(&typed_dicts, name);
        // The call's errors name the schema function, so reword them to name the tag.
        // tdom lets a written attribute override a spread's key, and a spread's other
        // keys are its normal use, so errors about either do not apply.
        let function = format!("function `{}`", kind.format(self, self.module().name()));
        let element = format!("`<{tag}>`");
        // A `role` given by an interpolation is checked like literal text when its
        // inferred type is one literal role, so its permitted roles and role states
        // are checked. Infer each such value here once and pass the type to the call.
        let role_types: Owner<Type> = Owner::new();
        let typed_attrs: Vec<(Option<&TdomName>, CallValue)> = attrs
            .iter()
            .map(|(name, value)| {
                let (name, value) = (*name, *value);
                match (name, value) {
                    (Some(n), CallValue::Plain(TypeOrExpr::Expr(expr))) if n.name == "role" => {
                        let ty = role_types.push(self.expr_infer(expr, errors));
                        (
                            Some(n),
                            CallValue::Plain(TypeOrExpr::Type(ty, expr.range())),
                        )
                    }
                    _ => (name, value),
                }
            })
            .collect();
        let attrs = typed_attrs.as_slice();
        // The attributes written as text, by the range a bad value is reported at. A
        // literal that holds an escape gives every byte the literal's range, so two
        // attributes can share a range, and then neither of them may be named.
        // A literal `role` fallback list such as "switch checkbox" is typed in the
        // call by its first role, which also drives the primary role's checks.
        let mut texts: SmallMap<TextRange, (&Name, &str)> = SmallMap::new();
        let mut shared: SmallSet<TextRange> = SmallSet::new();
        let mut value_ranges: SmallSet<TextRange> = SmallSet::new();
        for (name, value) in attrs {
            let Some(name) = name.as_ref() else {
                continue;
            };
            let CallValue::Plain(TypeOrExpr::Type(lit_ty, range)) = value else {
                continue;
            };
            if !value_ranges.insert(*range) {
                shared.insert(*range);
            }
            let Type::Literal(lit) = lit_ty else {
                continue;
            };
            let Lit::Str(text) = &lit.value else {
                continue;
            };
            let text = if name.name == "role"
                && let Some(tokens) = role_fallback_tokens(value)
            {
                tokens[0]
            } else {
                text.as_str()
            };
            if texts.insert(*range, (&name.name, text)).is_some() {
                shared.insert(*range);
            }
        }
        // Text that is not one of an attribute's many keywords is reported without the
        // list, with the nearest keyword. `None` if the attribute takes few keywords.
        let shorten = |e: &Error| {
            if shared.contains(&e.range()) {
                return None;
            }
            let (name, text) = texts.get(&e.range())?;
            let field = typed_dicts
                .iter()
                .find_map(|td| self.typed_dict_field(td, name))?;
            let keywords: Vec<Name> = field
                .ty
                .as_unions()
                .iter()
                .filter_map(|ty| match ty {
                    Type::Literal(lit) => match &lit.value {
                        Lit::Str(keyword) => Some(Name::new(keyword.as_str())),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            if keywords.len() <= MAX_LISTED_KEYWORDS {
                return None;
            }
            let nearest = best_suggestion(
                &Name::new(text),
                keywords.iter().map(|k| Candidate::measured(k, 0)),
            );
            let some = keywords[..3]
                .iter()
                .map(|k| format!("`{k}`"))
                .collect::<Vec<_>>();
            errors
                .error_builder(
                    e.range(),
                    ErrorKind::BadArgumentType,
                    format!("`{text}` is not a valid `{name}` on `<{tag}>`"),
                )
                .with_detail_from(|| Some(format!("Did you mean `{}`?", nearest?)))
                .with_detail(format!(
                    "`{name}` takes one of {} keywords, such as {}",
                    keywords.len(),
                    some.join(", ")
                ))
                .emit();
            Some(())
        };
        let overload_sigs: Vec<Type> = match schema {
            Type::Overload(overload) => overload
                .signatures
                .iter()
                .map(|sig| sig.as_type())
                .collect(),
            _ => Vec::new(),
        };
        let is_kept_error = |e: &Error| {
            !matches!(
                e.error_kind(),
                ErrorKind::BadKeywordArgument
                    | ErrorKind::PotentialBadKeywordArgument
                    | ErrorKind::OpenUnpacking
            )
        };
        let extend_kept = |source: ErrorCollector| {
            errors.extend_filter_map(source, |e| {
                if !is_kept_error(&e) {
                    None
                } else if let ErrorKind::BadArgumentType = e.error_kind()
                    && shorten(&e).is_some()
                {
                    None
                } else {
                    Some(e.with_message_replaced(&function, &element))
                }
            });
        };
        // Infer attribute expressions once and pass their types to the schema
        // calls, keeping expression diagnostics separate from schema errors.
        let call_types: Owner<Type> = Owner::new();
        let check = |kws: &[CallKeyword], closed_keys: &[(Name, TextRange)]| {
            let expr_errors = ErrorCollector::new(self.module().dupe(), errors.style());
            let typed_kws: Vec<CallKeyword> = kws
                .iter()
                .map(|kw| {
                    let ty = call_types.push(kw.value.infer(self, &expr_errors));
                    CallKeyword {
                        range: kw.range,
                        arg: kw.arg,
                        value: CallValue::Plain(TypeOrExpr::Type(ty, kw.value.range())),
                    }
                })
                .collect();
            errors.extend(expr_errors);
            let call_errors = ErrorCollector::new(self.module().dupe(), errors.style());
            let returned = self.freeform_call_infer(
                schema.clone(),
                &[],
                &typed_kws,
                tag_range,
                tag_range,
                None,
                &call_errors,
            );
            let main_diag = call_errors.finish();
            let overload_failed = overload_sigs.len() > 1
                && main_diag
                    .iter()
                    .any(|e| e.error_kind() == ErrorKind::NoMatchingOverload);
            if overload_sigs.len() > 1 && (overload_failed || !closed_keys.is_empty()) {
                let mut best: Option<(ErrorCollector, Vec<(Name, TextRange)>, Type)> = None;
                for (i, sig_ty) in overload_sigs.iter().enumerate() {
                    let attempt = ErrorCollector::new(self.module().dupe(), errors.style());
                    let outcome = self.freeform_call_infer(
                        sig_ty.clone(),
                        &[],
                        &typed_kws,
                        tag_range,
                        tag_range,
                        None,
                        &attempt,
                    );
                    let value_errors = ErrorCollector::new(self.module().dupe(), errors.style());
                    value_errors.extend_filtered(attempt, is_kept_error);
                    let undeclared: Vec<(Name, TextRange)> = closed_keys
                        .iter()
                        .filter(|(key, _)| {
                            typed_dicts.get(i).is_some_and(|td| {
                                !self.schema_declares(std::slice::from_ref(td), key)
                            })
                        })
                        .cloned()
                        .collect();
                    let count = value_errors.len() + undeclared.len();
                    if count == 0 {
                        return outcome.ty;
                    }
                    if best.as_ref().is_none_or(|b| count < b.0.len() + b.1.len()) {
                        best = Some((value_errors, undeclared, outcome.ty));
                    }
                }
                if let Some((chosen_errors, chosen_undeclared, chosen_ty)) = best {
                    extend_kept(chosen_errors);
                    for (key, range) in chosen_undeclared {
                        errors
                            .error_builder(
                                range,
                                ErrorKind::UnexpectedKeyword,
                                format!("Unexpected keyword argument `{key}` in `<{tag}>`"),
                            )
                            .emit();
                    }
                    return chosen_ty;
                }
            }
            let replayed = ErrorCollector::new(self.module().dupe(), errors.style());
            main_diag.replay(&replayed);
            extend_kept(replayed);
            returned.ty
        };
        let names: Owner<Identifier> = Owner::new();
        let mappings: Owner<Type> = Owner::new();
        let mut kws: Vec<CallKeyword> = Vec::new();
        let mut closed_keys: Vec<(Name, TextRange)> = Vec::new();
        let named_keys: SmallSet<Name> = attrs
            .iter()
            .filter_map(|(name, _)| name.map(|n| n.name.clone()))
            .collect();
        // Spreads with exact closed fields report their own unknown keys; single
        // closed class TypedDicts also pass each declared field via `mapping_keyword`.
        for (name, value) in attrs {
            if name.is_some() {
                continue;
            }
            let ty = mappings.push(value.infer(self, errors));
            let range = value.range();
            if ty.is_never() {
                continue;
            }
            let members = ty.as_unions();
            let mut member_info: Vec<(Vec<Name>, bool, bool)> = Vec::new();
            let mut all_typed_dict = !members.is_empty();
            for member in members {
                match member {
                    Type::AnonymousTypedDict(inner) => member_info.push((
                        inner.fields.iter().map(|(k, _)| k.clone()).collect(),
                        false,
                        false,
                    )),
                    Type::ClassType(cls)
                        if self
                            .get_metadata_for_class(cls.class_object())
                            .is_typed_dict() =>
                    {
                        let keys = self
                            .get_metadata_for_class(cls.class_object())
                            .typed_dict_metadata()
                            .map(|m| m.fields.keys().cloned().collect())
                            .unwrap_or_default();
                        let extra = self.typed_dict_extra_items(cls);
                        let open = matches!(&extra, ExtraItems::Extra(e) if !e.ty.is_never());
                        let closed = matches!(extra, ExtraItems::Closed);
                        member_info.push((keys, open, closed));
                    }
                    _ => {
                        all_typed_dict = false;
                        break;
                    }
                }
            }
            let any_open_extra = member_info.iter().any(|(_, open, _)| *open);
            let single_closed_class = all_typed_dict
                && members.len() == 1
                && member_info.first().is_some_and(|(_, _, closed)| *closed);
            if all_typed_dict && !any_open_extra {
                let mut seen_keys: SmallSet<Name> = SmallSet::new();
                for (keys, _, _) in &member_info {
                    for key in keys {
                        if !seen_keys.insert(key.clone()) || declared(key) {
                            continue;
                        }
                        let html_like = key.starts_with(|c: char| c.is_ascii_alphabetic())
                            && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
                        if html_like || key.starts_with("aria-") {
                            self.error(
                                errors,
                                range,
                                ErrorKind::UnknownHtmlAttribute,
                                format!("Unknown attribute `{key}` on `<{tag}>`"),
                            );
                        }
                    }
                }
            }
            if single_closed_class && let Type::ClassType(cls) = ty {
                for key in member_info
                    .iter()
                    .flat_map(|(keys, _, _)| keys.iter())
                    .filter(|&k| declared(k) && !named_keys.contains(k))
                {
                    if let Some(field) = self.typed_dict_field(cls, key) {
                        kws.push(self.mapping_keyword(&mappings, key.clone(), field.ty, range));
                        closed_keys.push((key.clone(), range));
                    }
                }
                continue;
            }
            let typed_kw_ty = if !all_typed_dict {
                if self.unwrap_mapping_for_unpacking(ty).is_none() {
                    ty
                } else {
                    opaque_ty
                }
            } else if members.len() > 1 || any_open_extra {
                // A union of TypedDicts or an open-extra TypedDict is passed as an
                // opaque spread so open or union unpacking adds no type noise.
                opaque_ty
            } else {
                ty
            };
            kws.push(CallKeyword {
                range,
                arg: None,
                value: CallValue::Plain(TypeOrExpr::Type(typed_kw_ty, range)),
            });
        }
        let opaque = || opaque_keyword(opaque_ty, tag_range);
        // tdom lets a repeated attribute override or add to an earlier one, which one
        // call would reject as a repeated keyword. So the first occurrence of each name
        // goes in the main call, and each repeat is checked in a call of its own with
        // an opaque spread, so that only the main call reports a missing attribute.
        let mut seen: SmallSet<&Name> = SmallSet::new();
        let mut repeats: Vec<CallKeyword> = Vec::new();
        // Each literal role value (including a repeat) is normalized on its own.
        // Fallback tokens are checked only when every overload's `role` field
        // is a closed set of literal roles; a free-form field accepts any token.
        let role_fields: Vec<_> = if attrs.iter().any(|(name, value)| {
            name.is_some_and(|n| n.name == "role") && role_fallback_tokens(value).is_some()
        }) {
            typed_dicts
                .iter()
                .filter_map(|td| self.typed_dict_field(td, &Name::new_static("role")))
                .collect()
        } else {
            Vec::new()
        };
        let closed_roles = !role_fields.is_empty()
            && role_fields.iter().all(|field| {
                field
                    .ty
                    .as_unions()
                    .iter()
                    .all(|ty| matches!(ty, Type::Literal(_) | Type::None))
            });
        let mut role_keywords: Vec<Name> = Vec::new();
        if closed_roles {
            for field in &role_fields {
                for ty in field.ty.as_unions() {
                    if let Type::Literal(lit) = ty
                        && let Lit::Str(role) = &lit.value
                    {
                        let role = Name::new(role.as_str());
                        if !role_keywords.contains(&role) {
                            role_keywords.push(role);
                        }
                    }
                }
            }
        }
        let mut bad_role_tokens: Vec<(&str, TextRange)> = Vec::new();
        for (name, value) in attrs {
            let Some(name) = name else {
                continue;
            };
            if !declared(&name.name) {
                // A name such as `_` (hyperscript) or `hx-get` (htmx) belongs to a
                // framework, so only a name like an HTML one, a letter followed by
                // letters, digits or `_`, is reported, and any `aria-*` name.
                let html_like = name.name.starts_with(|c: char| c.is_ascii_alphabetic())
                    && name
                        .name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_');
                if html_like || name.name.starts_with("aria-") {
                    self.error(
                        errors,
                        name.range,
                        ErrorKind::UnknownHtmlAttribute,
                        format!("Unknown attribute `{}` on `<{tag}>`", name.name),
                    );
                }
                value.infer(self, errors);
                continue;
            }
            let value = if name.name == "role"
                && let Some(tokens) = role_fallback_tokens(value)
            {
                for bad in tokens.iter().copied().filter(|token| {
                    !role_keywords.is_empty() && !role_keywords.contains(&Name::new(token))
                }) {
                    bad_role_tokens.push((bad, value.range()));
                }
                let ty = mappings.push(Lit::Str(tokens[0].to_owned().into()).to_implicit_type());
                CallValue::Plain(TypeOrExpr::Type(ty, value.range()))
            } else {
                *value
            };
            let range = name.range.cover(value.range());
            let keyword = if name.exact {
                CallKeyword {
                    range,
                    arg: Some(names.push(Identifier::new(name.name.clone(), name.range))),
                    value,
                }
            } else {
                self.mapping_keyword(
                    &mappings,
                    name.name.clone(),
                    value.infer(self, errors),
                    range,
                )
            };
            if seen.insert(&name.name) {
                kws.push(keyword);
            } else {
                repeats.push(keyword);
            }
        }
        // The schema function returns the ARIA states the element provides natively.
        let native = check(&kws, &closed_keys);
        for keyword in repeats {
            check(&[opaque(), keyword], &[]);
        }
        for (bad, range) in bad_role_tokens {
            let nearest = best_suggestion(
                &Name::new(bad),
                role_keywords.iter().map(|k| Candidate::measured(k, 0)),
            );
            errors
                .error_builder(
                    range,
                    ErrorKind::BadArgumentType,
                    format!("`{bad}` is not a valid `role` on `<{tag}>`"),
                )
                .with_detail_from(|| Some(format!("Did you mean `{}`?", nearest?)))
                .emit();
        }
        let primary_role = attrs.iter().find_map(|(name, value)| {
            let (name, value) = (*name, *value);
            if name?.name != "role" {
                return None;
            }
            let CallValue::Plain(TypeOrExpr::Type(ty, range)) = value else {
                return None;
            };
            // A union of roles, or a literal with any non-literal member, leaves
            // the role undetermined, so only the schema's role-name check applies.
            let [Type::Literal(lit)] = ty.as_unions() else {
                return None;
            };
            let Lit::Str(role) = &lit.value else {
                return None;
            };
            let role = role.as_str().to_owned();
            let tokens = role_fallback_tokens(&value);
            let primary = tokens.map_or(role, |t| t[0].to_owned());
            Some((primary, range))
        });
        if let Some((role, role_range)) = primary_role {
            // Native states and permitted roles can depend on `type`. When the
            // schema provides the helper functions, evaluate them for a literal
            // `type`, the default overload when omitted, or `str` when non-literal.
            let type_attr = attrs
                .iter()
                .find_map(|(name, value)| name.filter(|n| n.name == "type").map(|_| value));
            let type_arg: Option<Type> = match type_attr {
                None => None,
                Some(v) if is_definitely_omitted_value(v) => None,
                Some(CallValue::Plain(TypeOrExpr::Type(ty, _))) if matches!(ty, Type::Literal(lit) if matches!(lit.value, Lit::Str(_))) => {
                    Some((*ty).clone())
                }
                Some(_) => Some(self.heap.mk_class_type(self.stdlib.str().clone())),
            };
            let native_helper =
                self.call_schema_helper("native", tag, type_arg.clone(), tag_range, errors);
            let mut native_states = match &native_helper {
                Some(t) => literal_string_names(t),
                None => literal_string_names(&native),
            };
            // Native states from attribute/value rules apply only when their
            // predicates hold (or are unknown via a spread).
            let has_spread = attrs.iter().any(|(n, _)| n.is_none());
            for out in self.eval_native_condition_rules(tag, attrs, has_spread) {
                for state in literal_string_names(&out) {
                    native_states.insert(state);
                }
            }
            // Resolve permitted roles with ml-spec override order: start from the
            // base pair, apply matched overrides in order, skip unmatched rules,
            // and union allowed roles conservatively for unknown conditions.
            let allowed_set: Option<SmallSet<Name>> = {
                let closure = || -> Option<SmallSet<Name>> {
                    let export = self.try_get_from_export(
                        self.bindings().tdom().intrinsics,
                        Name::new(format!("permitted_base_{tag}")),
                    )?;
                    let Type::ClassDef(base_cls) = export else {
                        return None;
                    };
                    let Type::ClassType(base_typed) = self.instantiate(base_cls) else {
                        return None;
                    };
                    let bp = self.typed_dict_field(&base_typed, &Name::new_static("__perm__"))?;
                    let bi = self.typed_dict_field(&base_typed, &Name::new_static("__imp__"))?;
                    let state_owner: Owner<Type> = Owner::new();
                    let mut cur_perm: &Type = state_owner.push(bp.ty);
                    let mut cur_imp: &Type = state_owner.push(bi.ty);
                    let mut extra_allowed: SmallSet<Name> = SmallSet::new();
                    let mut extra_unrestricted = false;
                    for i in 0.. {
                        let Some(r_exp) = self.try_get_from_export(
                            self.bindings().tdom().intrinsics,
                            Name::new(format!("permitted_rule_{tag}_{i}")),
                        ) else {
                            break;
                        };
                        let Type::ClassDef(r_cls) = r_exp else {
                            continue;
                        };
                        let Type::ClassType(r_typed) = self.instantiate(r_cls) else {
                            continue;
                        };
                        let Some(r_meta) = self.get_metadata_for_class(r_cls).typed_dict_metadata()
                        else {
                            continue;
                        };
                        let p_key = Name::new_static("__perm__");
                        let i_key = Name::new_static("__imp__");
                        let rule_perm = self.typed_dict_field(&r_typed, &p_key);
                        let rule_imp = self.typed_dict_field(&r_typed, &i_key);
                        match self.eval_rule_predicates(r_cls, &r_typed, attrs, has_spread) {
                            CondMatch::Unmatched => {}
                            CondMatch::Matched => {
                                if r_meta.fields.contains_key(&p_key)
                                    && let Some(f) = &rule_perm
                                {
                                    cur_perm = state_owner.push(f.ty.clone());
                                }
                                if r_meta.fields.contains_key(&i_key)
                                    && let Some(f) = &rule_imp
                                {
                                    cur_imp = state_owner.push(f.ty.clone());
                                }
                            }
                            CondMatch::Unknown => {
                                let h_perm = if r_meta.fields.contains_key(&p_key) {
                                    rule_perm.as_ref().map_or(cur_perm, |f| &f.ty)
                                } else {
                                    cur_perm
                                };
                                let h_imp = if r_meta.fields.contains_key(&i_key) {
                                    rule_imp.as_ref().map_or(cur_imp, |f| &f.ty)
                                } else {
                                    cur_imp
                                };
                                match allowed_from_pair(h_perm, h_imp) {
                                    None => extra_unrestricted = true,
                                    Some(set) => {
                                        for n in set {
                                            extra_allowed.insert(n);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    match allowed_from_pair(cur_perm, cur_imp) {
                        None => None,
                        Some(mut set) => {
                            if extra_unrestricted {
                                None
                            } else {
                                for n in extra_allowed {
                                    set.insert(n);
                                }
                                Some(set)
                            }
                        }
                    }
                };
                closure()
            };
            if let Some(allowed) = allowed_set
                && !allowed.contains(&Name::new(&role))
            {
                self.error(
                    errors,
                    role_range,
                    ErrorKind::BadArgumentType,
                    format!("Role `{role}` is not permitted on `<{tag}>`"),
                );
                return true;
            }
            self.check_role(
                &role,
                role_range,
                attrs,
                declared,
                &native_states,
                opaque_ty,
                errors,
            );
        }
        true
    }

    /// Call an optional schema helper such as `native_input` or
    /// `permitted_roles_button` with the `type` keyword (`None` uses the helper's
    /// default `type` overload). Returns its return type when the helper exists
    /// and the call succeeds without errors.
    fn call_schema_helper(
        &self,
        prefix: &str,
        tag: &Name,
        type_ty: Option<Type>,
        range: TextRange,
        errors: &ErrorCollector,
    ) -> Option<Type> {
        let schema = self.try_get_from_export(
            self.bindings().tdom().intrinsics,
            Name::new(format!("{prefix}_{tag}")),
        )?;
        let names: Owner<Identifier> = Owner::new();
        let types: Owner<Type> = Owner::new();
        let kws: Vec<CallKeyword> = match type_ty {
            Some(ty) => vec![CallKeyword {
                range,
                arg: Some(names.push(Identifier::new(Name::new_static("type"), range))),
                value: CallValue::Plain(TypeOrExpr::Type(types.push(ty), range)),
            }],
            None => Vec::new(),
        };
        let call_errors = ErrorCollector::new(self.module().dupe(), errors.style());
        let outcome =
            self.freeform_call_infer(schema.clone(), &[], &kws, range, range, None, &call_errors);
        if call_errors.finish().is_empty() {
            Some(outcome.ty)
        } else {
            None
        }
    }

    /// Evaluate native condition rule TypedDicts and return their `__out__` field
    /// types for rules whose predicates match or are unknown (never unmatched).
    fn eval_native_condition_rules(
        &self,
        tag: &Name,
        attrs: &[(Option<&TdomName>, CallValue)],
        has_spread: bool,
    ) -> Vec<Type> {
        let mut out = Vec::new();
        for i in 0.. {
            let Some(export) = self.try_get_from_export(
                self.bindings().tdom().intrinsics,
                Name::new(format!("native_rule_{tag}_{i}")),
            ) else {
                break;
            };
            let Type::ClassDef(cls) = export else {
                continue;
            };
            let Type::ClassType(typed_cls) = self.instantiate(cls) else {
                continue;
            };
            if self.eval_rule_predicates(cls, &typed_cls, attrs, has_spread) != CondMatch::Unmatched
                && let Some(field) = self.typed_dict_field(&typed_cls, &Name::new_static("__out__"))
            {
                out.push(field.ty);
            }
        }
        out
    }

    /// Evaluate the predicate fields of a rule TypedDict (every field whose name
    /// does not start with `__`) with three-valued logic: any false predicate makes
    /// the rule unmatched, otherwise any unknown predicate makes it unknown.
    /// `__unknown__` marks an unresolvable selector, which is always unknown.
    fn eval_rule_predicates(
        &self,
        cls: &Class,
        typed_cls: &ClassType,
        attrs: &[(Option<&TdomName>, CallValue)],
        has_spread: bool,
    ) -> CondMatch {
        let Some(metadata) = self.get_metadata_for_class(cls).typed_dict_metadata() else {
            return CondMatch::Unknown;
        };
        if metadata
            .fields
            .contains_key(&Name::new_static("__unknown__"))
        {
            return CondMatch::Unknown;
        }
        let mut has_unknown = false;
        for key in metadata.fields.keys() {
            let key_str = key.as_str();
            if key_str.starts_with("__") {
                continue;
            }
            let Some(field) = self.typed_dict_field(typed_cls, key) else {
                has_unknown = true;
                continue;
            };
            let mut allowed_strs: Vec<&str> = Vec::new();
            let mut presence_only = false;
            let mut allow_absent = false;
            for u in field.ty.as_unions() {
                if let Type::Literal(lit) = u {
                    match &lit.value {
                        Lit::Str(s) => allowed_strs.push(s.as_str()),
                        Lit::Bool(true) => presence_only = true,
                        _ => {}
                    }
                } else if u.is_none() {
                    allow_absent = true;
                }
            }
            if let Some(rest) = key_str.strip_prefix('!') {
                let attr = Name::new(rest);
                let found = attrs
                    .iter()
                    .find_map(|(n, v)| n.filter(|n| n.name == attr).map(|_| *v));
                let state = match found {
                    Some(value) if !is_definitely_omitted_value(&value) => CondMatch::Unmatched,
                    Some(_) => CondMatch::Matched,
                    None if has_spread => CondMatch::Unknown,
                    None => CondMatch::Matched,
                };
                if state == CondMatch::Unmatched {
                    return CondMatch::Unmatched;
                }
                if state == CondMatch::Unknown {
                    has_unknown = true;
                }
                continue;
            }
            if let Some(rest) = key_str.strip_prefix('?') {
                let attr = Name::new(rest);
                let found = attrs
                    .iter()
                    .find_map(|(n, v)| n.filter(|n| n.name == attr).map(|_| *v));
                let state = match found {
                    None if has_spread => CondMatch::Unknown,
                    None => {
                        if allow_absent {
                            CondMatch::Matched
                        } else {
                            CondMatch::Unmatched
                        }
                    }
                    Some(value) if is_definitely_omitted_value(&value) => {
                        if allow_absent {
                            CondMatch::Matched
                        } else {
                            CondMatch::Unmatched
                        }
                    }
                    Some(CallValue::Plain(TypeOrExpr::Type(Type::Literal(lit), _))) => {
                        match &lit.value {
                            Lit::Str(text) if allowed_strs.contains(&text.as_str()) => {
                                CondMatch::Matched
                            }
                            Lit::Str(_) => CondMatch::Unmatched,
                            _ => CondMatch::Unknown,
                        }
                    }
                    Some(_) => CondMatch::Unknown,
                };
                if state == CondMatch::Unmatched {
                    return CondMatch::Unmatched;
                }
                if state == CondMatch::Unknown {
                    has_unknown = true;
                }
                continue;
            }
            let found = attrs
                .iter()
                .find_map(|(n, v)| n.filter(|n| &n.name == key).map(|_| *v));
            let state = match found {
                None if has_spread => CondMatch::Unknown,
                None => CondMatch::Unmatched,
                Some(value) if is_definitely_omitted_value(&value) => CondMatch::Unmatched,
                Some(_) if presence_only => CondMatch::Matched,
                Some(CallValue::Plain(TypeOrExpr::Type(Type::Literal(lit), _))) => match &lit.value
                {
                    Lit::Str(text) if allowed_strs.contains(&text.as_str()) => CondMatch::Matched,
                    Lit::Str(_) => CondMatch::Unmatched,
                    _ => CondMatch::Unknown,
                },
                Some(_) => CondMatch::Unknown,
            };
            if state == CondMatch::Unmatched {
                return CondMatch::Unmatched;
            }
            if state == CondMatch::Unknown {
                has_unknown = true;
            }
        }
        if has_unknown {
            CondMatch::Unknown
        } else {
            CondMatch::Matched
        }
    }

    /// Check the `aria-*` attributes of an element whose primary role is `role` (the
    /// first token of a literal `role` value), as in `<div role="checkbox">`, as a
    /// keyword call of `role_<role>` in `tdom.intrinsics`, whose `**attrs` declares the
    /// states and properties the role supports and requires. A role with no such
    /// function, such as an invalid one the element's own call reports, is not checked.
    /// `is_aria` tells the attributes the element declares, which the element's call
    /// has checked. `native` is a `Literal` of the states the element provides
    /// natively, such as `"aria-checked"` for `<input type="checkbox" role="switch">`,
    /// which count as written when the role supports them.
    fn check_role(
        &self,
        role: &str,
        role_range: TextRange,
        attrs: &[(Option<&TdomName>, CallValue)],
        is_aria: impl Fn(&Name) -> bool,
        native_states: &SmallSet<Name>,
        opaque_ty: &Type,
        errors: &ErrorCollector,
    ) {
        let export = Name::new(format!("role_{}", role.replace('-', "_")));
        let Some(schema) = self.try_get_from_export(self.bindings().tdom().intrinsics, export)
        else {
            return;
        };
        let Some((typed_dicts, kind)) = self.schema_attrs(schema) else {
            return;
        };
        let supported = |name: &Name| self.schema_declares(&typed_dicts, name);
        // Each attribute is passed in a `**` mapping of its own, so that its name is
        // not also indexed as a reference to the role's field. A spread or an `aria`
        // mapping may hold any of the role's attributes, so it is passed as an opaque
        // spread, which keeps a required one from being reported missing.
        let mappings: Owner<Type> = Owner::new();
        let object_ty = self.heap.mk_class_type(self.stdlib.object().clone());
        let mut seen: SmallSet<&Name> = SmallSet::new();
        let mut kws = Vec::new();
        for (name, value) in attrs {
            match name {
                None => kws.push(opaque_keyword(opaque_ty, value.range())),
                Some(name) if name.name == "aria" => {
                    kws.push(opaque_keyword(opaque_ty, name.range));
                }
                Some(name)
                    if name.name.starts_with("aria-")
                        && is_aria(&name.name)
                        && seen.insert(&name.name) =>
                {
                    if supported(&name.name) {
                        kws.push(self.mapping_keyword(
                            &mappings,
                            name.name.clone(),
                            object_ty.clone(),
                            name.range,
                        ));
                    } else {
                        self.error(
                            errors,
                            name.range,
                            ErrorKind::UnknownHtmlAttribute,
                            format!(
                                "Attribute `{}` is not supported by role `{role}`",
                                name.name
                            ),
                        );
                    }
                }
                Some(_) => {}
            }
        }
        for state in native_states {
            if supported(state) && !seen.contains(state) {
                kws.push(self.mapping_keyword(
                    &mappings,
                    state.clone(),
                    object_ty.clone(),
                    role_range,
                ));
            }
        }
        let call_errors = ErrorCollector::new(self.module().dupe(), errors.style());
        self.freeform_call_infer(
            schema.clone(),
            &[],
            &kws,
            role_range,
            role_range,
            None,
            &call_errors,
        );
        let function = format!("function `{}`", kind.format(self, self.module().name()));
        let role_name = format!("role `{role}`");
        errors.extend_filter_map(call_errors, |e| {
            Some(e.with_message_replaced(&function, &role_name))
        });
    }

    /// Whether any of a schema function's `TypedDict` parameters declares `name`.
    /// The lookup reads the TypedDicts' metadata, which does not instantiate the types
    /// of a schema's hundreds of fields.
    fn schema_declares(&self, typed_dicts: &[&ClassType], name: &Name) -> bool {
        typed_dicts.iter().any(|td| {
            self.get_metadata_for_class(td.class_object())
                .typed_dict_metadata()
                .is_some_and(|metadata| metadata.fields.contains_key(name))
        })
    }

    /// The TypedDicts a schema function's `**attrs: Unpack[...]` parameter takes, one
    /// per overload, which declare the element's attributes, and the function's kind.
    /// `None` if it is not a function, or overloads, each with such a parameter.
    pub(super) fn schema_attrs<'s>(
        &self,
        schema: &'s Type,
    ) -> Option<(Vec<&'s ClassType>, &'s FunctionKind)> {
        let (sigs, kind) = match schema {
            Type::Function(func) => (vec![&func.signature], &func.metadata.kind),
            Type::Overload(overload) => (
                overload
                    .signatures
                    .iter()
                    .map(|sig| match sig {
                        OverloadType::Function(func) => &func.signature,
                        OverloadType::Forall(forall) => &forall.body.signature,
                    })
                    .collect(),
                &overload.metadata.kind,
            ),
            _ => return None,
        };
        let typed_dicts = sigs
            .into_iter()
            .map(|sig| match &sig.params {
                Params::List(params) => params.items().iter().find_map(|p| match p {
                    Param::Kwargs(_, ty) => ty.unpacked_typed_dict(),
                    _ => None,
                }),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        Some((typed_dicts, kind))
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

/// Append literal text bytes to `atoms`, each with its exact source range when the
/// decoded text has the same length as its source (no escapes), else `source`.
pub(super) fn push_text(atoms: &mut Vec<HtmlAtom<'_>>, value: &str, source: TextRange) {
    let exact = value.len() == source.len().to_usize();
    for (j, &byte) in value.as_bytes().iter().enumerate() {
        let range = if exact {
            let offset = TextSize::try_from(j).expect("a literal fits in TextSize");
            TextRange::at(source.start() + offset, 1.into())
        } else {
            source
        };
        atoms.push(HtmlAtom::Ch(byte, range));
    }
}

/// The atoms of literal text and interpolations of a t-string or f-string.
pub(super) fn interpolated_atoms<'a>(
    elements: impl Iterator<Item = &'a InterpolatedStringElement>,
) -> Vec<HtmlAtom<'a>> {
    let mut atoms = Vec::new();
    for e in elements {
        match e {
            InterpolatedStringElement::Literal(lit) => push_text(&mut atoms, &lit.value, lit.range),
            InterpolatedStringElement::Interpolation(interp) => atoms.push(HtmlAtom::Hole(interp)),
        }
    }
    atoms
}

/// The atoms of a string literal's text, each part between its quotes.
/// Append decoded characters with source spans derived from their raw Python
/// escape spellings in `raw`, so tokens inside escaped literals still get narrow
/// source ranges.
fn push_escaped_text(
    raw: &str,
    decoded: &str,
    source_range: TextRange,
    atoms: &mut Vec<HtmlAtom<'_>>,
) {
    let raw_bytes = raw.as_bytes();
    let mut rpos = 0usize;
    for ch in decoded.chars() {
        // Skip line continuations (`\\\n`, `\\\r\n`, `\\\r`), which produce no character.
        while rpos < raw.len() && raw_bytes[rpos] == b'\\' {
            if raw_bytes.get(rpos + 1) == Some(&b'\n') {
                rpos += 2;
            } else if raw_bytes.get(rpos + 1) == Some(&b'\r') {
                rpos += if raw_bytes.get(rpos + 2) == Some(&b'\n') {
                    3
                } else {
                    2
                };
            } else {
                break;
            }
        }
        let start = rpos;
        if rpos < raw.len() && raw_bytes[rpos] == b'\\' {
            let next = raw_bytes.get(rpos + 1).copied();
            let width = match next {
                Some(b'x') => 4,
                Some(b'u') => 6,
                Some(b'U') => 10,
                Some(b'N') if raw_bytes.get(rpos + 2) == Some(&b'{') => {
                    raw[rpos..].find('}').map_or(2, |i| i + 1)
                }
                Some(b'0'..=b'7') => {
                    let mut n = 1;
                    while n < 4
                        && raw_bytes
                            .get(rpos + n)
                            .is_some_and(|b| matches!(b, b'0'..=b'7'))
                    {
                        n += 1;
                    }
                    n
                }
                Some(_) if ch != '\\' => 2,
                Some(_) => 1,
                None => 1,
            };
            rpos = (rpos + width).min(raw.len());
        } else if rpos < raw.len() {
            let step = raw[rpos..].chars().next().map_or(1, |c| c.len_utf8());
            rpos = (rpos + step).min(raw.len());
        }
        let span = if rpos > start {
            TextRange::new(
                source_range.start() + TextSize::try_from(start).expect("small"),
                source_range.start() + TextSize::try_from(rpos).expect("small"),
            )
        } else {
            TextRange::at(
                source_range.start() + TextSize::try_from(start).expect("small"),
                1.into(),
            )
        };
        for b in ch.to_string().as_bytes() {
            atoms.push(HtmlAtom::Ch(*b, span));
        }
    }
}

pub(super) fn string_literal_atoms(
    source: &str,
    lit: &ExprStringLiteral,
) -> Vec<HtmlAtom<'static>> {
    let mut atoms = Vec::new();
    for part in lit.value.iter() {
        let content = TextRange::new(
            part.range.start() + part.flags.opener_len(),
            part.range.end() - part.flags.closer_len(),
        );
        let raw = source
            .get(content.start().to_usize()..content.end().to_usize())
            .unwrap_or("");
        if raw.len() == part.value.len() {
            push_text(&mut atoms, &part.value, content);
        } else {
            push_escaped_text(raw, &part.value, content, &mut atoms);
        }
    }
    atoms
}

/// One unit of a t-string scanned as HTML: a byte of literal text with its source
/// range, or an interpolation.
#[derive(Clone, Copy)]
pub(super) enum HtmlAtom<'a> {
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

/// The space-separated tokens of a literal `role` fallback list with at least two
/// roles, as in `role="switch checkbox"`. A single-role value is not a fallback list.
fn role_fallback_tokens<'a>(value: &'a CallValue<'a>) -> Option<Vec<&'a str>> {
    let CallValue::Plain(TypeOrExpr::Type(Type::Literal(lit), _)) = value else {
        return None;
    };
    let Lit::Str(text) = &lit.value else {
        return None;
    };
    let tokens: Vec<&str> = text.split_whitespace().collect();
    (tokens.len() > 1).then_some(tokens)
}

/// The elements that have no end tag, as tdom lists them.
const VOID_ELEMENTS: [&[u8]; 14] = [
    b"area", b"base", b"br", b"col", b"embed", b"hr", b"img", b"input", b"link", b"meta", b"param",
    b"source", b"track", b"wbr",
];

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

/// Whether an attribute value omits the attribute at runtime as `None` (tdom's
/// `Omit` for optional attributes), either as the literal `None` expression or a
/// value typed `None`.
fn is_definitely_omitted_value(value: &CallValue) -> bool {
    match value {
        CallValue::Plain(TypeOrExpr::Type(ty, _)) => ty.as_unions().iter().all(|u| {
            u.is_none() || matches!(u, Type::Literal(lit) if matches!(lit.value, Lit::Bool(false)))
        }),
        CallValue::Plain(TypeOrExpr::Expr(e)) => {
            matches!(e, Expr::NoneLiteral(_)) || matches!(e, Expr::BooleanLiteral(b) if !b.value)
        }
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CondMatch {
    Matched,
    Unmatched,
    Unknown,
}

/// Allowed explicit roles from resolved `permitted` and `implicit` field types:
/// `None` = unrestricted, `Some(set)` = finite allowed set (empty = no role).
fn allowed_from_pair(perm_ty: &Type, imp_ty: &Type) -> Option<SmallSet<Name>> {
    if perm_ty.is_none() {
        return None;
    }
    let mut set = if perm_ty.is_never() {
        SmallSet::new()
    } else {
        literal_string_names(perm_ty)
    };
    if !perm_ty.is_never() && !imp_ty.is_never() {
        for name in literal_string_names(imp_ty) {
            set.insert(name);
        }
    }
    Some(set)
}

/// The string `Literal` values in a type, as names (empty for `None` or non-literals).
fn literal_string_names(ty: &Type) -> SmallSet<Name> {
    ty.as_unions()
        .iter()
        .filter_map(|ty| match ty {
            Type::Literal(lit) => match &lit.value {
                Lit::Str(s) => Some(Name::new(s.as_str())),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// An unindexed `**` keyword of the opaque mapping type, which passes spread-like
/// presence without indexing a source name or supplying specific fields.
fn opaque_keyword<'a>(opaque_ty: &'a Type, range: TextRange) -> CallKeyword<'a> {
    CallKeyword {
        range,
        arg: None,
        value: CallValue::Plain(TypeOrExpr::Type(opaque_ty, range)),
    }
}

/// Scan a t-string as HTML and return its start tags, components and plain
/// elements alike, including nested and sibling ones, the ranges of the
/// expressions they consume (callees and the interpolations that `hole_value`
/// consumes), whether its tags balance as tdom's parser requires (every start
/// tag that is not void or self-closing is closed, innermost first, by an end tag
/// with its name, or `</{...}>` for a component), and whether non-whitespace
/// literal text precedes its first tag.
///
/// As in HTML, `<` starts a tag only when it is immediately followed by `/`, `!`,
/// an ASCII letter, or an interpolation; otherwise it is text. Comments and the
/// content of a raw-text element such as `<script>` are text.
fn parse_tags(x: &ExprTString) -> (Vec<TdomTag<'_>>, SmallSet<TextRange>, bool, bool) {
    let mut atoms: Vec<HtmlAtom> = Vec::new();
    for e in x.value.elements() {
        match e {
            InterpolatedStringElement::Literal(lit) => {
                push_text(&mut atoms, &lit.value, lit.range);
            }
            InterpolatedStringElement::Interpolation(interp) => {
                atoms.push(HtmlAtom::Hole(interp));
            }
        }
    }

    let mut tags: Vec<TdomTag> = Vec::new();
    let mut consumed: SmallSet<TextRange> = SmallSet::new();
    // The open tags, innermost last: an element's name, or `None` for a component.
    let mut open: Vec<Option<Vec<u8>>> = Vec::new();
    let mut balanced = true;
    let mut leading_text = false;
    let mut k = 0;
    while k < atoms.len() {
        if !matches!(atoms[k], HtmlAtom::Ch(b'<', _)) {
            if tags.is_empty() && matches!(atoms[k], HtmlAtom::Ch(c, _) if !c.is_ascii_whitespace())
            {
                leading_text = true;
            }
            k += 1;
            continue;
        }
        match atoms.get(k + 1) {
            Some(HtmlAtom::Hole(callee)) => {
                consumed.insert(callee.expression.range());
                let (attrs, next_k, self_closing) = parse_tag(&atoms, k + 2, true, &mut consumed);
                if !self_closing {
                    open.push(None);
                }
                tags.push(TdomTag {
                    callee: TdomCallee::Component(&callee.expression),
                    attrs,
                });
                k = next_k;
            }
            Some(HtmlAtom::Ch(b'!', _)) if starts_with_ignore_case(&atoms[k..], b"<!--") => {
                k = comment_end(&atoms, k);
            }
            Some(HtmlAtom::Ch(c, _)) if c.is_ascii_alphabetic() => {
                let name_start = k + 1;
                let name = tag_name(&atoms, name_start);
                k = name_start + name.len();
                let name_range = atoms[name_start].range().cover(atoms[k - 1].range());
                let (attrs, next_k, self_closing) = parse_tag(&atoms, k, false, &mut consumed);
                k = next_k;
                if !self_closing && !VOID_ELEMENTS.contains(&name.as_slice()) {
                    open.push(Some(name.clone()));
                }
                // Skip a raw-text element's content up to its end tag, which the next
                // iteration skips as a close tag.
                if RAW_TEXT_ELEMENTS.contains(&name.as_slice()) && !self_closing {
                    while k < atoms.len()
                        && !(matches!(atoms[k], HtmlAtom::Ch(b'<', _))
                            && matches!(atoms.get(k + 1), Some(HtmlAtom::Ch(b'/', _)))
                            && starts_with_tag_name(&atoms[k + 2..], &name))
                    {
                        k += 1;
                    }
                }
                tags.push(TdomTag {
                    callee: TdomCallee::Element(Name::new(decode(name)), name_range),
                    attrs,
                });
            }
            // An end tag closes the innermost open tag, which tdom requires it to name.
            Some(HtmlAtom::Ch(b'/', _)) => {
                let closes = match atoms.get(k + 2) {
                    Some(HtmlAtom::Hole(_)) => None,
                    _ => Some(tag_name(&atoms, k + 2)),
                };
                balanced &= open.pop() == Some(closes);
                k = plain_tag_end(&atoms, k + 1) + 1;
            }
            // A declaration, such as `<!DOCTYPE html>`: skip past its `>`.
            Some(HtmlAtom::Ch(b'!', _)) => {
                k = plain_tag_end(&atoms, k + 1) + 1;
            }
            _ => {
                k += 1;
            }
        }
    }
    (tags, consumed, balanced && open.is_empty(), leading_text)
}

/// The lowercased tag name starting at `k`. As in HTML, it runs until whitespace,
/// `/` or `>`.
fn tag_name(atoms: &[HtmlAtom], mut k: usize) -> Vec<u8> {
    let mut name = Vec::new();
    while let Some(HtmlAtom::Ch(c, _)) = atoms.get(k)
        && !(c.is_ascii_whitespace() || matches!(c, b'/' | b'>'))
    {
        name.push(c.to_ascii_lowercase());
        k += 1;
    }
    name
}

/// Parse the attributes of one start tag, starting just after its callee or name.
/// Returns them, the index of the atom after the tag's closing `>`, and whether the
/// tag closes itself with `/>`. tdom's special handling of `children`, `class`,
/// `style`, `data` and `aria` applies to a component; a plain element's schema
/// types those values as written.
fn parse_tag<'a>(
    atoms: &[HtmlAtom<'a>],
    mut k: usize,
    component: bool,
    consumed: &mut SmallSet<TextRange>,
) -> (Vec<TdomAttr<'a>>, usize, bool) {
    let is_ws =
        |a: Option<&HtmlAtom>| matches!(a, Some(HtmlAtom::Ch(c, _)) if c.is_ascii_whitespace());
    // The source range covered by `atoms[from..to]`, which must be non-empty.
    let span = |from: usize, to: usize| atoms[from].range().cover(atoms[to - 1].range());
    let mut attrs: Vec<TdomAttr> = Vec::new();
    let mut self_closing = false;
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
                    self_closing = true;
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
                    ("children", _) if component => {
                        attrs.push(TdomAttr::Children(name_range));
                        continue;
                    }
                    // tdom turns a `class` or `style` value into a `str`, merging a repeated
                    // one into the first, and passes a bare one as `True` unless another has
                    // a value. Their interpolations stay unconsumed.
                    ("class" | "style", value) if component => {
                        let value = match value {
                            Some((run, range)) => {
                                // A lone empty interpolation renders as `None`.
                                let empty = matches!(
                                    run,
                                    [HtmlAtom::Hole(interp)] if expr_definitely_empty(&interp.expression)
                                );
                                if empty {
                                    TdomValue::Type(Type::None, range)
                                } else {
                                    TdomValue::Str(range)
                                }
                            }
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
                    ("data" | "aria", Some(([HtmlAtom::Hole(_)], range))) if component => {
                        attrs.push(TdomAttr::OpaqueSpread(name_range.cover(range)));
                        continue;
                    }
                    (_, Some(([HtmlAtom::Hole(interp)], _))) => hole_value(interp, consumed),
                    ("style", Some((run, range))) if !component => {
                        TdomValue::Css(run.to_vec(), range)
                    }
                    (_, Some((run, range))) => {
                        let text: Vec<u8> = run
                            .iter()
                            .filter_map(|atom| match atom {
                                HtmlAtom::Ch(c, _) => Some(*c),
                                HtmlAtom::Hole(..) => None,
                            })
                            .collect();
                        // Text with interpolations, which stay unconsumed, joins into a
                        // `str`.
                        if text.len() < run.len() {
                            TdomValue::Str(range)
                        } else if component {
                            // tdom decodes character references such as `&amp;` to `&`.
                            let text = decode_html_entities(&decode(text));
                            TdomValue::Type(Lit::Str(text.into()).to_implicit_type(), range)
                        } else if text.contains(&b'&') {
                            // Elements leave entity-bearing values as `str`.
                            TdomValue::Str(range)
                        } else {
                            // An element's schema spells enumerated values in lowercase,
                            // and HTML matches them ignoring ASCII case; a `str`
                            // attribute accepts the text either way.
                            let text = decode(text).to_ascii_lowercase();
                            TdomValue::Type(Lit::Str(text.into()).to_implicit_type(), range)
                        }
                    }
                };
                attrs.push(TdomAttr::Named(name, value));
            }
        }
    }
    (attrs, k, self_closing)
}

/// The text of a run of literal bytes. Runs end at ASCII delimiters or
/// interpolations, so they are whole UTF-8.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("text runs end only at ASCII bytes or interpolations")
}

/// Whether a lone interpolation in a component's `class` or `style` is an empty
/// value that tdom renders as `None` (empty string, list, tuple, dict, or None).
fn expr_definitely_empty(expr: &Expr) -> bool {
    match expr {
        Expr::NoneLiteral(_) => true,
        Expr::StringLiteral(lit) => lit.value.is_empty(),
        Expr::List(list) => list.elts.is_empty(),
        Expr::Tuple(tuple) => tuple.elts.is_empty(),
        Expr::Dict(dict) => dict.items.is_empty(),
        _ => false,
    }
}

/// Decode HTML character references in component literal text (named common
/// entities and numeric references). Unknown references are left as written,
/// matching Python's HTML parser.
fn decode_html_entities(text: &str) -> String {
    // Match Python's HTMLParser attribute decoding (attr_charref): numeric refs
    // (no semicolon required), exact HTML5 named refs with or without `;`, and
    // no decoding when a named ref is followed by `=`.
    if !text.contains('&') {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'&' {
            let ch = text[i..].chars().next().expect("index at char boundary");
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let j = i + 1;
        if j < bytes.len() && bytes[j] == b'#' {
            let mut k = j + 1;
            let hex = bytes.get(k).is_some_and(|b| *b == b'x' || *b == b'X');
            if hex {
                k += 1;
            }
            let start = k;
            while k < bytes.len()
                && (if hex {
                    bytes[k].is_ascii_hexdigit()
                } else {
                    bytes[k].is_ascii_digit()
                })
            {
                k += 1;
            }
            if k > start {
                let digit_end = k;
                if matches!(bytes.get(k), Some(b';') | Some(b'=')) {
                    k += 1;
                }
                let digits = &text[start..digit_end];
                let num = if hex {
                    u32::from_str_radix(digits, 16).ok()
                } else {
                    digits.parse::<u32>().ok()
                };
                if let Some(num) = num {
                    if let Some(repl) = html_entities::invalid_charref(num) {
                        out.push_str(repl);
                    } else if (0xD800..=0xDFFF).contains(&num) || num > 0x10FFFF {
                        out.push('\u{FFFD}');
                    } else if html_entities::is_invalid_codepoint(num) {
                        // Replaced with nothing.
                    } else if let Some(ch) = char::from_u32(num) {
                        out.push(ch);
                    } else {
                        out.push('\u{FFFD}');
                    }
                    i = k;
                    continue;
                }
            }
            out.push('&');
            i += 1;
            continue;
        }
        if j < bytes.len() && bytes[j].is_ascii_alphabetic() {
            let mut k = j + 1;
            while k < bytes.len() && bytes[k].is_ascii_alphanumeric() {
                k += 1;
            }
            let mut end = k;
            let mut followed_by_eq = false;
            if bytes.get(end) == Some(&b';') {
                end += 1;
            } else if bytes.get(end) == Some(&b'=') {
                end += 1;
                followed_by_eq = true;
            }
            let key = &text[i + 1..end];
            if !followed_by_eq && let Some(decoded) = html_entities::lookup(key) {
                out.push_str(decoded);
                i = end;
                continue;
            }
            out.push_str(&text[i..end]);
            i = end;
            continue;
        }
        out.push('&');
        i += 1;
    }
    out
}

#[cfg(test)]
mod css_range_tests {
    use ruff_text_size::{Ranged, TextRange, TextSize};

    use super::{HtmlAtom, push_escaped_text};

    #[test]
    fn escaped_string_atoms_map_colr_range() {
        let raw = r"color: red;\n colr: blue";
        let decoded = "color: red;\n colr: blue";
        let base = TextSize::try_from(40usize).expect("small");
        let mut atoms = Vec::new();
        push_escaped_text(
            raw,
            decoded,
            TextRange::new(base, base + TextSize::try_from(raw.len()).expect("len")),
            &mut atoms,
        );
        let raw_pos = raw.find("colr").expect("colr in raw");
        let colr_range = TextRange::new(
            base + TextSize::try_from(raw_pos).expect("u"),
            base + TextSize::try_from(raw_pos + 4).expect("u"),
        );
        let overlapping: Vec<TextRange> = atoms
            .iter()
            .map(|a| a.range())
            .filter(|r| r.start() >= colr_range.start() && r.end() <= colr_range.end())
            .collect();
        assert_eq!(
            overlapping.len(),
            4,
            "expected 4 byte atoms for colr, got {overlapping:?}"
        );
        assert!(overlapping.windows(2).all(|w| w[0].end() == w[1].start()));
    }
}

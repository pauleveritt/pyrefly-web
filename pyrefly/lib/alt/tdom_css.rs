/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Type-checking for the CSS in the `style` attribute of plain elements in tdom
//! t-strings.
//!
//! The schema module declares CSS the way it declares attributes, with two
//! TypedDicts keyed by property name. `CSSProperties`, which `css_properties(**props)`
//! unpacks, gives the Python values tdom renders correctly: a lone number only where a
//! lone number is a complete value. `CSSVocabulary`, which `css_vocabulary(**props)`
//! unpacks, lists the keywords a property's value text may contain, plus markers such
//! as `<length>` for the kinds of token it takes, and `<ident>` when it also takes
//! names no list can hold.
//!
//! A style whose text or keys are known statically is checked declaration by
//! declaration: a dict literal, a string literal, an f-string, or text written in the
//! tag, with or without interpolations. Each value token is checked against the
//! vocabulary, and each interpolation by its Python type, since tdom renders it with
//! `str()`. Other values are checked against the schema's `style` type like any
//! attribute. Every message names the fix, for authors who copy it.

use pyrefly_config::error_kind::ErrorKind;
use pyrefly_types::class::ClassType;
use pyrefly_types::literal::Lit;
use pyrefly_types::types::Type;
use pyrefly_util::suggest::Candidate;
use pyrefly_util::suggest::best_suggestion;
use ruff_python_ast::Expr;
use ruff_python_ast::Number;
use ruff_python_ast::name::Name;
use ruff_text_size::Ranged;
use ruff_text_size::TextRange;
use starlark_map::small_map::SmallMap;
use starlark_map::small_set::SmallSet;

use crate::alt::answers::LookupAnswer;
use crate::alt::answers_solver::AnswersSolver;
use crate::alt::tdom::HtmlAtom;
use crate::alt::tdom::TdomValue;
use crate::alt::tdom::interpolated_atoms;
use crate::alt::tdom::push_text;
use crate::alt::tdom::string_literal_atoms;
use crate::error::collector::ErrorCollector;

/// The kinds of token a CSS value may contain, named by `CSSVocabulary` markers.
mod tables;

use tables::{CSS_WIDE_KEYWORDS, KINDS, Kind, UNITS};

/// The most keywords an error lists. Authors copy from the list, so it stays short;
/// the suggestion carries the likely fix.
const MAX_LISTED_KEYWORDS: usize = 12;

/// The two TypedDicts of the CSS schema.
pub(crate) struct CssSchema<'a> {
    properties: &'a ClassType,
    vocabulary: Option<&'a ClassType>,
    deprecated: Option<&'a ClassType>,
}

/// What a property's value text may contain, from its `CSSVocabulary` field.
struct Vocabulary {
    /// Lowercase keywords that are a complete value alone, without the CSS-wide ones.
    keywords: Vec<Name>,
    /// Keywords valid only beside other tokens (`safe` in `safe center`), marked `+`
    /// in the schema. They are accepted but not offered as values to write.
    parts: Vec<Name>,
    /// Token kinds that form a complete value alone.
    kinds: Vec<Kind>,
    /// Token kinds accepted only beside other tokens (`+<length>`).
    part_kinds: Vec<Kind>,
}

impl Vocabulary {
    fn has(&self, kind: Kind) -> bool {
        self.kinds.contains(&kind) || self.part_kinds.contains(&kind)
    }

    fn accepts(&self, kind: Kind, lone: bool) -> bool {
        if lone {
            self.kinds.contains(&kind)
        } else {
            self.has(kind)
        }
    }

    /// Kinds a message lists: complete kinds, or the parts when nothing is complete.
    fn listed(&self) -> &[Kind] {
        if self.kinds.is_empty() && !self.part_kinds.is_empty() {
            &self.part_kinds
        } else {
            &self.kinds
        }
    }

    /// The dimensions the property takes, in the order a unit is suggested.
    fn dimensions(&self) -> impl Iterator<Item = Kind> + '_ {
        KINDS
            .iter()
            .map(|(_, k)| *k)
            .filter(|k| k.describe().1.is_some() && self.has(*k))
    }

    /// What the property takes, for messages: `a time`, `a length or a percentage`.
    fn takes(&self) -> String {
        let kinds: Vec<&str> = self.listed().iter().map(|k| k.describe().0).collect();
        kinds.join(" or ")
    }

    /// The listed keywords and kinds, for messages: `` `auto`, `none`, or a length ``.
    fn listing(&self) -> String {
        // Parts are listed only when nothing else would be.
        let shown = if self.keywords.is_empty() && self.listed().is_empty() {
            &self.parts
        } else {
            &self.keywords
        };
        let single: Vec<String> = shown
            .iter()
            .filter(|k| !k.contains(' '))
            .take(MAX_LISTED_KEYWORDS)
            .map(|k| format!("`{k}`"))
            .collect();
        let more = if shown.len() > MAX_LISTED_KEYWORDS {
            ", ..."
        } else {
            ""
        };
        match (single.is_empty(), self.listed().is_empty()) {
            (_, true) => format!("{}{more}", single.join(", ")),
            (true, false) => self.takes(),
            (false, false) => format!("{}{more}, or {}", single.join(", "), self.takes()),
        }
    }

    /// The keyword nearest a misspelled one, by edit distance or, for a longer
    /// spelling such as `flexbox`, by prefix.
    fn suggest(&self, word: &str) -> Option<Name> {
        let word = Name::new(word);
        nearest(&word, &self.keywords)
            .or_else(|| nearest(&word, &self.parts))
            .or_else(|| {
                self.keywords
                    .iter()
                    .chain(&self.parts)
                    .filter(|k| k.len() >= 3 && word.starts_with(k.as_str()))
                    .max_by_key(|k| k.len())
                    .cloned()
            })
    }
}

impl<'ctx, 'answer, Ans: LookupAnswer> AnswersSolver<'ctx, 'answer, Ans> {
    /// Check a `style` value whose CSS text or keys are known statically. Returns
    /// `false` for any other value, which the schema's `style` type checks.
    pub(crate) fn check_style(
        &self,
        css: &CssSchema,
        value: &TdomValue,
        consumed: &mut SmallSet<TextRange>,
        errors: &ErrorCollector,
    ) -> bool {
        match value {
            TdomValue::Expr(Expr::Dict(dict)) => {
                // Dicts with non-literal keys or `**` spreads are not statically
                // known by key; leave the whole dict to the schema's `style` type.
                // Return before inferring items so nothing is inferred twice.
                let mut keys = Vec::new();
                for item in &dict.items {
                    match &item.key {
                        Some(Expr::StringLiteral(lit)) => keys.push(lit),
                        _ => return false,
                    }
                }
                let source = self.module().contents();
                for (item, key) in dict.items.iter().zip(keys) {
                    consumed.insert(key.range);
                    consumed.insert(item.value.range());
                    if let Some(k) = &item.key {
                        self.expr_infer(k, errors);
                    }
                    let Some((prop, field_ty, vocab)) =
                        self.css_property(css, key.value.to_str(), key.range, errors)
                    else {
                        continue;
                    };
                    if let Expr::StringLiteral(text) = &item.value {
                        let atoms = string_literal_atoms(source, text);
                        self.check_css_value(
                            &prop,
                            &field_ty,
                            vocab.as_ref(),
                            &atoms,
                            &SmallMap::new(),
                            errors,
                        );
                    } else if let Expr::FString(f) = &item.value {
                        let atoms = interpolated_atoms(f.value.elements());
                        let mut holes = SmallMap::new();
                        for atom in &atoms {
                            if let HtmlAtom::Hole(interp) = atom {
                                consumed.insert(interp.expression.range());
                                holes.insert(
                                    interp.range,
                                    self.expr_infer(&interp.expression, errors),
                                );
                            }
                        }
                        self.check_css_value(
                            &prop,
                            &field_ty,
                            vocab.as_ref(),
                            &atoms,
                            &holes,
                            errors,
                        );
                    } else {
                        let value_ty = self.expr_infer(&item.value, errors);
                        if let Some(msg) = self.css_type_problem(
                            &prop,
                            &field_ty,
                            vocab.as_ref(),
                            &value_ty,
                            Some(&item.value),
                            false,
                            true,
                        ) {
                            self.error(errors, item.value.range(), ErrorKind::BadCssValue, msg);
                        }
                    }
                }
                true
            }
            TdomValue::Expr(e @ Expr::StringLiteral(lit)) => {
                self.expr_infer(e, errors);
                let source_text = self.module().contents();
                self.check_css_text(
                    css,
                    &string_literal_atoms(source_text, lit),
                    consumed,
                    errors,
                );
                true
            }
            TdomValue::Expr(Expr::FString(f)) => {
                self.check_css_text(
                    css,
                    &interpolated_atoms(f.value.elements()),
                    consumed,
                    errors,
                );
                true
            }
            TdomValue::Css(atoms, _) => {
                self.check_css_text(css, atoms, consumed, errors);
                true
            }
            TdomValue::Expr(e) => {
                let ty = self.expr_infer(e, errors);
                if let Some((_, val_ty)) = self.unwrap_mapping_for_unpacking(&ty) {
                    let str_ty = self.heap.mk_class_type(self.stdlib.str().clone());
                    let float_ty = self.heap.mk_class_type(self.stdlib.float().clone());
                    // Only flag unions with members outside the schema's accepted
                    // style value types (str, float/int, None), so valid unions
                    // such as str | int still fall through cleanly.
                    let has_outside = val_ty.as_unions().iter().any(|m| {
                        !(m.is_any()
                            || m.is_none()
                            || self.is_subset_eq(m, &str_ty)
                            || self.is_subset_eq(m, &float_ty))
                    });
                    if val_ty.as_unions().len() > 1 && has_outside {
                        self.error(
                            errors,
                            value.range(),
                            ErrorKind::BadCssValue,
                            format!(
                                "A style mapping with values of type `{}` includes values that are not CSS strings or numbers. Use strings with units such as \"10px\", numbers for number properties, or narrow the mapping's value type",
                                self.display(val_ty)
                            ),
                        );
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// The CSS schema: `CSSProperties`, and `CSSVocabulary` if the schema has one.
    pub(crate) fn css_schema(&self) -> Option<CssSchema<'_>> {
        let unpacked = |name| {
            let schema = self
                .try_get_from_export(self.bindings().tdom().intrinsics, Name::new_static(name))?;
            match self.schema_attrs(schema)?.0.as_slice() {
                [typed_dict] => Some(*typed_dict),
                _ => None,
            }
        };
        Some(CssSchema {
            properties: unpacked("css_properties")?,
            vocabulary: unpacked("css_vocabulary"),
            deprecated: unpacked("css_deprecated"),
        })
    }

    /// Check the declarations of CSS text, inferring every interpolation in it once.
    fn check_css_text(
        &self,
        css: &CssSchema,
        atoms: &[HtmlAtom],
        consumed: &mut SmallSet<TextRange>,
        errors: &ErrorCollector,
    ) {
        let mut holes: SmallMap<TextRange, Type> = SmallMap::new();
        for atom in atoms {
            if let HtmlAtom::Hole(interp) = atom {
                consumed.insert(interp.expression.range());
                holes.insert(interp.range, self.expr_infer(&interp.expression, errors));
            }
        }
        let atoms = blank_comments(atoms);
        for decl in split_top_level(&atoms, |c| c == b';') {
            let decl = trim(decl);
            if decl.is_empty() {
                continue;
            }
            let Some(colon) = find_top_level(decl, b':') else {
                // A whole declaration may come from an interpolation, as in `{decl}`.
                if let Some(text) = literal_text(decl) {
                    let msg = if text.starts_with('{') {
                        // A rule's braces, as in a stylesheet.
                        let inner =
                            text.trim_matches(|c: char| c == '{' || c == '}' || c.is_whitespace());
                        format!(
                            "A `style` attribute holds declarations without braces, so the browser ignores `{text}`. Write `{inner}`"
                        )
                    } else {
                        format!(
                            "CSS declaration `{text}` has no `:`, so the browser ignores it. Write `property: value`"
                        )
                    };
                    self.error(errors, span(decl), ErrorKind::BadCssValue, msg);
                }
                continue;
            };
            let name = trim(&decl[..colon]);
            let mut value = trim(&decl[colon + 1..]);
            if let Some(bang) = find_top_level(value, b'!') {
                // `!important`
                value = trim(&value[..bang]);
            }
            // A property name with an interpolation is not known statically.
            let Some(name_text) = literal_text(name).filter(|n| !n.is_empty()) else {
                continue;
            };
            if let Some((prop, field_ty, vocab)) =
                self.css_property(css, &name_text, span(name), errors)
            {
                self.check_css_value(&prop, &field_ty, vocab.as_ref(), value, &holes, errors);
            }
        }
    }

    /// Look up a property: its lowercase name, its `CSSProperties` field type and its
    /// vocabulary. Reports an unknown property and returns `None`. Custom properties
    /// (`--*`) take any value but a `bool`; vendor-prefixed properties the schema does
    /// not declare are not checked.
    fn css_property(
        &self,
        css: &CssSchema,
        name: &str,
        range: TextRange,
        errors: &ErrorCollector,
    ) -> Option<(Name, Type, Option<Vocabulary>)> {
        if name.starts_with("--") {
            return Some((Name::new(name), self.heap.mk_any_implicit(), None));
        }
        let lower = Name::new(name.to_ascii_lowercase());
        if let Some(field) = self.typed_dict_field(css.properties, &lower) {
            if let Some(dep) = css.deprecated
                && let Some(dfield) = self.typed_dict_field(dep, &lower)
                && let Some(repl) = dfield.ty.as_unions().iter().find_map(|m| match m {
                    Type::Literal(lit) => match &lit.value {
                        Lit::Str(name) => Some(name.as_str()),
                        _ => None,
                    },
                    _ => None,
                })
            {
                self.error(
                    errors,
                    range,
                    ErrorKind::Deprecated,
                    format!("CSS property `{name}` is deprecated; write `{repl}` instead"),
                );
            }
            let vocab = self.css_vocabulary(css, &lower);
            return Some((lower, field.ty, vocab));
        }
        // Vendor-prefixed properties come and go faster than any schema.
        if is_vendor_prefixed(name) {
            return None;
        }
        let names = self.typed_dict_field_requiredness(css.properties);
        // React's camelCase and Python's snake_case both map to kebab-case.
        let mut kebab = String::new();
        for c in name.chars() {
            match c {
                '_' => kebab.push('-'),
                c if c.is_ascii_uppercase() => {
                    kebab.push('-');
                    kebab.push(c.to_ascii_lowercase());
                }
                c => kebab.push(c),
            }
        }
        let suggestion = if names.contains_key(&Name::new(&kebab)) {
            Some(Name::new(kebab))
        } else {
            nearest(&lower, &names.keys().cloned().collect::<Vec<_>>())
        };
        let hint = suggestion.map_or(String::new(), |s| format!(". Did you mean `{s}`?"));
        self.error(
            errors,
            range,
            ErrorKind::UnknownCssProperty,
            format!("Unknown CSS property `{name}`{hint}"),
        );
        None
    }

    /// The vocabulary of a property, from the literal members of its `CSSVocabulary`
    /// field. `None` if the schema has no vocabulary for it.
    fn css_vocabulary(&self, css: &CssSchema, prop: &Name) -> Option<Vocabulary> {
        let field = self.typed_dict_field(css.vocabulary?, prop)?;
        let mut vocab = Vocabulary {
            keywords: Vec::new(),
            parts: Vec::new(),
            kinds: Vec::new(),
            part_kinds: Vec::new(),
        };
        for member in field.ty.as_unions() {
            let Type::Literal(lit) = member else {
                continue;
            };
            let Lit::Str(word) = &lit.value else {
                continue;
            };
            match KINDS.iter().find(|(marker, _)| *marker == word.as_str()) {
                Some((_, kind)) => vocab.kinds.push(*kind),
                None if CSS_WIDE_KEYWORDS.contains(&word.as_str()) => {}
                None => match word.strip_prefix('+') {
                    Some(part) => match KINDS.iter().find(|(marker, _)| *marker == part) {
                        Some((_, kind)) => vocab.part_kinds.push(*kind),
                        None => vocab.parts.push(Name::new(part)),
                    },
                    None => vocab.keywords.push(Name::new(word)),
                },
            }
        }
        Some(vocab)
    }

    /// Check the value of one declaration, token by token. An interpolation that is a
    /// whole token is checked by its type, from `holes`.
    fn check_css_value(
        &self,
        prop: &Name,
        field_ty: &Type,
        vocab: Option<&Vocabulary>,
        value: &[HtmlAtom],
        holes: &SmallMap<TextRange, Type>,
        errors: &ErrorCollector,
    ) {
        let tokens = value_tokens(value);
        let lone = tokens.len() == 1;
        let mut tokens = tokens.iter().peekable();
        while let Some(token) = tokens.next() {
            // `100 px`: a unit split from its number.
            if let Some(text) = literal_text(token)
                && let Some((number, "")) = split_number(&text)
                && let Some(unit) = tokens.peek().and_then(|t| literal_text(t))
                && UNITS.iter().any(|(u, _)| *u == unit.to_ascii_lowercase())
            {
                let both = span(token).cover(span(tokens.next().expect("peeked")));
                self.error(
                    errors,
                    both,
                    ErrorKind::BadCssValue,
                    format!("CSS value `{number} {unit}` has a space before its unit, so the browser ignores it. Write `{number}{unit}`"),
                );
                continue;
            }
            let msg = match token {
                [HtmlAtom::Hole(interp)] => {
                    let ty = holes
                        .get(&interp.range)
                        .expect("every interpolation is inferred");
                    self.css_type_problem(prop, field_ty, vocab, ty, None, true, lone)
                }
                // Text joined to an interpolation, as in `{w}px`, is known only at runtime.
                _ => literal_text(token)
                    .and_then(|text| self.css_token_problem(prop, field_ty, vocab, &text, lone)),
            };
            if let Some(msg) = msg {
                self.error(errors, span(token), ErrorKind::BadCssValue, msg);
            }
        }
    }

    /// Why tdom renders a Python value of type `value_ty` as CSS the browser ignores,
    /// if it does: as a dict value (`in_text` false, where `None` omits the property)
    /// or as an interpolation in CSS text. `lone` says whether it is the whole value.
    #[allow(clippy::too_many_arguments)]
    fn css_type_problem(
        &self,
        prop: &Name,
        field_ty: &Type,
        vocab: Option<&Vocabulary>,
        value_ty: &Type,
        value: Option<&Expr>,
        in_text: bool,
        lone: bool,
    ) -> Option<String> {
        let bool_ty = self.heap.mk_class_type(self.stdlib.bool().clone());
        let float_ty = self.heap.mk_class_type(self.stdlib.float().clone());
        let str_ty = self.heap.mk_class_type(self.stdlib.str().clone());
        for member in value_ty.as_unions() {
            let lit = match member {
                Type::Literal(lit) => Some(&lit.value),
                _ => None,
            };
            if member.is_any() {
                continue;
            }
            if matches!(member, Type::None) {
                if in_text {
                    return Some(format!(
                        "CSS property `{prop}` got `None`, which tdom renders as the text `None`. Leave the declaration out of the string instead"
                    ));
                }
                continue;
            }
            if self.is_subset_eq(member, &bool_ty) {
                let shown = match lit {
                    Some(Lit::Bool(b)) => format!("`{}`", if *b { "True" } else { "False" }),
                    _ => "`True` or `False`".to_owned(),
                };
                // Name a real keyword, so the fix picks a CSS value rather than only `None`.
                let keyword = vocab
                    .and_then(|v| v.keywords.iter().find(|k| !k.contains(' ')))
                    .map_or("block", |k| k.as_str());
                let fix = if in_text {
                    format!(
                        "Interpolate a CSS value chosen by a condition, such as `{{\"{keyword}\" if cond else ...}}`"
                    )
                } else {
                    format!(
                        "Use a CSS value chosen by a condition, such as `\"{keyword}\" if cond else None` (`None` omits the property)"
                    )
                };
                let valid = vocab.map_or(String::new(), |v| {
                    format!(". Valid values include: {}", v.listing())
                });
                return Some(format!(
                    "CSS property `{prop}` got a `bool`, which tdom renders as {shown}. {fix}{valid}"
                ));
            }
            if self.is_subset_eq(member, &float_ty) {
                let zero = matches!(lit, Some(Lit::Int(n)) if n.as_i64() == Some(0))
                    || matches!(value, Some(Expr::NumberLiteral(n)) if matches!(n.value, Number::Float(f) if f == 0.0));
                let accepted = if lone {
                    self.is_subset_eq(member, field_ty)
                } else {
                    vocab.is_none_or(|v| v.has(Kind::Number) || v.has(Kind::Integer))
                };
                if zero || accepted {
                    continue;
                }
                let number = match lit {
                    Some(Lit::Int(n)) => Some(n.to_string()),
                    _ => None,
                };
                return Some(css_number_message(
                    prop,
                    vocab,
                    number.as_deref(),
                    &self.display(member.clone()).to_string(),
                    !in_text,
                ));
            }
            if let Some(Lit::Str(text)) = lit {
                let mut atoms = Vec::new();
                push_text(&mut atoms, text, TextRange::default());
                let tokens = value_tokens(&atoms);
                if let Some(msg) = tokens.iter().find_map(|t| {
                    let text = literal_text(t).expect("a literal holds no interpolation");
                    self.css_token_problem(prop, field_ty, vocab, &text, tokens.len() == 1)
                }) {
                    return Some(msg);
                }
                continue;
            }
            // A `str` known only at runtime may hold any CSS.
            if self.is_subset_eq(member, &str_ty) || self.is_subset_eq(member, field_ty) {
                continue;
            }
            return Some(format!(
                "CSS property `{prop}` got `{}`, but takes `{}`",
                self.display(member.clone()),
                self.display(field_ty.clone())
            ));
        }
        None
    }

    /// Why the browser ignores the CSS token `token` in the value of `prop`, if it
    /// does. `lone` says whether it is the whole value.
    fn css_token_problem(
        &self,
        prop: &Name,
        field_ty: &Type,
        vocab: Option<&Vocabulary>,
        token: &str,
        lone: bool,
    ) -> Option<String> {
        // Strings, colors such as `#fff`, functions such as `calc(…)`, author-defined
        // names such as `--anchor`, and vendor keywords are not checked.
        if token.starts_with(['"', '\'', '#'])
            || token.starts_with("--")
            || token.contains('(')
            || is_vendor_prefixed(token)
        {
            return None;
        }
        let lower = token.to_ascii_lowercase();
        if CSS_WIDE_KEYWORDS.contains(&lower.as_str()) {
            return None;
        }
        if let Some((number, unit)) = split_number(token) {
            if unit.is_empty() {
                if number.parse::<f64>().is_ok_and(|n| n == 0.0) {
                    return None;
                }
                let accepted = if lone {
                    let integral = !number.contains(['.', 'e', 'E']);
                    let class = if integral {
                        self.stdlib.int()
                    } else {
                        self.stdlib.float()
                    };
                    self.is_subset_eq(&self.heap.mk_class_type(class.clone()), field_ty)
                } else {
                    vocab.is_none_or(|v| v.has(Kind::Number) || v.has(Kind::Integer))
                };
                return (!accepted)
                    .then(|| css_number_message(prop, vocab, Some(number), number, false));
            }
            let lower_unit = unit.to_ascii_lowercase();
            let Some((_, kind)) = UNITS.iter().find(|(u, _)| *u == lower_unit) else {
                let unit_name = Name::new(&lower_unit);
                let units: Vec<Name> = UNITS.iter().map(|(u, _)| Name::new_static(u)).collect();
                let hint = nearest(&unit_name, &units)
                    .map_or(String::new(), |s| format!(" Did you mean `{number}{s}`?"));
                return Some(format!("`{token}` has an unknown CSS unit `{unit}`.{hint}"));
            };
            let vocab = vocab?;
            if vocab.accepts(*kind, lone) {
                return None;
            }
            if lone && vocab.has(*kind) {
                return Some(format!(
                    "`{token}` is not a complete value for CSS property `{prop}` on its own. Valid values include: {}",
                    vocab.listing()
                ));
            }
            let example = vocab.dimensions().next().map_or(String::new(), |k| {
                format!(
                    ", such as `{number}{}`",
                    k.describe().1.expect("a dimension has a unit")
                )
            });
            return Some(format!(
                "`{token}` is {}, but CSS property `{prop}` takes {}{example}",
                kind.describe().0,
                vocab.takes()
            ));
        }
        let is_ident = token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            && token.bytes().any(|c| c.is_ascii_alphabetic());
        let vocab = vocab?;
        if !is_ident
            || vocab.accepts(Kind::Ident, lone)
            || vocab
                .keywords
                .iter()
                .chain(&vocab.parts)
                .any(|k| k == lower.as_str())
        {
            return None;
        }
        let hint = vocab
            .suggest(&lower)
            .map_or(String::new(), |s| format!(" Did you mean `{s}`?"));
        Some(format!(
            "`{token}` is not a valid value for CSS property `{prop}`.{hint} Valid values include: {}",
            vocab.listing()
        ))
    }
}

/// The message for a bare number the property `prop` does not take: a unit to add
/// for a dimension, else what the property takes. `number` is its text, if known;
/// `shown` is how to name it otherwise. `python` says whether it is a Python value
/// (fixed by writing a string) or CSS text (fixed by adding a unit).
fn css_number_message(
    prop: &Name,
    vocab: Option<&Vocabulary>,
    number: Option<&str>,
    shown: &str,
    python: bool,
) -> String {
    let unit = vocab.map_or(Some("px"), |v| {
        v.dimensions()
            .next()
            .map(|k| k.describe().1.expect("a dimension has a unit"))
    });
    match (unit, number) {
        (Some(unit), Some(n)) if python => format!(
            "CSS property `{prop}` got the number `{n}`, which tdom renders with no unit, so the browser ignores it. Write a string with a unit, such as `\"{n}{unit}\"`"
        ),
        (Some(unit), None) if python => format!(
            "CSS property `{prop}` got a value of type `{shown}`, which tdom renders with no unit, so the browser ignores it. Write a string with a unit, such as `f\"{{value}}{unit}\"`"
        ),
        (Some(unit), Some(n)) => format!(
            "CSS property `{prop}` has the unitless value `{n}`, which the browser ignores. Add a unit, such as `{n}{unit}`"
        ),
        (Some(unit), None) => format!(
            "CSS property `{prop}` got a value of type `{shown}`, which tdom renders with no unit, so the browser ignores it. Add a unit after it, such as `{{value}}{unit}`"
        ),
        (None, _) => {
            let shown = number.map_or_else(
                || format!("a value of type `{shown}`"),
                |n| format!("`{n}`"),
            );
            match vocab {
                Some(v) if v.has(Kind::Integer) && !v.has(Kind::Number) => {
                    format!("CSS property `{prop}` takes a whole number, not {shown}")
                }
                Some(v) => format!(
                    "CSS property `{prop}` does not take a number such as {shown}. Valid values include: {}",
                    v.listing()
                ),
                None => unreachable!("a missing vocabulary suggests `px`"),
            }
        }
    }
}

/// The candidate nearest a misspelled `word`: one with two adjacent characters
/// swapped, which edit distance counts as two edits (`widht` for `width`), else the
/// nearest by edit distance.
fn nearest(word: &Name, candidates: &[Name]) -> Option<Name> {
    let swapped = |c: &Name| {
        let (a, b) = (word.as_bytes(), c.as_bytes());
        let diffs: Vec<usize> = (0..a.len().min(b.len()))
            .filter(|&i| a[i] != b[i])
            .collect();
        a.len() == b.len()
            && matches!(diffs[..], [i, j] if j == i + 1 && a[i] == b[j] && a[j] == b[i])
    };
    candidates
        .iter()
        .find(|c| swapped(c))
        .cloned()
        .or_else(|| best_suggestion(word, candidates.iter().map(|c| Candidate::measured(c, 0))))
}

/// Split a CSS token into a number and its unit, if it starts with a number:
/// `10px` into `10` and `px`, `.5` into `.5` and ``, `1e3` into `1e3` and ``, `50%`
/// into `50` and `%`.
fn split_number(token: &str) -> Option<(&str, &str)> {
    let bytes = token.as_bytes();
    let mut j = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits_start = j;
    while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
        j += 1;
    }
    if !bytes[digits_start..j].iter().any(|c| c.is_ascii_digit()) {
        return None;
    }
    // An exponent, as in `1e3`, unlike the `em` of `1em`.
    if matches!(bytes.get(j), Some(b'e' | b'E')) {
        let k = j + 1 + usize::from(matches!(bytes.get(j + 1), Some(b'+' | b'-')));
        if bytes.get(k).is_some_and(|c| c.is_ascii_digit()) {
            j = k;
            while bytes.get(j).is_some_and(|c| c.is_ascii_digit()) {
                j += 1;
            }
        }
    }
    let (number, unit) = token.split_at(j);
    (unit == "%" || unit.bytes().all(|c| c.is_ascii_alphabetic())).then_some((number, unit))
}

/// Whether a CSS name or keyword has a vendor prefix, such as `-webkit-box`.
fn is_vendor_prefixed(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["-webkit-", "-moz-", "-ms-", "-o-"]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// The atoms with every `/* comment */` turned into spaces, so the comment splits
/// nothing and joins nothing, and the other atoms keep their ranges.
fn blank_comments<'a>(atoms: &[HtmlAtom<'a>]) -> Vec<HtmlAtom<'a>> {
    let mut out = atoms.to_vec();
    let mut in_comment = false;
    let mut j = 0;
    while j < out.len() {
        let next = |k: usize| match out.get(k) {
            Some(HtmlAtom::Ch(c, _)) => Some(*c),
            _ => None,
        };
        let opens = !in_comment && next(j) == Some(b'/') && next(j + 1) == Some(b'*');
        let closes = in_comment && next(j) == Some(b'*') && next(j + 1) == Some(b'/');
        if opens || closes {
            in_comment = opens;
            blank(&mut out[j]);
            blank(&mut out[j + 1]);
            j += 2;
            continue;
        }
        if in_comment {
            blank(&mut out[j]);
        }
        j += 1;
    }
    out
}

/// Turn a text atom into a space with the same range.
fn blank(atom: &mut HtmlAtom) {
    if let HtmlAtom::Ch(c, _) = atom {
        *c = b' ';
    }
}

/// Split atoms at each byte `is_sep` accepts outside strings and brackets.
fn split_top_level<'b, 'a>(
    atoms: &'b [HtmlAtom<'a>],
    is_sep: impl Fn(u8) -> bool,
) -> Vec<&'b [HtmlAtom<'a>]> {
    let mut parts = Vec::new();
    let mut start = 0;
    for j in top_level_bytes(atoms) {
        let HtmlAtom::Ch(c, _) = atoms[j] else {
            unreachable!("top-level positions are text");
        };
        if is_sep(c) {
            parts.push(&atoms[start..j]);
            start = j + 1;
        }
    }
    parts.push(&atoms[start..]);
    parts
}

/// The tokens of a CSS value: its parts between whitespace, `,` and `/` outside
/// strings and brackets.
fn value_tokens<'b, 'a>(value: &'b [HtmlAtom<'a>]) -> Vec<&'b [HtmlAtom<'a>]> {
    split_top_level(value, |c| c.is_ascii_whitespace() || c == b',' || c == b'/')
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect()
}

/// The first position of byte `b` outside strings and brackets.
fn find_top_level(atoms: &[HtmlAtom], b: u8) -> Option<usize> {
    top_level_bytes(atoms).find(|&j| matches!(atoms[j], HtmlAtom::Ch(c, _) if c == b))
}

/// The positions of the text atoms outside strings and brackets.
fn top_level_bytes<'b>(atoms: &'b [HtmlAtom]) -> impl Iterator<Item = usize> + 'b {
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    atoms.iter().enumerate().filter_map(move |(j, atom)| {
        let HtmlAtom::Ch(c, _) = *atom else {
            return None;
        };
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            return None;
        }
        match c {
            b'"' | b'\'' => quote = Some(c),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => return Some(j),
            _ => {}
        }
        None
    })
}

/// The atoms without leading and trailing whitespace.
fn trim<'b, 'a>(atoms: &'b [HtmlAtom<'a>]) -> &'b [HtmlAtom<'a>] {
    let is_ws = |a: &HtmlAtom| matches!(a, HtmlAtom::Ch(c, _) if c.is_ascii_whitespace());
    let start = atoms.iter().position(|a| !is_ws(a)).unwrap_or(atoms.len());
    let end = atoms
        .iter()
        .rposition(|a| !is_ws(a))
        .map_or(start, |j| j + 1);
    &atoms[start..end]
}

/// The text of atoms that hold no interpolation.
fn literal_text(atoms: &[HtmlAtom]) -> Option<String> {
    let bytes: Option<Vec<u8>> = atoms
        .iter()
        .map(|a| match a {
            HtmlAtom::Ch(c, _) => Some(*c),
            HtmlAtom::Hole(_) => None,
        })
        .collect();
    // Splits and trims happen only at ASCII bytes, so the bytes are whole UTF-8.
    Some(String::from_utf8(bytes?).expect("CSS text splits only at ASCII bytes"))
}

/// The source range covered by non-empty atoms.
fn span(atoms: &[HtmlAtom]) -> TextRange {
    atoms[0].range().cover(atoms[atoms.len() - 1].range())
}

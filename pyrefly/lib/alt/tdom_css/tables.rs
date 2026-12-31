/*
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */

//! Token kinds and unit tables for CSS value checking.

/// Dimensions come first, in the order a unit is suggested for a bare number.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Length,
    Percentage,
    Time,
    Angle,
    Flex,
    Resolution,
    Frequency,
    Number,
    Integer,
    /// Names no list can hold, such as `<custom-ident>` or a font family.
    Ident,
    /// A quoted string. Only named in messages: strings are never checked.
    String,
    /// Color values, including two-color shorthands such as `scrollbar-color`.
    Color,
    /// Color pairs for two-color shorthands such as `scrollbar-color`.
    ColorPair,
}

pub(super) const KINDS: [(&str, Kind); 13] = [
    ("<length>", Kind::Length),
    ("<percentage>", Kind::Percentage),
    ("<time>", Kind::Time),
    ("<angle>", Kind::Angle),
    ("<flex>", Kind::Flex),
    ("<resolution>", Kind::Resolution),
    ("<frequency>", Kind::Frequency),
    ("<number>", Kind::Number),
    ("<integer>", Kind::Integer),
    ("<ident>", Kind::Ident),
    ("<string>", Kind::String),
    ("<color>", Kind::Color),
    ("<color-pair>", Kind::ColorPair),
];

impl Kind {
    /// How messages name the kind, and the unit of its example value, if it has one.
    pub(super) fn describe(self) -> (&'static str, Option<&'static str>) {
        match self {
            Kind::Length => ("a length", Some("px")),
            Kind::Percentage => ("a percentage", Some("%")),
            Kind::Time => ("a time", Some("ms")),
            Kind::Angle => ("an angle", Some("deg")),
            Kind::Flex => ("a fraction of the free space", Some("fr")),
            Kind::Resolution => ("a resolution", Some("dppx")),
            Kind::Frequency => ("a frequency", Some("hz")),
            Kind::Number => ("a number", None),
            Kind::Integer => ("a whole number", None),
            Kind::Ident => ("a name", None),
            Kind::String => ("a quoted string", None),
            Kind::Color => ("a color", None),
            Kind::ColorPair => ("two colors", None),
        }
    }
}

/// CSS units and the kind of dimension each measures.
pub(super) const UNITS: [(&str, Kind); 63] = [
    ("%", Kind::Percentage),
    ("px", Kind::Length),
    ("em", Kind::Length),
    ("rem", Kind::Length),
    ("ex", Kind::Length),
    ("rex", Kind::Length),
    ("ch", Kind::Length),
    ("rch", Kind::Length),
    ("cap", Kind::Length),
    ("rcap", Kind::Length),
    ("ic", Kind::Length),
    ("ric", Kind::Length),
    ("lh", Kind::Length),
    ("rlh", Kind::Length),
    ("vw", Kind::Length),
    ("vh", Kind::Length),
    ("vi", Kind::Length),
    ("vb", Kind::Length),
    ("vmin", Kind::Length),
    ("vmax", Kind::Length),
    ("svw", Kind::Length),
    ("svh", Kind::Length),
    ("svi", Kind::Length),
    ("svb", Kind::Length),
    ("svmin", Kind::Length),
    ("svmax", Kind::Length),
    ("lvw", Kind::Length),
    ("lvh", Kind::Length),
    ("lvi", Kind::Length),
    ("lvb", Kind::Length),
    ("lvmin", Kind::Length),
    ("lvmax", Kind::Length),
    ("dvw", Kind::Length),
    ("dvh", Kind::Length),
    ("dvi", Kind::Length),
    ("dvb", Kind::Length),
    ("dvmin", Kind::Length),
    ("dvmax", Kind::Length),
    ("cqw", Kind::Length),
    ("cqh", Kind::Length),
    ("cqi", Kind::Length),
    ("cqb", Kind::Length),
    ("cqmin", Kind::Length),
    ("cqmax", Kind::Length),
    ("cm", Kind::Length),
    ("mm", Kind::Length),
    ("q", Kind::Length),
    ("in", Kind::Length),
    ("pt", Kind::Length),
    ("pc", Kind::Length),
    ("s", Kind::Time),
    ("ms", Kind::Time),
    ("deg", Kind::Angle),
    ("grad", Kind::Angle),
    ("rad", Kind::Angle),
    ("turn", Kind::Angle),
    ("fr", Kind::Flex),
    ("dpi", Kind::Resolution),
    ("dpcm", Kind::Resolution),
    ("dppx", Kind::Resolution),
    ("x", Kind::Resolution),
    ("hz", Kind::Frequency),
    ("khz", Kind::Frequency),
];

/// The keywords every CSS property accepts as its whole value. Errors leave them out
/// of the values they list, since they never fix a typo.
pub(super) const CSS_WIDE_KEYWORDS: [&str; 5] =
    ["inherit", "initial", "unset", "revert", "revert-layer"];

#[cfg(test)]
mod tests {
    use super::Kind;

    #[test]
    fn single_color_kind_is_named_a_color() {
        assert_eq!(Kind::Color.describe().0, "a color");
        assert_eq!(Kind::ColorPair.describe().0, "two colors");
    }
}

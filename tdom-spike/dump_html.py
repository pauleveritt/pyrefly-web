"""Reduce @markuplint/html-spec's index.json to data/html.json for gen_html.py.

markuplint's data (MIT) describes HTML, SVG and MathML elements with validation
detail Pyrefly does not use: content models, conditions, microsyntax names. This
keeps the HTML elements and attributes a template may write today and reduces
each attribute's value to one of the kinds gen_html.py knows how to type:

- ``boolean``: a presence attribute such as ``disabled``.
- ``enum``: closed keywords, lowercased, as HTML matches them ignoring case.
- ``integer`` and ``number``: numeric text.
- ``any``: any text, the empty string included.
- ``text``: any other microsyntax (URLs, IDs, dates, token lists), as ``str``.

Each element also lists the ARIA states it provides natively, such as an
``input``'s ``checked`` for ``aria-checked``: markuplint's ``without`` rules that
replace a state with an attribute, and its ``implicitProperties``. An element that
provides one under some condition, such as ``input`` of type checkbox, lists it.

Dropped: SVG and MathML, and elements and attributes markuplint marks obsolete,
non-standard, or (for elements) experimental proposals. An attribute is
``required`` only when markuplint requires it without a condition.

Usage: python dump_html.py path/to/@markuplint/html-spec/index.json
"""

import json
import sys
from pathlib import Path

OUT = Path(__file__).parent / "data" / "html.json"
GROUPS = ["#HTMLGlobalAttrs", "#GlobalEventAttrs"]
INTEGER = {"integer", "Int", "Uint", "TabIndex"}
NUMBER = {"float", "Number"}
# Widest last: alternatives combine to the widest kind among them.
RANK = ["boolean", "enum", "integer", "number", "text", "any"]


def kind(t: object) -> dict:
    """The kind of one markuplint value type."""
    match t:
        case "Boolean":
            return {"kind": "boolean"}
        case "Any":
            return {"kind": "any"}
        case str() if t in INTEGER:
            return {"kind": "integer"}
        case str() if t in NUMBER:
            return {"kind": "number"}
        case str():
            return {"kind": "text"}
        case {"enum": values}:
            return {"kind": "enum", "values": sorted({v.lower() for v in values})}
        case {"type": inner}:
            return kind(inner)
        case {"token": _} | {"pattern": _}:
            return {"kind": "text"}
        case list():
            # Alternatives, some under a condition, such as input's value per type.
            kinds = [kind(alt["type"] if "condition" in alt else alt) for alt in t]
            if all(k["kind"] == "enum" for k in kinds):
                return {
                    "kind": "enum",
                    "values": sorted({v for k in kinds for v in k["values"]}),
                }
            return max(kinds, key=lambda k: RANK.index(k["kind"]))
    raise ValueError(f"unknown markuplint type {t!r}")


def attrs(spec: dict) -> dict:
    return {
        name: kind(a["type"])
        | (
            {"required": True}
            if a.get("required") is True and "condition" not in a
            else {}
        )
        for name, a in sorted(spec.items())
        if "type" in a and not a.get("obsolete") and not a.get("nonStandard")
    }


def native(aria: object, out: set[str]) -> set[str]:
    """The ARIA states an element's ``aria`` data says it provides natively."""
    if isinstance(aria, dict):
        for rule in aria.get("without") or []:
            if rule.get("alt", {}).get("method") == "set-attr":
                out.add(rule["name"])
        if isinstance(aria.get("implicitProperties"), dict):
            out.update(aria["implicitProperties"])
        for value in aria.values():
            native(value, out)
    elif isinstance(aria, list):
        for value in aria:
            native(value, out)
    return out


def main() -> None:
    source = json.loads(Path(sys.argv[1]).read_text())
    package = json.loads((Path(sys.argv[1]).parent / "package.json").read_text())
    groups = source["def"]["#globalAttrs"]
    elements = {}
    natives = {}
    for spec in sorted(source["specs"], key=lambda s: s["name"]):
        if ":" in spec["name"] or any(
            spec.get(k) for k in ("obsolete", "nonStandard", "experimental")
        ):
            continue
        own = dict(spec["attributes"])
        # Shared groups other than the globals, such as table cells' colspan.
        for group, names in spec["globalAttrs"].items():
            if group not in GROUPS and group != "#ARIAAttrs" and names:
                own |= {
                    n: groups[group][n]
                    for n in (groups[group] if names is True else names)
                }
        elements[spec["name"]] = attrs(own)
        if provided := native(spec["aria"], set()):
            natives[spec["name"]] = sorted(provided)
    data = {
        "source": f"{package['name']} {package['version']} (MIT)",
        "globals": attrs(groups["#HTMLGlobalAttrs"]),
        "events": attrs(groups["#GlobalEventAttrs"]),
        "elements": elements,
        "native": natives,
    }
    OUT.write_text(json.dumps(data, indent=1) + "\n")


if __name__ == "__main__":
    main()

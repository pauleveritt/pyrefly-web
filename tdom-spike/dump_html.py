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

Each element also lists the ARIA states it provides natively: its unconditional
``properties`` and ``implicitProperties`` plus, under simple ``[type=...]``
conditions, the states tied to that ``type`` value. It also lists allowed explicit
roles for elements whose ``permittedRoles`` is a list.

Dropped: SVG and MathML, and elements and attributes markuplint marks obsolete,
non-standard, or (for elements) experimental proposals. An attribute is
``required`` only when markuplint requires it without a condition.

Usage: python dump_html.py path/to/@markuplint/html-spec/index.json
"""

import json
import re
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


TYPE_CONDITION = re.compile(r"^\[type=(['\"])([a-zA-Z0-9-]+)\1 i\]$")


def property_natives(props: object) -> set[str]:
    """ARIA states supplied natively by one markuplint ``properties`` block."""
    out = set()
    if isinstance(props, dict):
        for rule in props.get("without") or []:
            if rule.get("alt", {}).get("method") == "set-attr":
                out.add(rule["name"])
    return out


def allowed_roles(aria: dict, fallback_perm: object, fallback_imp: object) -> list[str] | None:
    """Allowed explicit roles from a markuplint aria block, or None if unrestricted."""
    perm = aria.get("permittedRoles", fallback_perm)
    imp = aria.get("implicitRole", fallback_imp)
    if not isinstance(perm, list):
        return None
    return sorted({v for v in perm if isinstance(v, str)} | ({imp} if isinstance(imp, str) else set()))


def main() -> None:
    source = json.loads(Path(sys.argv[1]).read_text())
    package = json.loads((Path(sys.argv[1]).parent / "package.json").read_text())
    groups = source["def"]["#globalAttrs"]
    elements = {}
    natives = {}
    native_by_type = {}
    permitted = {}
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
        aria = spec["aria"] if isinstance(spec.get("aria"), dict) else {}
        base_native = property_natives(aria.get("properties"))
        if isinstance(aria.get("implicitProperties"), dict):
            base_native |= set(aria["implicitProperties"])
        if base_native:
            natives[spec["name"]] = sorted(base_native)
        conds = aria.get("conditions") if isinstance(aria.get("conditions"), dict) else {}
        simple_conds = {
            m.group(2).lower(): cond
            for key, cond in conds.items()
            if (m := TYPE_CONDITION.match(key)) and isinstance(cond, dict)
        }
        if simple_conds:
            native_by_type[spec["name"]] = {
                t: sorted(property_natives(cond.get("properties")))
                for t, cond in simple_conds.items()
            }
        if isinstance(aria.get("permittedRoles"), list):
            permitted[spec["name"]] = {
                "base": allowed_roles(aria, None, None),
                "types": {
                    t: allowed_roles(
                        cond, aria.get("permittedRoles"), aria.get("implicitRole")
                    )
                    for t, cond in simple_conds.items()
                },
            }
    data = {
        "source": f"{package['name']} {package['version']} (MIT)",
        "globals": attrs(groups["#HTMLGlobalAttrs"]),
        "events": attrs(groups["#GlobalEventAttrs"]),
        "elements": elements,
        "native": natives,
        "native_by_type": native_by_type,
        "permitted": permitted,
    }
    OUT.write_text(json.dumps(data, indent=1) + "\n")


if __name__ == "__main__":
    main()

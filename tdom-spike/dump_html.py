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


ATTR_PRESENCE = re.compile(r"\[([a-zA-Z0-9-]+)\]")
ATTR_VALUE = re.compile(r"\[([a-zA-Z0-9-]+)=(['\"])([^'\"]*)\2( i)?\]")
NEG_PRESENCE = re.compile(r":not\(\[([a-zA-Z0-9-]+)\]\)")
IS_OPEN = ":is("


def simple_predicates(selector: str) -> dict | None:
    """Parse a selector made only of simple attribute predicates and :is() groups.

    Returns a map of predicate field keys to JSON specs consumed by the checker:
    ``{"present": True}`` (attribute present and not omitted),
    ``{"values": [...]}`` (literal value in set),
    ``{"values": [...], "absent": True}`` (attribute absent or value in set),
    and ``!attr`` / ``?attr`` prefixes for negated-presence and OR-group fields.
    Returns ``None`` when the selector has structure this model does not cover.
    """
    preds: dict = {}
    pos = 0
    n = len(selector)

    def put(key: str, spec: dict) -> bool:
        if key in preds:
            return False
        preds[key] = spec
        return True

    while pos < n:
        while pos < n and selector[pos].isspace():
            pos += 1
        if pos >= n:
            break
        if selector.startswith(IS_OPEN, pos):
            depth = 1
            scan = pos + len(IS_OPEN)
            end = -1
            while scan < n and depth > 0:
                if selector[scan] == "(":
                    depth += 1
                elif selector[scan] == ")":
                    depth -= 1
                    if depth == 0:
                        end = scan
                scan += 1
            if end == -1:
                return None
            inner = selector[pos + len(IS_OPEN) : end]
            # Allow :not([attr]) inside :is alternatives, but no other parens.
            cleaned = NEG_PRESENCE.sub("ALTERNATIVE", inner)
            if "(" in cleaned or ")" in cleaned:
                return None
            parts = [p.strip() for p in inner.split(",")]
            attr = None
            values: list[str] = []
            allow_absent = False
            for part in parts:
                m = ATTR_VALUE.fullmatch(part)
                if m:
                    a = m.group(1)
                    val = m.group(3).lower()
                else:
                    m = NEG_PRESENCE.fullmatch(part)
                    if not m:
                        return None
                    a = m.group(1)
                    val = None
                if attr is not None and a != attr:
                    return None
                attr = a
                if val is None:
                    allow_absent = True
                else:
                    values.append(val)
            if attr is None:
                return None
            spec = {"values": sorted(set(values))}
            if allow_absent:
                spec["absent"] = True
            if not put("?" + attr, spec):
                return None
            pos = end + 1
            continue
        m = NEG_PRESENCE.match(selector, pos)
        if m:
            if not put("!" + m.group(1), {"present": True}):
                return None
            pos = m.end()
            continue
        m = ATTR_VALUE.match(selector, pos)
        if m:
            if not put(m.group(1), {"values": [m.group(3).lower()]}):
                return None
            pos = m.end()
            continue
        m = ATTR_PRESENCE.match(selector, pos)
        if m:
            if not put(m.group(1), {"present": True}):
                return None
            pos = m.end()
            continue
        return None
    return preds if preds else None


TYPE_CONDITION = re.compile(r"^\[type=(['\"])([a-zA-Z0-9-]+)\1 i\]$")
LEADING_ATTR = re.compile(r"^\[([a-z0-9-]+)\]")
TYPE_PREFIX = re.compile(r'^\[type=([\'"])([a-z0-9-]+)\1 i\]')


def property_natives(props: object) -> set[str]:
    """ARIA states supplied natively by one markuplint ``properties`` block."""
    out = set()
    if isinstance(props, dict):
        for rule in props.get("without") or []:
            if rule.get("alt", {}).get("method") == "set-attr":
                out.add(rule["name"])
    return out


def role_names(perm: list) -> set[str]:
    out = set()
    for item in perm:
        if isinstance(item, str):
            out.add(item)
        elif isinstance(item, dict) and isinstance(item.get("name"), str):
            out.add(item["name"])
    return out


def resolve_allowed(perm: object, imp: object) -> list[str] | None:
    """Explicit roles allowed by one markuplint aria value, per ml-spec.

    ``None`` means unrestricted; ``[]`` means no role is permitted; otherwise a
    sorted list of role names. ``permittedRoles: False`` permits no role at all,
    even one matching ``implicitRole``.
    """
    if perm is True or isinstance(perm, dict):
        return None
    if perm is False:
        return []
    names = role_names(perm) if isinstance(perm, list) else set()
    if isinstance(imp, str):
        names.add(imp)
        if imp in ("presentation", "none"):
            names |= {"presentation", "none"}
    return sorted(names)


def perm_spec(perm: object) -> dict:
    if perm is True or isinstance(perm, dict):
        return {"k": "all"}
    if perm is False:
        return {"k": "none"}
    roles = sorted(role_names(perm)) if isinstance(perm, list) else []
    return {"k": "list", "roles": roles} if roles else {"k": "none"}


def imp_spec(imp: object) -> dict:
    if not isinstance(imp, str):
        return {"k": "none"}
    roles = ["none", "presentation"] if imp in ("none", "presentation") else [imp]
    return {"k": "list", "roles": roles}


def main() -> None:
    source = json.loads(Path(sys.argv[1]).read_text())
    package = json.loads((Path(sys.argv[1]).parent / "package.json").read_text())
    groups = source["def"]["#globalAttrs"]
    elements = {}
    natives = {}
    native_by_type = {}
    native_rules = {}
    permitted = {}
    for spec in sorted(source["specs"], key=lambda s: s["name"]):
        if ":" in spec["name"] or any(
            spec.get(k) for k in ("obsolete", "nonStandard", "experimental")
        ):
            continue
        own = dict(spec["attributes"])
        for group, names in spec["globalAttrs"].items():
            if group not in GROUPS and group != "#ARIAAttrs" and names:
                own |= {
                    n: groups[group][n]
                    for n in (groups[group] if names is True else names)
                }
        elements[spec["name"]] = attrs(own)
        aria = spec["aria"] if isinstance(spec.get("aria"), dict) else {}
        perm = aria.get("permittedRoles")
        imp = aria.get("implicitRole")
        base_native = property_natives(aria.get("properties"))
        if isinstance(aria.get("implicitProperties"), dict):
            base_native |= set(aria["implicitProperties"])
        conds = (
            aria.get("conditions") if isinstance(aria.get("conditions"), dict) else {}
        )
        simple_conds = {}
        tag_native_rules = []
        tag_permitted_rules = []
        for key, cond in conds.items():
            if not isinstance(cond, dict):
                continue
            m = TYPE_CONDITION.match(key)
            if m:
                simple_conds[m.group(2).lower()] = cond
            preds = simple_predicates(key)
            if not m and "[type=" not in key:
                states = property_natives(cond.get("properties"))
                if preds is not None and states:
                    tag_native_rules.append({"preds": preds, "out": sorted(states)})
                elif states and preds is None:
                    base_native |= states
            if "permittedRoles" in cond or "implicitRole" in cond:
                rule = {"preds": preds}
                if "permittedRoles" in cond:
                    rule["perm"] = perm_spec(cond["permittedRoles"])
                if "implicitRole" in cond:
                    rule["imp"] = imp_spec(cond["implicitRole"])
                tag_permitted_rules.append(rule)
        if base_native:
            natives[spec["name"]] = sorted(base_native)
        if simple_conds:
            native_by_type[spec["name"]] = {
                t: sorted(property_natives(cond.get("properties")))
                for t, cond in simple_conds.items()
            }
        if tag_native_rules:
            native_rules[spec["name"]] = tag_native_rules
        has_perm_data = perm is not None or any(
            "perm" in r or "imp" in r for r in tag_permitted_rules
        )
        if has_perm_data:
            permitted[spec["name"]] = {
                "perm": perm_spec(perm),
                "imp": imp_spec(imp),
                "rules": tag_permitted_rules,
            }
    data = {
        "source": f"{package['name']} {package['version']} (MIT)",
        "globals": attrs(groups["#HTMLGlobalAttrs"]),
        "events": attrs(groups["#GlobalEventAttrs"]),
        "elements": elements,
        "native": natives,
        "native_by_type": native_by_type,
        "native_rules": native_rules,
        "permitted": permitted,
    }
    OUT.write_text(json.dumps(data, indent=1) + "\n")


if __name__ == "__main__":
    main()

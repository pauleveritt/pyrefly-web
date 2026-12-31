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
IS_OPEN = ":is("


def simple_predicates(selector: str) -> dict[str, list[str] | None] | None:
    """Parse a selector that is only a conjunction of simple [attr] / [attr='v'] tokens
    and :is() groups of [attr='v'] alternatives on the same attribute.

    Returns ``{attr: values_or_None}`` (``None`` values mean attribute presence), or
    ``None`` when the selector has structure this simple model does not cover.
    """
    preds: dict[str, list[str] | None] = {}
    pos = 0
    n = len(selector)
    while pos < n:
        while pos < n and selector[pos].isspace():
            pos += 1
        if pos >= n:
            break
        vals: list[str] | None
        if selector.startswith(IS_OPEN, pos):
            end = selector.find(")", pos)
            if end == -1:
                return None
            inner = selector[pos + len(IS_OPEN) : end]
            if "(" in inner or ")" in inner:
                return None
            parts = [p.strip() for p in inner.split(",")]
            attr = None
            collected = []
            for part in parts:
                m = ATTR_VALUE.fullmatch(part)
                if not m:
                    return None
                if attr is not None and m.group(1) != attr:
                    return None
                attr = m.group(1)
                collected.append(m.group(3).lower())
            pos = end + 1
            vals = collected
        else:
            m = ATTR_VALUE.match(selector, pos)
            if m:
                pos = m.end()
                attr = m.group(1)
                vals = [m.group(3).lower()]
            else:
                m = ATTR_PRESENCE.match(selector, pos)
                if not m:
                    return None
                pos = m.end()
                attr = m.group(1)
                vals = None
        if attr in preds:
            return None
        preds[attr] = vals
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


def main() -> None:
    source = json.loads(Path(sys.argv[1]).read_text())
    package = json.loads((Path(sys.argv[1]).parent / "package.json").read_text())
    groups = source["def"]["#globalAttrs"]
    elements = {}
    natives = {}
    native_by_type = {}
    native_rules = {}
    role_rules = {}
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
        conds = (
            aria.get("conditions") if isinstance(aria.get("conditions"), dict) else {}
        )
        simple_conds = {}
        tag_native_rules = []
        tag_role_rules = []
        for key, cond in conds.items():
            if not isinstance(cond, dict):
                continue
            m = TYPE_CONDITION.match(key)
            if m:
                t = m.group(2).lower()
                simple_conds[t] = cond
                continue
            preds = simple_predicates(key)
            is_role_cond = "permittedRoles" in cond or "implicitRole" in cond
            if "[type=" in key and preds is None:
                continue
            states = property_natives(cond.get("properties"))
            if preds is not None and states:
                tag_native_rules.append({"preds": preds, "out": sorted(states)})
            elif states and preds is None and "[type=" not in key:
                base_native |= states
            if is_role_cond and preds is not None:
                cand = resolve_allowed(
                    cond.get("permittedRoles", perm), cond.get("implicitRole", imp)
                )
                if cand is None or cand:
                    tag_role_rules.append({"preds": preds, "out": cand})
        if tag_native_rules:
            native_rules[spec["name"]] = tag_native_rules
        if tag_role_rules:
            role_rules[spec["name"]] = tag_role_rules
        if base_native:
            natives[spec["name"]] = sorted(base_native)
        if simple_conds:
            native_by_type[spec["name"]] = {
                t: sorted(property_natives(cond.get("properties")))
                for t, cond in simple_conds.items()
            }
        perm = aria.get("permittedRoles")
        imp = aria.get("implicitRole")

        def widen_type(t: str | None) -> list[str] | None:
            cond = simple_conds.get(t) if t is not None else None
            perm_c = cond.get("permittedRoles", perm) if cond else perm
            imp_c = cond.get("implicitRole", imp) if cond else imp
            allowed = resolve_allowed(perm_c, imp_c)
            if allowed is None:
                return None
            out = set(allowed)
            for sel, cond_o in conds.items():
                if TYPE_CONDITION.match(sel) or not isinstance(cond_o, dict):
                    continue
                if simple_predicates(sel) is not None:
                    continue
                if "permittedRoles" not in cond_o and "implicitRole" not in cond_o:
                    continue
                prefix = TYPE_PREFIX.match(sel)
                if prefix and (t is None or prefix.group(2).lower() != t):
                    continue
                cand = resolve_allowed(
                    cond_o.get("permittedRoles", perm), cond_o.get("implicitRole", imp)
                )
                if cand is None:
                    return None
                out |= set(cand)
            return sorted(out)

        type_names = set(simple_conds)
        for sel in conds:
            prefix = TYPE_PREFIX.match(sel)
            if prefix:
                type_names.add(prefix.group(2).lower())
        if isinstance(perm, list) or perm is False or type_names:
            base_allowed = widen_type("text" if type_names else None)
            types_allowed = {t: widen_type(t) for t in sorted(type_names)}
            if base_allowed is not None or types_allowed:
                permitted[spec["name"]] = {
                    "base": base_allowed,
                    "types": types_allowed,
                }
    data = {
        "source": f"{package['name']} {package['version']} (MIT)",
        "globals": attrs(groups["#HTMLGlobalAttrs"]),
        "events": attrs(groups["#GlobalEventAttrs"]),
        "elements": elements,
        "native": natives,
        "native_by_type": native_by_type,
        "native_rules": native_rules,
        "role_rules": role_rules,
        "permitted": permitted,
    }
    OUT.write_text(json.dumps(data, indent=1) + "\n")


if __name__ == "__main__":
    main()

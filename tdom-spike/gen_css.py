"""Generate the CSS block of intrinsics.py from mdn-data.

Usage: python gen_css.py [--check] [--patch <css-tree patch.json>] [--css-tree <css-tree package dir>] <mdn-data package dir> [intrinsics.py]

With --css-tree, css_complete.js asks css-tree's lexer which keywords, kinds,
and lone numbers are complete values on their own, marking the rest with `+`.

Pass --patch with css-tree's data/patch.json to supply types mdn-data lacks (such as <autospace>).

Three TypedDicts come out, each keyed by property name and generated from the value
grammars in mdn-data's ``css/properties.json``, with ``<name>`` and ``<'property'>``
references expanded through ``css/syntaxes.json`` (plus optional css-tree patch
types):

``CSSProperties`` -- the Python values tdom renders correctly:

- a grammar of keywords only (``static | relative | ...``) gives a closed
  ``Literal[...]``, plus the CSS-wide keywords;
- a grammar in which a lone ``<number>`` or ``<integer>`` is a complete value
  (``opacity``, ``z-index``, ``flex``, but not ``rotate`` or ``font``) also accepts
  ``float`` or ``int``, which tdom renders without a unit;
- anything else is ``str``.

``CSSVocabulary`` -- what the property's value text may contain, as a ``Literal`` of
its keywords (lowercased) plus markers for the kinds of token it takes: ``<length>``,
``<percentage>``, ``<number>``, ``<integer>``, ``<time>``, ``<angle>``,
``<frequency>``, ``<resolution>``, ``<flex>``, ``<string>``, ``<color>``,
``<color-pair>`` for two-color grammars, and ``<ident>`` when it also takes
identifiers no list can hold (``<custom-ident>``, font family names, anything this
generator does not know). The checker uses it to name the right unit and to reject
a misspelled keyword in a multi-token value.

``CSSDeprecated`` maps a deprecated property to its replacement property name,
such as ``grid-gap`` to ``gap``.

Every ``CSSProperties`` field also accepts ``None``, which tdom omits. Obsolete
properties such as ``grid-gap`` are kept: browsers still honor them.
"""

import json
import re
import sys
from functools import cache
from pathlib import Path

BEGIN = "# BEGIN GENERATED CSS (gen_css.py; do not edit)\n"
END = "# END GENERATED CSS\n"

# Token kinds the checker understands. Any other leaf type may hold identifiers.
KINDS = {
    "length",
    "percentage",
    "number",
    "integer",
    "time",
    "angle",
    "frequency",
    "resolution",
    "flex",
    "string",
}
# Leaf types that hold no bare identifier or number, so they add no marker.
INERT = {"url", "hex-color", "dashed-ident"}
# Leaf types mdn-data names but does not define, and the kind they stand for.
ALIASES = {"x": "number", "y": "number"}
# Values browsers accept that mdn-data 2.39.0 does not list yet, or no longer lists.
EXTRA_KEYWORDS = {
    "appearance": ["base-select"],
    "overflow": ["overlay"],
    "overflow-x": ["overlay"],
    "overflow-y": ["overlay"],
    "word-break": ["break-word"],
    # Legacy SVG values, which browsers map to the modern ones.
    "writing-mode": ["lr", "lr-tb", "rl", "tb", "tb-rl"],
}

ARGV = sys.argv[1:]
CHECK = "--check" in ARGV
ARGS = []
patch_path = None
css_tree_dir = None
_i = 0
while _i < len(ARGV):
    if ARGV[_i] == "--patch" and _i + 1 < len(ARGV):
        patch_path = Path(ARGV[_i + 1])
        _i += 2
    elif ARGV[_i] == "--css-tree" and _i + 1 < len(ARGV):
        css_tree_dir = ARGV[_i + 1]
        _i += 2
    elif ARGV[_i] == "--check":
        _i += 1
    else:
        ARGS.append(ARGV[_i])
        _i += 1

mdn = Path(ARGS[0]) / "css"
properties = json.loads((mdn / "properties.json").read_text())
syntaxes = dict(json.loads((mdn / "syntaxes.json").read_text()))
if patch_path is not None:
    for _k, _v in json.loads(patch_path.read_text()).get("types", {}).items():
        if isinstance(_v, dict) and "syntax" in _v:
            syntaxes.setdefault(_k, _v)

TOKEN = re.compile(
    r"\s*(\|\||\||&&|\[|\]|<'[^']+'>|<[^>]+>|[A-Za-z-][A-Za-z0-9-]*\(|"
    r"[A-Za-z-][A-Za-z0-9-]*|'[^']*'|\{[^}]*\}|[?*+#!,/()]|[^\s])"
)


def grammar(quoted: bool, name: str) -> str | None:
    """The grammar a reference names: a property's for ``<'p'>``, else a syntax's."""
    table = properties if quoted else syntaxes
    return table.get(name, {}).get("syntax")


@cache
def parse(syntax: str):
    """Parse a value definition into nodes: ``("|" | "||" | "&&" | "seq", [nodes])``,
    ``("kw", word)``, ``("ref", quoted, name)``, ``("func",)``, ``("comma",)``, ``("lit",)``, or
    ``("group", node)``; each wrapped as ``(node, min, max)`` repetitions."""
    tokens = [t for t in TOKEN.findall(syntax)]
    pos = 0

    def peek():
        return tokens[pos] if pos < len(tokens) else None

    def take():
        nonlocal pos
        pos += 1
        return tokens[pos - 1]

    def multiplier(node):
        lo, hi = 1, 1
        while peek() and (peek() in "?*+#!" or peek().startswith("{")):
            m = take()
            if m == "?":
                lo, hi = 0, 1
            elif m == "*":
                lo, hi = 0, 9
            elif m in "+#":
                lo, hi = 1, 9
            elif m.startswith("{"):
                parts = m[1:-1].split(",")
                lo = int(parts[0])
                hi = 9 if len(parts) > 1 else lo
        return (node, lo, hi)

    def component():
        t = take()
        if t == "[":
            inner = alternatives()
            assert take() == "]", syntax
            return multiplier(("group", inner))
        if t.endswith("("):
            depth = 1
            while depth and peek() is not None:
                u = take()
                depth += u.endswith("(") - (u == ")")
            return multiplier(("func",))
        if t.startswith("<"):
            quoted = t.startswith("<'")
            name = re.sub(r" \[.*\]", "", t.strip("<>'"))
            if name.endswith("()"):
                return multiplier(("func",))
            return multiplier(("ref", quoted, name))
        if re.fullmatch(r"[A-Za-z-][A-Za-z0-9-]*", t):
            return multiplier(("kw", t.lower()))
        return multiplier(("comma",) if t == "," else ("lit",))

    def level(ops, below):
        def parse_level():
            parts = [below()]
            while peek() == ops:
                take()
                parts.append(below())
            return parts[0] if len(parts) == 1 else ((ops, parts), 1, 1)

        return parse_level

    def seq():
        parts = []
        while peek() not in (None, "]", "|", "||", "&&"):
            parts.append(component())
        return parts[0] if len(parts) == 1 else (("seq", parts), 1, 1)

    alternatives = level("|", level("||", level("&&", seq)))
    node = alternatives()
    return node


def expand(quoted: bool, name: str):
    text = grammar(quoted, name)
    return parse(text) if text else None


def lone(rep, seen=()) -> frozenset:
    """The keywords, and ``<number>`` or ``<integer>``, that alone form a complete value."""
    node, lo, hi = rep
    if lo > 1 or hi < 1:
        return frozenset()
    kind = node[0]
    if kind == "kw":
        return frozenset([node[1]])
    if kind == "ref":
        key = (node[1], node[2])
        return frozenset() if key in seen else lone_ref(key, seen + (key,))
    if kind == "group":
        return lone(node[1], seen)
    if kind in ("|", "||"):
        return frozenset().union(*(lone(p, seen) for p in node[1]))
    if kind in ("&&", "seq"):
        parts = node[1]
        found = frozenset()
        for i, p in enumerate(parts):
            if all(optional(q) for j, q in enumerate(parts) if j != i):
                found |= lone(p, seen)
        return found
    return frozenset()


def lone_ref(key, seen) -> frozenset:
    quoted, name = key
    if not quoted and name in ("number", "integer"):
        return frozenset([f"<{name}>"])
    node = expand(quoted, name)
    return lone(node, seen) if node else frozenset()


def optional(rep) -> bool:
    node, lo, _ = rep
    # A comma next to an omitted component is omitted too (`<bg-layer>#? , <final-bg-layer>`).
    if lo == 0 or node[0] == "comma":
        return True
    if node[0] == "group":
        return optional(node[1])
    if node[0] in ("seq", "&&"):
        return all(optional(p) for p in node[1])
    if node[0] in ("|", "||"):
        return any(optional(p) for p in node[1])
    return False


@cache
def vocabulary(quoted: bool, name: str) -> frozenset:
    """The keywords and token-kind markers a reference's values may contain."""
    name = ALIASES.get(name, name) if not quoted else name
    if not quoted and name in KINDS:
        return frozenset([f"<{name}>"])
    node = expand(quoted, name)
    if node is None:
        return frozenset() if name in INERT else frozenset(["<ident>"])
    return words(node)


def words(rep, seen=()) -> frozenset:
    node = rep[0]
    kind = node[0]
    if kind == "kw":
        return frozenset([node[1]])
    if kind == "ref":
        key = (node[1], node[2] if node[1] else ALIASES.get(node[2], node[2]))
        if key in seen:
            return frozenset()
        if not key[0] and key[1] in KINDS:
            return frozenset([f"<{key[1]}>"])
        sub = expand(*key)
        if sub is None:
            return frozenset() if key[1] in INERT else frozenset(["<ident>"])
        if not key[0] and key[1] == "color":
            pair = (rep[1], rep[2]) in ((1, 2), (2, 2))
            extra = frozenset(["<color-pair>" if pair else "<color>"])
        else:
            extra = frozenset()
        return words(sub, seen + (key,)) | extra
    if kind == "group":
        return words(node[1], seen)
    if kind in ("|", "||", "&&", "seq"):
        return frozenset().union(*(words(p, seen) for p in node[1]))
    return frozenset()


def closed_keywords(rep) -> list[str] | None:
    """The keywords of a grammar that is only ``|``-separated keywords and plain
    references to such grammars, or None."""
    node, lo, hi = rep
    if (lo, hi) != (1, 1):
        return None
    if node[0] == "kw":
        return [node[1]]
    if node[0] == "ref":
        sub = expand(node[1], node[2])
        return closed_keywords(sub) if sub else None
    if node[0] == "|":
        out = []
        for p in node[1]:
            inner = closed_keywords(p)
            if inner is None:
                return None
            out += inner
        return out
    return None


def literal(words) -> str:
    return "Literal[" + ", ".join(json.dumps(w) for w in words) + "]"


def field_type(name: str, node, oracle: dict | None = None) -> str:
    keywords = closed_keywords(node)
    if keywords is not None:
        return f"{literal(dict.fromkeys(keywords + EXTRA_KEYWORDS.get(name, [])))} | _CssWide | None"
    if oracle and not oracle.get("failed"):
        if oracle.get("number"):
            return "str | float | None"
        if oracle.get("integer"):
            return "str | int | None"
        return "str | None"
    found = lone(node)
    if "<number>" in found:
        return "str | float | None"
    if "<integer>" in found:
        return "str | int | None"
    return "str | None"


deprecated_props = {}
for _name, _data in sorted(properties.items()):
    if _data.get("status") in ("obsolete", "deprecated") and "mdn_url" in _data:
        _slug = _data["mdn_url"].rstrip("/").rsplit("/", 1)[-1].lower()
        if _slug in properties and _slug != _name and "syntax" in properties[_slug]:
            deprecated_props[_name] = _slug

# Candidate keywords and kind markers per property, for the css-tree completeness
# oracle (css_complete.js) when --css-tree is given.
parsed = {}
candidates = {}
for name, data in sorted(properties.items()):
    if "syntax" not in data:
        continue
    node = parse(data["syntax"])
    parsed[name] = node
    all_words = words(node) | set(EXTRA_KEYWORDS.get(name, []))
    candidates[name] = {
        "keywords": sorted(w for w in all_words if not w.startswith("<")),
        "kinds": sorted(w for w in all_words if w.startswith("<")),
    }

oracles = {}
if css_tree_dir:
    import subprocess
    import tempfile

    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as tmp:
        json.dump(candidates, tmp)
        cand_path = tmp.name
    helper = Path(__file__).parent / "css_complete.js"
    patch_arg = str(patch_path) if patch_path else "-"
    result = subprocess.run(
        ["node", str(helper), css_tree_dir, ARGS[0], patch_arg, cand_path],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"css_complete.js failed: {result.stderr}")
    oracles = json.loads(result.stdout)
    Path(cand_path).unlink(missing_ok=True)

props, vocab = [], []
for name, node in parsed.items():
    oracle = oracles.get(name)
    # `display` combines outside and inside keywords (`inline flex`); the checker's
    # vocabulary rule handles it, so its Python type stays open.
    props.append(
        f"    {json.dumps(name)}: {'str | None' if name == 'display' else field_type(name, node, oracle)},\n"
    )
    # Tokens that are not complete values on their own are marked `+`: fragments
    # accepted beside other tokens but never as the whole value.
    all_words = words(node) | set(EXTRA_KEYWORDS.get(name, []))
    if oracle and not oracle.get("failed"):
        complete_kw = set(oracle["keywords"]) | set(EXTRA_KEYWORDS.get(name, []))
        complete_kinds = set(oracle["kinds"])
    else:
        complete_kw = lone(node) | set(EXTRA_KEYWORDS.get(name, []))
        complete_kinds = {w for w in all_words if w.startswith("<")}
    vocab_words = sorted(
        (w if w in complete_kinds else f"+{w}")
        if w.startswith("<")
        else (w if w in complete_kw else f"+{w}")
        for w in all_words
    )
    # A grammar of literal characters only (`0 | 1`) has no vocabulary to check.
    if vocab_words:
        vocab.append(f"    {json.dumps(name)}: {literal(vocab_words)},\n")


def build_block() -> str:
    lines = [
        BEGIN,
        "# fmt: off\n",
        'type _CssWide = Literal["inherit", "initial", "unset", "revert", "revert-layer"]\n',
        'CSSProperties = TypedDict("CSSProperties", {\n',
        *props,
        "}, total=False)\n",
        'CSSVocabulary = TypedDict("CSSVocabulary", {\n',
        *vocab,
        "}, total=False)\n",
        'CSSDeprecated = TypedDict("CSSDeprecated", {\n',
        *(
            f"    {json.dumps(k)}: {literal([v])},\n"
            for k, v in sorted(deprecated_props.items())
        ),
        "}, total=False)\n",
        "\n",
        "def css_properties(**props: Unpack[CSSProperties]) -> None:\n",
        '    """The declarations a `style` dict or string may contain, one per property."""\n',
        "\n",
        "def css_deprecated(**props: Unpack[CSSDeprecated]) -> None:\n",
        '    """Deprecated CSS properties mapped to their replacement property."""\n',
        "\n",
        "def css_vocabulary(**props: Unpack[CSSVocabulary]) -> None:\n",
        '    """The keywords and token kinds each property\'s value text may contain."""\n',
        "# fmt: on\n",
        END,
    ]
    return "".join(lines)


def update_text(text: str, block: str) -> str:
    if BEGIN in text and END in text:
        head, rest = text.split(BEGIN, 1)
        tail = rest.split(END, 1)[1]
        return head + block + tail
    # Insert before _TdomSpecial, which references CSSProperties in `style`.
    marker = "_TdomSpecial = TypedDict("
    idx = text.index(marker)
    return text[:idx] + block + "\n\n" + text[idx:]


def main() -> int:
    target = Path(ARGS[1]) if len(ARGS) > 1 else Path(__file__).parent / "intrinsics.py"
    updated = update_text(target.read_text(), build_block())
    if CHECK:
        if updated != target.read_text():
            print("intrinsics.py CSS block is out of date; run gen_css.py")
            return 1
        return 0
    target.write_text(updated)
    print(f"wrote {len(props)} properties to {target}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

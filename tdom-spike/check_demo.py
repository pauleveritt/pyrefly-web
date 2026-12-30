"""Check demo.py both ways: Pyrefly's errors match the ``# expect:`` markers, and
tdom 0.1.20 renders each template or raises, showing what the runtime accepts.

Usage: python check_demo.py <pyrefly binary> <python with tdom + intrinsics.py>
"""

import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).parent
DEMO = HERE / "demo.py"

pyrefly, python = sys.argv[1], sys.argv[2]
out = subprocess.run(
    [
        pyrefly,
        "check",
        "--preset",
        "all",
        "--python-version",
        "3.14.0",
        "--python-interpreter-path",
        python,
        "--output-format",
        "min-text",
        str(DEMO),
    ],
    capture_output=True,
    text=True,
).stdout
actual = {
    (int(m[1]), m[2])
    for m in re.finditer(r"demo\.py:(\d+):.*\[([a-z-]+)\]$", out, re.M)
}
expected = {
    (n, m[1])
    for n, text in enumerate(DEMO.read_text().splitlines(), 1)
    if (m := re.search(r"# expect: ([a-z-]+)", text))
}
print("missing:", sorted(expected - actual) or "none")
print("unexpected:", sorted(actual - expected) or "none")
print(out)

# Render each function's template with sample arguments of its parameter types.
script = """
import inspect, demo
from tdom import html
samples = {str: "x", int: 1, bool: True, str | None: "Bad password"}
for name, fn in inspect.getmembers(demo, inspect.isfunction):
    if fn.__module__ != "demo":
        continue
    sig = inspect.signature(fn)
    if any(p.annotation not in samples for p in sig.parameters.values()):
        continue
    args = [samples[p.annotation] for p in sig.parameters.values()]
    try:
        print(f"{name}: {html(fn(*args))!s}"[:160])
    except Exception as e:
        print(f"{name}: RAISES {type(e).__name__}: {e}")
"""
subprocess.run([python, "-c", script], cwd=HERE, check=True)

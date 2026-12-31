// Answer "is this value complete on its own" for a property using css-tree's lexer.
//
// Usage (called by gen_css.py):
//   node css_complete.js <css-tree package dir> <mdn-data package dir> <patch.json|-> <candidates.json>
//
// candidates.json maps each property name to {"keywords": [...], "kinds": [...]}.
// Output JSON maps each property to {"keywords": [complete...], "kinds": [complete...],
// "number": bool, "integer": bool, "failed": bool}.
const fs = require('fs');
const path = require('path');

const [cssTreeDir, mdnDir, patchPath, candidatesPath] = process.argv.slice(2);
const csstree = require(cssTreeDir);
const load = (f) => JSON.parse(fs.readFileSync(path.join(mdnDir, 'css', f)));
const props = load('properties.json');
const syntaxes = load('syntaxes.json');
if (patchPath && patchPath !== '-') {
  const patch = JSON.parse(fs.readFileSync(patchPath));
  for (const [k, v] of Object.entries(patch.types || {})) {
    if (v && typeof v.syntax === 'string' && !(k in syntaxes)) syntaxes[k] = v;
  }
}
// mdn-data sometimes writes a range after the type (`<length> [0,∞]`), while
// css-tree expects it inside (`<length [0,∞]>`). Normalize before forking so a
// known-valid sample is not misread as an incomplete value.
const normalizeRange = (syntax) =>
  syntax.replace(/<([a-zA-Z-]+)>\s*(\[[0-9∞,+.-]+\])/g, '<$1 $2>');
const typesIn = Object.fromEntries(
  Object.entries(syntaxes).map(([k, v]) => [k, normalizeRange(v.syntax)]),
);
const propsIn = Object.fromEntries(
  Object.entries(props).map(([k, v]) => [k, normalizeRange(v.syntax)]),
);
const lexer = csstree.fork({ types: typesIn, properties: propsIn }).lexer;
const candidates = JSON.parse(fs.readFileSync(candidatesPath, 'utf8'));
const SAMPLES = {
  '<length>': '10px',
  '<percentage>': '50%',
  '<number>': '1.5',
  '<integer>': '3',
  '<time>': '200ms',
  '<angle>': '45deg',
  '<frequency>': '10hz',
  '<resolution>': '2dppx',
  '<flex>': '1fr',
  '<string>': '"x"',
  '<ident>': 'zzfoo',
  '<color>': 'red',
  '<color-pair>': 'red blue',
};
const ok = (prop, value) => {
  try {
    return !lexer.matchProperty(prop, value).error;
  } catch {
    return null;
  }
};
const out = {};
for (const [prop, spec] of Object.entries(candidates)) {
  let data;
  try {
    data = lexer.getProperty(prop);
  } catch {
    data = null;
  }
  if (!data || !data.syntax) {
    out[prop] = { failed: true, keywords: [], kinds: [], number: false, integer: false };
    continue;
  }
  const kw = [];
  for (const word of spec.keywords) {
    if (ok(prop, word)) kw.push(word);
  }
  const kinds = [];
  for (const marker of spec.kinds) {
    const sample = SAMPLES[marker];
    if (sample !== undefined && ok(prop, sample)) kinds.push(marker);
  }
  out[prop] = {
    failed: false,
    keywords: kw,
    kinds,
    number: ok(prop, '1.5') === true,
    integer: ok(prop, '3') === true,
  };
}
process.stdout.write(JSON.stringify(out) + '\n');

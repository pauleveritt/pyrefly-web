// Dump aria-query's ARIA attribute and role data as neutral JSON.
const lib = process.argv[2];
const version = require(lib + "/../package.json").version;
const { aria, roles } = require(lib + "/index.js");
const sortObj = (o) => Object.fromEntries(Object.keys(o || {}).sort().map((k) => [k, o[k]]));
const out = {
  source: `aria-query ${version} (WAI-ARIA 1.2, DPUB-ARIA 1.0, Graphics-ARIA 1.0)`,
  attributes: Object.fromEntries([...aria.entries()].sort().map(([k, v]) => [k, v])),
  roles: Object.fromEntries([...roles.entries()].sort().map(([k, v]) => [k, {
    abstract: v.abstract,
    superClass: v.superClass,
    requiredProps: Object.keys(v.requiredProps || {}).sort(),
    props: Object.keys(v.props || {}).sort(),
    prohibitedProps: [...(v.prohibitedProps || [])].sort(),
    accessibleNameRequired: v.accessibleNameRequired,
  }])),
};
process.stdout.write(JSON.stringify(out, null, 1) + "\n");

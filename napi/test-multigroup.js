'use strict';
/**
 * test-multigroup.js — JS-level regression test for the segment-join
 * expand walk (Phase-2 perf restructure). Asserts the napi wrapper's
 * output is byte-identical to the JS reference (micromatch/braces v3)
 * for the BENCH.md multi-group pattern and a spread of multi-group
 * variants (nested groups, empty alternatives, escaping interplay).
 *
 * Usage:
 *   node napi/test-multigroup.js [path-to-reference-braces]
 * Default reference: $BRACES_REF, then the first CLI argument, then
 * <repo>/micromatch-braces (the box checkout layout).
 *
 * PORTABLE (G20): when no reference can be found — no BRACES_REF, no
 * argument, and the default path does not exist — the reference
 * comparisons are SKIPPED and the reference-free assertions below still
 * run (headline size/boundaries + expandMany-vs-expand agreement), so
 * `npm test` passes on any machine. A reference path given EXPLICITLY
 * (BRACES_REF or argv) that does not exist is still a hard error: that
 * is a typo, not a missing checkout.
 */
const assert = require('node:assert');
const fs = require('node:fs');
const path = require('node:path');

const ours = require('./index.js');

const explicitRef = process.env.BRACES_REF || process.argv[2] || null;
const defaultRef = path.join(__dirname, '..', '..', 'micromatch-braces');
let ref = null;
let refPath = null;
if (explicitRef) {
  refPath = explicitRef;
  if (!fs.existsSync(refPath)) {
    console.error(
      `test-multigroup: reference not found at explicitly given path: ${refPath}\n` +
        `  (set BRACES_REF to a micromatch/braces checkout, or leave it unset to run standalone assertions)`,
    );
    process.exit(1);
  }
  ref = require(refPath);
} else if (fs.existsSync(defaultRef)) {
  refPath = defaultRef;
  ref = require(refPath);
} else {
  // Last reference before standalone-only mode: the installed `braces`
  // package (devDependency, added on the Oct-21 line).
  try {
    ref = require('braces');
    refPath = 'braces (installed package)';
  } catch {
    console.log(
      'test-multigroup: SKIP reference comparisons (no micromatch/braces checkout found; ' +
        'set BRACES_REF to enable them) — running standalone assertions only',
    );
  }
}

const MULTI = 'user-{200..300}/project-{a,b,c}-{1..10}';
const CASES = [
  MULTI,
  '{1..3}{a..c}',
  '{a..c}{x..z}',
  'p{q,r}s{1..2}t{u,v}',
  'a{b,c}{1..2}{d,e}',
  '{x,{1..2}}-{p,q}',
  '{a,{b,c}d,e}',
  '{,a}x{,b}',
  'a{,}{,}',
  '{,}',
  'x{a,b}y\\{z}',
  '{a\\,b,c}{1..2}',
  '\\{1..3\\}',
  '{a,a}{b,b}',
  '{0..2}x{0..2}',
  '{200..300}x',
  'pre-{a,b}-mid-{1..5}-post-{x,y,z}',
];

let checks = 0;
if (ref) {
  for (const p of CASES) {
    const want = ref.expand(p);
    const got = ours.expand(p);
    assert.deepStrictEqual(got, want, `expand mismatch for ${JSON.stringify(p)}`);
    checks++;
    // the default fn (compile mode) returns a 1-element array — deep-compare
    assert.deepStrictEqual(ours(p), ref(p), `default compile mismatch for ${JSON.stringify(p)}`);
    checks++;
    // expand mode of the default fn
    assert.deepStrictEqual(
      ours(p, { expand: true }),
      ref(p, { expand: true }),
      `default expand mismatch for ${JSON.stringify(p)}`,
    );
    checks++;
  }
}

// Reference-free assertions (run in both modes):
// The headline pattern: exact size + boundary values.
const mg = ours.expand(MULTI);
assert.strictEqual(mg.length, 3030);
assert.strictEqual(mg[0], 'user-200/project-a-1');
assert.strictEqual(mg[3029], 'user-300/project-c-10');
checks += 3;

// expandMany must agree element-for-element with per-pattern expand.
const batch = ours.expandMany(CASES);
assert.strictEqual(batch.length, CASES.length);
for (let i = 0; i < CASES.length; i++) {
  assert.deepStrictEqual(
    batch[i],
    ours.expand(CASES[i]),
    `expandMany mismatch for ${JSON.stringify(CASES[i])}`,
  );
  checks++;
}
if (ref) {
  // ... and with the reference, when one is available.
  for (let i = 0; i < CASES.length; i++) {
    assert.deepStrictEqual(
      batch[i],
      ref.expand(CASES[i]),
      `expandMany mismatch vs reference for ${JSON.stringify(CASES[i])}`,
    );
    checks++;
  }
}

console.log(
  `test-multigroup: OK (${checks} assertions, ${CASES.length} patterns${ref ? '' : ', standalone mode'})`,
);

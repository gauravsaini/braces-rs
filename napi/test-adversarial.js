'use strict';
/**
 * test-adversarial.js — adversarial cases for the G1/G17 (napi bridge +
 * JS wrapper) fixes. Standalone: runs with no reference required. When
 * BRACES_REF is set (or a path is passed), every case is ALSO compared
 * against the JS reference (micromatch/braces v3) for byte-identical
 * outcomes — value-or-error, name + message.
 *
 * Usage:
 *   node napi/test-adversarial.js [path-to-micromatch-braces]
 *
 * Known documented divergences (asserted as such, with the reference
 * behaviour in the comment — see the lane report for the docs-lane text):
 *   D1. Padded range + transform returning a non-string, non-number:
 *       the reference throws `TypeError: input.padStart is not a
 *       function`; we return `String(val)` padded (the core has no
 *       third `TransformOut` variant to express "threw in pad()").
 *   D2. `compile('{1..2}', {capture: 1})`: the reference captures in
 *       the |a-b|==1 branch (truthy) but not in the general branch
 *       (strict); we map `capture` strictly, so the 2-element case
 *       differs (`'(1|2)'` vs `'((1|2))'`).
 *   D3. `parse('{a,b}').input` is absent: the reference sets it, but
 *       adding it would break the conformance corpus (whose recorded
 *       parse fixtures are sanitized without `input`).
 *   D4. Lone-surrogate INPUT (`expand('\uD800')`): the reference
 *       preserves the surrogate; we return U+FFFD until the core gains
 *       public `&[u16]` entrypoints (the napi side already reads UTF-16
 *       units directly). Lone-surrogate OUTPUT already preserves them.
 *   D6. `compile()` output for lone-surrogate ranges: the reference
 *       preserves the surrogates in the regex string; with Lane A's
 *       `from_utf16_lossy` fix the core returns U+FFFD for each one
 *       (documented residual divergence — the core's own comment on
 *       `from_units` says so; full preservation needs units output).
 */
const assert = require('node:assert');
const { spawnSync } = require('node:child_process');
const path = require('node:path');

const ours = require('./index.js');

const refPath = process.argv[2] || process.env.BRACES_REF || null;
let ref = null;
if (refPath) {
  try {
    ref = require(refPath);
  } catch {
    console.log(`test-adversarial: reference at ${refPath} not loadable — standalone mode`);
  }
}

let assertions = 0;
let cases = 0;

function outcome(fn) {
  try {
    return { threw: false, value: fn() };
  } catch (e) {
    return { threw: true, name: e && e.name, message: e && e.message };
  }
}

function fmt(o) {
  if (!o.threw) return JSON.stringify(o.value);
  return `${o.name}: ${o.message}`;
}

/** Assert ours produces the expected outcome (value or `Name: message`). */
function check(label, oursFn, expected) {
  cases++;
  const o = outcome(oursFn);
  assertions++;
  if (typeof expected === 'string') {
    assert.strictEqual(o.threw, false, `${label} threw: ${fmt(o)}`);
    assert.strictEqual(o.value, expected, `${label}\n  ours: ${fmt(o)}`);
  } else {
    assert.deepStrictEqual(o.value, expected, `${label}\n  ours: ${fmt(o)}`);
    assert.strictEqual(o.threw, false, `${label} threw: ${fmt(o)}`);
  }
}

/** Assert ours throws with the given name + message. */
function checkThrows(label, oursFn, name, message) {
  cases++;
  const o = outcome(oursFn);
  assertions++;
  assert.strictEqual(o.threw, true, `${label}: expected a throw, got ${fmt(o)}`);
  assert.strictEqual(o.name, name, `${label}: error name`);
  assert.strictEqual(o.message, message, `${label}: error message`);
}

/** Dual mode: assert ref and ours agree exactly on this call. */
function checkBoth(label, fn) {
  cases++;
  const o = outcome(() => fn(ours));
  assertions++;
  if (!ref) return; // standalone mode: the `check` cases above carry it
  const r = outcome(() => fn(ref));
  assertions++;
  assert.strictEqual(o.threw, r.threw, `${label}: threw mismatch\n  ref : ${fmt(r)}\n  ours: ${fmt(o)}`);
  if (r.threw) {
    assert.strictEqual(o.name, r.name, `${label}: error name`);
    assert.strictEqual(o.message, r.message, `${label}: error message`);
  } else {
    assert.deepStrictEqual(o.value, r.value, `${label}\n  ref : ${fmt(r)}\n  ours: ${fmt(o)}`);
  }
}

/* ---------------------------------- G1 ---------------------------------- */

check("G1 string transform", () => ours.expand('{1..3}', { transform: (v) => 'N' + v }), ['N1', 'N2', 'N3']);
check("G1 number transform", () => ours.expand('{1..3}', { transform: (v) => v * 2 }), ['2', '4', '6']);
check("G1 boolean transform", () => ours.expand('{1..3}', { transform: () => true }), ['true', 'true', 'true']);
check("G1 null transform", () => ours.expand('{1..3}', { transform: () => null }), ['null', 'null', 'null']);
check("G1 undefined transform", () => ours.expand('{1..3}', { transform: () => undefined }), ['undefined', 'undefined', 'undefined']);
check("G1 object transform", () => ours.expand('{1..3}', { transform: () => ({}) }), ['[object Object]', '[object Object]', '[object Object]']);
check("G1 array transform", () => ours.expand('{1..3}', { transform: () => [1, 2] }), ['1,2', '1,2', '1,2']);
check("G1 symbol transform", () => ours.expand('{1..3}', { transform: () => Symbol('s') }), ['Symbol(s)', 'Symbol(s)', 'Symbol(s)']);
check("G1 bigint transform", () => ours.expand('{1..3}', { transform: () => 10n }), ['10', '10', '10']);
check("G1 async transform", () => ours.expand('{1..3}', { transform: async () => 'x' }), ['[object Promise]', '[object Promise]', '[object Promise]']);
check("G1 String-object transform", () => ours.expand('{1..3}', { transform: () => new String('N1') }), ['N1', 'N1', 'N1']);
check("G1 -0 transform", () => ours.expand('{1..3}', { transform: () => -0 }), ['0', '0', '0']);
check("G1 NaN transform", () => ours.expand('{1..3}', { transform: () => NaN }), ['NaN', 'NaN', 'NaN']);
check("G1 Infinity transform", () => ours.expand('{1..3}', { transform: () => Infinity }), ['Infinity', 'Infinity', 'Infinity']);
check("G1 1e21 transform", () => ours.expand('{1..3}', { transform: () => 1e21 }), ['1e+21', '1e+21', '1e+21']);
checkThrows("G1 padded number transform", () => ours.expand('{01..03}', { transform: (v) => v * 2 }),
  'TypeError', 'input.padStart is not a function');
check("G1 padded string transform", () => ours.expand('{01..03}', { transform: (v) => 'N' + v }), ['N1', 'N2', 'N3']);
check("G1 padded String-object transform", () => ours.expand('{01..03}', { transform: (v) => new String('N' + v) }), ['N1', 'N2', 'N3']);
check("G1 alpha number transform", () => ours.expand('{a..c}', { transform: (v) => v }), ['97', '98', '99']);
check("G1 alphaFoo transform", () => ours.expand('{a..c}', { transform: (v, i) => 'foo/' + String.fromCharCode(v) + '-' + i }), ['foo/a-0', 'foo/b-1', 'foo/c-2']);
check("G1 transform index arity", () => ours.expand('{5..7}', { transform: (v, i) => v + ':' + i }), ['5:0', '6:1', '7:2']);
check("G1 transform via braces() default fn", () => ours('{1..3}', { expand: true, transform: (v) => 'N' + v }), ['N1', 'N2', 'N3']);
check("G1 transform via expand(AST)", () => ours.expand(ours.parse('{1..3}'), { transform: (v) => 'N' + v }), ['N1', 'N2', 'N3']);
check("G1 transform via expandMany", () => ours.expandMany(['{1..3}'], { transform: (v) => 'N' + v }), [['N1', 'N2', 'N3']]);
check("G1 compile ignores numeric transform", () => ours.compile('{1..3}', { transform: (v) => 'N' + v }), '([1-3])');
check("G1 compile alpha step>1 transform", () => ours.compile('{a..e..2}', { transform: (v, i) => 'foo/' + String.fromCharCode(v) + '-' + i }), '(foo/a-0|foo/c-1|foo/e-2)');

// Throwing transforms propagate the original error, immediately.
checkThrows("G1 transform throws TypeError", () => ours.expand('{1..3}', { transform: () => { throw new TypeError('boom'); } }),
  'TypeError', 'boom');
checkThrows("G1 transform throws RangeError", () => ours.expand('{1..3}', { transform: () => { throw new RangeError('rl'); } }),
  'RangeError', 'rl');
checkThrows("G1 transform throws SyntaxError", () => ours.expand('{1..3}', { transform: () => { throw new SyntaxError('syn'); } }),
  'SyntaxError', 'syn');

// Re-entrancy: a transform that calls back into braces.* must not abort.
check("G1 re-entrant transform", () => ours.expand('{1..3}', { transform: (v) => ours.expand('{x,y}')[0] + v }), ['x1', 'x2', 'x3']);
check("G1 nested transform save/restore", () => ours.expand('{1..2}', { transform: (v) => ours.expand('{10..11}', { transform: (w) => '[' + w + ']' })[0] + ':' + v }), ['[10]:1', '[10]:2']);
check("G1 outer transform survives inner call", () => ours.expand('{1..2}', { transform: (v) => { ours.expand('{5..6}'); return 'N' + v; } }), ['N1', 'N2']);
checkThrows("G1 re-entrant throwing transform", () => ours.expand('{1..3}', { transform: (v) => ours.expand('{1..2}', { transform: () => { throw new TypeError('inner-boom'); } })[0] + v }),
  'TypeError', 'inner-boom');

// Non-function transforms: lazy `TypeError: format is not a function`.
checkThrows("G1 string transform 'bogus' on range", () => ours.expand('{1..3}', { transform: 'bogus' }),
  'TypeError', 'format is not a function');
check("G1 string transform 'bogus' without range", () => ours.expand('{a,b}', { transform: 'bogus' }), ['a', 'b']);
check("G1 string transform 'bogus' on compile", () => ours.compile('{1..3}', { transform: 'bogus' }), '([1-3])');
checkThrows("G1 numeric transform 42", () => ours.expand('{1..3}', { transform: 42 }),
  'TypeError', 'format is not a function');
checkThrows("G1 object transform {}", () => ours.expand('{1..3}', { transform: {} }),
  'TypeError', 'format is not a function');
check("G1 falsy transform ''", () => ours.expand('{1..3}', { transform: '' }), ['1', '2', '3']);
check("G1 falsy transform null", () => ours.expand('{1..3}', { transform: null }), ['1', '2', '3']);
check("G1 falsy transform false", () => ours.expand('{1..3}', { transform: false }), ['1', '2', '3']);

// D1 (known divergence): padded + non-string/non-number return.
check("G1 D1 padded boolean transform (known divergence: ref throws padStart)",
  () => ours.expand('{01..03}', { transform: () => true }), ['true', 'true', 'true']);

/* ---------------------------------- G17 --------------------------------- */

check("G17 inherited expand option", () => ours('{a,b}', Object.create({ expand: true })), ['a', 'b']);
check("G17 inherited expand option via create", () => ours.create('{a,b}', Object.create({ expand: true })), ['a', 'b']);
checkThrows("G17 rangeLimit null", () => ours.expand('{1..3}', { rangeLimit: null }),
  'RangeError', 'expanded array length exceeds range limit. Use options.rangeLimit to increase or disable the limit.');
check("G17 rangeLimit undefined", () => ours.expand('{1..3}', { rangeLimit: undefined }), ['1', '2', '3']);
check("G17 rangeLimit false", () => ours.expand('{1..5000}', { rangeLimit: false }).length, 5000);
checkThrows("G17 rangeLimit 0", () => ours.expand('{1..3}', { rangeLimit: 0 }),
  'RangeError', 'expanded array length exceeds range limit. Use options.rangeLimit to increase or disable the limit.');
checkThrows("G17 rangeLimit true", () => ours.expand('{1..3}', { rangeLimit: true }),
  'RangeError', 'expanded array length exceeds range limit. Use options.rangeLimit to increase or disable the limit.');
check("G17 rangeLimit 'x'", () => ours.expand('{1..3}', { rangeLimit: 'x' }), ['1', '2', '3']);
check("G17 nodupes 1 is strict (no dedupe)", () => ours.expand('{a,a}', { nodupes: 1 }), ['a', 'a']);
check("G17 nodupes 'yes' is strict (no dedupe)", () => ours.expand('{a,a}', { nodupes: 'yes' }), ['a', 'a']);
check("G17 nodupes 0", () => ours.expand('{a,a}', { nodupes: 0 }), ['a', 'a']);
check("G17 nodupes true", () => ours.expand('{a,a}', { nodupes: true }), ['a']);
check("G17 braces nodupes 1 is strict", () => ours('{a,a}', { expand: true, nodupes: 1 }), ['a', 'a']);
check("G17 noempty 'x' is strict", () => ours.expand('{,a,}', { noempty: 'x' }), ['', 'a', '']);
check("G17 noempty 1 is strict", () => ours.expand('{,a,}', { noempty: 1 }), ['', 'a', '']);
check("G17 noempty true", () => ours.expand('{,a,}', { noempty: true }), ['a']);
check("G17 expand 1 is strict (compile mode)", () => ours('{a,b}', { expand: 1 }), ['(a|b)']);
check("G17 expand 'true' is strict (compile mode)", () => ours('{a,b}', { expand: 'true' }), ['(a|b)']);
check("G17 expand true", () => ours('{a,b}', { expand: true }), ['a', 'b']);
check("G17 create(['x'])", () => ours.create(['x']), [['x']]);
check("G17 create(['a','b','c'])", () => ours.create(['a', 'b', 'c']), '');
check("G17 create(AST)", () => ours.create(ours.parse('{a,b}')), '(a|b)');
check("G17 create(AST, expand)", () => ours.create(ours.parse('{a,b}'), { expand: true }), ['a', 'b']);
check("G17 create(0)", () => ours.create(0), '');
checkThrows("G17 create(null)", () => ours.create(null),
  'TypeError', "Cannot read properties of null (reading 'length')");
check("G17 create('ab')", () => ours.create('ab'), ['ab']);
check("G17 create('')", () => ours.create(''), ['']);
check("G17 create(123)", () => ours.create(123), '');
check("G17 create({})", () => ours.create({}), '');
checkThrows("G17 create(['a','b','c'], expand)", () => ours.create(['a', 'b', 'c'], { expand: true }),
  'TypeError', "Cannot read properties of undefined (reading 'length')");
check("G17 braces(['{a,b}', 123])", () => ours(['{a,b}', 123]), ['(a|b)', '']);
check("G17 braces(['{a,b}', '{1..3}'])", () => ours(['{a,b}', '{1..3}']), ['(a|b)', '([1-3])']);
check("G17 braces([123])", () => ours([123]), ['']);
check("G17 braces([])", () => ours([]), []);
checkThrows("G17 expand(Symbol('s'))", () => ours.expand(Symbol('s')),
  'TypeError', "Cannot create property 'queue' on symbol 'Symbol(s)'");
checkThrows("G17 expand(Symbol())", () => ours.expand(Symbol()),
  'TypeError', "Cannot create property 'queue' on symbol 'Symbol()'");
check("G17 keepEscaping 1 is truthy", () => ours.expand('a\\{b,c}', { keepEscaping: 1 }), ['a\\{b,c}']);
check("G17 keepEscaping 'x' is truthy", () => ours.expand('a\\{b,c}', { keepEscaping: 'x' }), ['a\\{b,c}']);
check("G17 keepEscaping 0 is falsy", () => ours.expand('a\\{b,c}', { keepEscaping: 0 }), ['a{b,c}']);
check("G17 keepQuotes 1 is strict", () => ours.expand('{"a",b}', { keepQuotes: 1 }), ['a', 'b']);
check("G17 keepQuotes true", () => ours.expand('{"a",b}', { keepQuotes: true }), ['"a"', 'b']);
check("G17 plain-literal quotes (Lane A G7 fix)", () => ours.expand('"a"'), ['a']);
check("G22 empty options object behaves as absent", () => ours.expand('{a,b,c}', {}), ['a', 'b', 'c']);
check("G22 empty options object behaves as absent (compile)", () => ours.compile('{a,b}', {}), '(a|b)');
check("G17 escapeInvalid 1 is strict", () => ours.compile('{a,b', { escapeInvalid: 1 }), '{a,b');
check("G17 escapeInvalid true", () => ours.compile('{a,b', { escapeInvalid: true }), '\\{a,b');
check("G17 capture 1 is strict", () => ours.compile('{1..3}', { capture: 1 }), '([1-3])');
check("G17 capture true", () => ours.compile('{1..3}', { capture: true }), '(([1-3]))');
check("G17 wrap 1 on alpha step>1", () => ours.compile('{a..e..2}', { wrap: 1 }), '(a|c|e)');
check("G17 shorthand 1 is strict", () => ours.compile('{1..9}', { shorthand: 1 }), '([1-9])');
check("G17 strictZeros 1", () => ours.compile('{00..09}', { strictZeros: 1 }), '(0[0-9])');
check("G17 relaxZeros false", () => ours.compile('{00..09}', { relaxZeros: false }), '(0[0-9])');

// D3 (known divergence): parse().input is absent by design (conformance
// corpus parse fixtures are sanitized without it).
check("G17 D3 parse().input absent (known divergence)", () => ours.parse('{a,b}').input, undefined);
// D2 (known divergence): capture:1 on the |a-b|==1 branch.
check("G17 D2 capture:1 on '{1..2}' (known divergence: ref '((1|2))')",
  () => ours.compile('{1..2}', { capture: 1 }), '(1|2)');

/* ---------------------------------- G12 --------------------------------- */
// The G12 crash case runs in a child process: before the fix it SIGABRTs
// (core `from_units` `.expect` on lone surrogates); the fix must make it
// return the compiled string. Correct output needs Lane A's core
// G12 (`from_utf16_lossy` in `from_units`), which landed in `9585852`.
// Split in two: (a) NO-CRASH — the child must never die by signal (the napi
// catch_unwind guard turns a core panic into a catchable JS error).
// (b) OUTPUT — the child exits 0 and prints a compiled alternation whose
// lone surrogates are U+FFFD (D6 — the reference preserves them, the lossy
// core does not).
cases++;
{
  const indexPath = require.resolve('./index.js');
  const code = `
    const b = require(${JSON.stringify(indexPath)});
    const out = b.compile(b.parse('{\\uD7FF..\\uE000..2}'));
    if (typeof out !== 'string' || !out.startsWith('(') || !out.includes('\\uFFFD')) {
      console.error('BAD OUTPUT: ' + JSON.stringify(out).slice(0, 120));
      process.exit(2);
    }
    console.log('G12-OK len=' + out.length);
  `;
  const p = spawnSync(process.execPath, ['-e', code], { encoding: 'utf8', timeout: 15000 });
  assertions++;
  assert.strictEqual(p.signal, null,
    `G12 compile(parse('{D7FF..E000..2}')) must never die by signal (signal=${p.signal} status=${p.status})\n  stderr: ${(p.stderr || '').split('\n').slice(0, 3).join(' | ')}`);
  assertions++;
  assert.strictEqual(p.status, 0,
    `G12 compile(parse('{D7FF..E000..2}')) must exit 0 once Lane A's from_utf16_lossy fix is synced (status=${p.status} signal=${p.signal})\n  stderr: ${(p.stderr || '').split('\n').slice(0, 3).join(' | ')}`);
  assertions++;
  assert.match(p.stdout || '', /G12-OK/,
    `G12 output check: stdout=${JSON.stringify(p.stdout)} stderr=${JSON.stringify((p.stderr || '').slice(0, 200))}`);
}
// D4 (known divergence): lone-surrogate INPUT is lossy until the core
// gains public &[u16] entrypoints; OUTPUT already preserves surrogates.
check("G12 expand('{D7FF..E000..2}') preserves surrogates on output",
  () => ours.expand('{\uD7FF..\uE000..2}').slice(0, 3),
  ['\uD7FF', '\uD801', '\uD803']);

/* ------------------------- dual-mode ref checks ------------------------- */
if (ref) {
  checkBoth("dual G1 string transform", (b) => b.expand('{1..3}', { transform: (v) => 'N' + v }));
  checkBoth("dual G1 boolean transform", (b) => b.expand('{1..3}', { transform: () => true }));
  checkBoth("dual G1 symbol transform", (b) => b.expand('{1..3}', { transform: () => Symbol('s') }));
  checkBoth("dual G1 throwing transform", (b) => b.expand('{1..3}', { transform: () => { throw new TypeError('boom'); } }));
  checkBoth("dual G1 bogus transform", (b) => b.expand('{1..3}', { transform: 'bogus' }));
  checkBoth("dual G17 inherited options", (b) => b('{a,b}', Object.create({ expand: true })));
  checkBoth("dual G17 rangeLimit null", (b) => b.expand('{1..3}', { rangeLimit: null }));
  checkBoth("dual G17 nodupes 1", (b) => b.expand('{a,a}', { nodupes: 1 }));
  checkBoth("dual G17 create array", (b) => b.create(['x']));
  checkBoth("dual G17 braces mixed array", (b) => b(['{a,b}', 123]));
  checkBoth("dual G17 expand Symbol", (b) => b.expand(Symbol('s')));
  checkBoth("dual G17 keepEscaping 1", (b) => b.expand('a\\{b,c}', { keepEscaping: 1 }));
  checkBoth("dual G12 expand alpha surrogates", (b) => b.expand('{\uD7FF..\uE000..2}').slice(0, 3));
  // Final review F1: fractional pattern steps (dual-mode is the arbiter).
  checkBoth("dual F1 expand {1..5..1.5}", (b) => b.expand('{1..5..1.5}'));
  checkBoth("dual F1 expand {1..5..0.5}", (b) => b.expand('{1..5..0.5}'));
  checkBoth("dual F1 expand {1..10..2.5}", (b) => b.expand('{1..10..2.5}'));
  checkBoth("dual F1 expand {1..5..2.0}", (b) => b.expand('{1..5..2.0}'));
  checkBoth("dual F1 expand {1..5..10.5}", (b) => b.expand('{1..5..10.5}'));
  checkBoth("dual F1 expand {1..20..10.5}", (b) => b.expand('{1..20..10.5}'));
  checkBoth("dual F1 expand {5..1..1.5}", (b) => b.expand('{5..1..1.5}'));
  checkBoth("dual F1 expand {1..1..1.5}", (b) => b.expand('{1..1..1.5}'));
  checkBoth("dual F1 expand {a..e..1.5}", (b) => b.expand('{a..e..1.5}'));
  checkBoth("dual F1 expand {1..5..1.5} rangeLimit false", (b) => b.expand('{1..5..1.5}', { rangeLimit: false }));
  checkBoth("dual F1 expand {1..5..1.5} rangeLimit 100000", (b) => b.expand('{1..5..1.5}', { rangeLimit: 100000 }));
  checkBoth("dual F1 expand {5..1..1.5} transform", (b) => b.expand('{5..1..1.5}', { transform: (v) => v * 2 }));
  checkBoth("dual F1 compile {1..5..1.5}", (b) => b.compile('{1..5..1.5}'));
  checkBoth("dual F1 compile {1..10..2.5}", (b) => b.compile('{1..10..2.5}'));
  checkBoth("dual F1 compile {5..1..1.5}", (b) => b.compile('{5..1..1.5}'));
  checkBoth("dual F1 compile {a..e..1.5}", (b) => b.compile('{a..e..1.5}'));
  checkBoth("dual F1 compile {01..05..1.5}", (b) => b.compile('{01..05..1.5}'));
  checkBoth("dual F1 compile {1..1..1.5}", (b) => b.compile('{1..1..1.5}'));
  checkBoth("dual F1 compile {1..5..2.0}", (b) => b.compile('{1..5..2.0}'));
  checkBoth("dual F1 compile {1..5..10.5}", (b) => b.compile('{1..5..10.5}'));
  checkBoth("dual F1 compile {1..5..1.5} transform", (b) => b.compile('{1..5..1.5}', { transform: (v) => v * 2 }));
  // Final review F5: exotic step / maxLength values.
  checkBoth("dual F5 maxLength '5'", (b) => b.expand('{1..5}', { maxLength: '5' }));
  checkBoth("dual F5 maxLength false", (b) => b.expand('{1..5}', { maxLength: false }));
  checkBoth("dual F5 step false", (b) => b.expand('{1..5}', { step: false }));
  checkBoth("dual F5 step true", (b) => b.expand('{1..5}', { step: true }));
  checkBoth("dual F5 step {}", (b) => b.expand('{1..5}', { step: {} }));
  checkBoth("dual F5 step null", (b) => b.expand('{1..5}', { step: null }));
  checkBoth("dual F5 step '2'", (b) => b.expand('{1..5}', { step: '2' }));
  checkBoth("dual F5 step 0", (b) => b.expand('{1..5}', { step: 0 }));
  checkBoth("dual F5 step 1.5", (b) => b.expand('{1..5}', { step: 1.5 }));
  checkBoth("dual F5 step NaN", (b) => b.expand('{1..5}', { step: NaN }));
  checkBoth("dual F5 step function", (b) => b.expand('{1..5}', { step: () => 99 }));
  checkBoth("dual F5 compile step function", (b) => b.compile('{1..5}', { step: () => 99 }));
  checkBoth("dual F5 step function 3-arg", (b) => b.expand('{1..5..2}', { step: () => 99 }));
  checkBoth("dual F5 step Symbol", (b) => b.expand('{1..5}', { step: Symbol('s') }));
  checkBoth("dual F5 step Symbol alpha", (b) => b.expand('{a..e}', { step: Symbol('s') }));
  checkBoth("dual F5 step Symbol 3-arg", (b) => b.expand('{1..5..2}', { step: Symbol('s') }));
  checkBoth("dual F5 step Symbol 3-arg alpha", (b) => b.expand('{a..e..2}', { step: Symbol('s') }));
  checkBoth("dual F5 step Symbol no range", (b) => b.expand('{a,b}', { step: Symbol('s') }));
  checkBoth("dual F5 compile step Symbol", (b) => b.compile('{1..5}', { step: Symbol('s') }));
  checkBoth("dual F5 compile step Symbol 3-arg", (b) => b.compile('{1..5..2}', { step: Symbol('s') }));
  checkBoth("dual F5 step BigInt", (b) => b.expand('{1..5}', { step: 10n }));
  checkBoth("dual F5 step BigInt alpha", (b) => b.expand('{a..e}', { step: 10n }));
  checkBoth("dual F5 step BigInt 3-arg", (b) => b.expand('{1..5..2}', { step: 10n }));
  checkBoth("dual F5 compile step BigInt", (b) => b.compile('{1..5}', { step: 10n }));
  checkBoth("dual F5 step {valueOf:()=>2}", (b) => b.expand('{1..5}', { step: { valueOf: () => 2 } }));
  checkBoth("dual F5 step [2]", (b) => b.expand('{1..5}', { step: [2] }));
  checkBoth("dual F5 step new Number(2)", (b) => b.expand('{1..5}', { step: new Number(2) }));
  checkBoth("dual F5 step {valueOf:()=>10n}", (b) => b.expand('{1..5}', { step: { valueOf: () => 10n } }));
  checkBoth("dual F5 step {valueOf:()=>Symbol}", (b) => b.expand('{1..5}', { step: { valueOf: () => Symbol('s') } }));
  // Final review F6: compile drops inherited fill keys.
  checkBoth("dual F6 compile inherited capture", (b) => b.compile('{1..3}', Object.assign(Object.create({ capture: true }), { foo: 1 })));
  checkBoth("dual F6 compile inherited-only capture", (b) => b.compile('{1..3}', Object.create({ capture: true })));
  checkBoth("dual F6 compile inherited transform", (b) => b.compile('{1..3}', Object.create({ transform: (v) => 'N' + v })));
  checkBoth("dual F6 compile inherited step", (b) => b.compile('{1..5}', Object.create({ step: 2 })));
  checkBoth("dual F6 create inherited capture", (b) => b.create('{1..3}', Object.create({ capture: true })));
  checkBoth("dual F6 braces inherited expand", (b) => b('{1..3}', Object.create({ expand: true })));
  checkBoth("dual F6 expand inherited maxLength + own", (b) => b.expand('{a,b}', Object.assign(Object.create({ maxLength: 2 }), { foo: 1 })));
  checkBoth("dual F6 expand inherited step + own", (b) => b.expand('{1..5}', Object.assign(Object.create({ step: 2 }), { foo: 1 })));
  // Final review F7: throwing transform renders the message alone.
  checkBoth("dual F7 transform throws Error", (b) => b.expand('{1..3}', { transform: () => { throw new Error('boom'); } }));
  checkBoth("dual F7 transform throws string", (b) => b.expand('{1..3}', { transform: () => { throw 'oops'; } }));
  checkBoth("dual F7 transform throws on huge range", (b) => b.expand('{1..100}{1..100}{1..100}', { transform: () => { throw new Error('boom'); } }));
  // Final review F14: sparse arrays.
  checkBoth("dual F14 sparse array hole", (b) => b([, 'a']));
  checkBoth("dual F14 sparse array middle hole", (b) => b(['{a,b}', , '{1..3}']));
}

// NOTE: the OK line lives at the very end of this file — the F1/F5/F6/F7/
// F14 checks appended below run AFTER this point, so a pass/fail line
// printed here would be premature.

/* ----------------- Final review F1: fractional pattern steps ----------------- */
// The reference's `reduce` splits "1.5" into ["1","5","1",".5"], so
// `exceedsLimit` sees the limit in args[3] and `fill` sees a string in
// its options slot (all options displaced). Verified live vs v3.0.3.
const RL_MSG = 'expanded array length exceeds range limit. Use options.rangeLimit to increase or disable the limit.';
checkThrows("F1 expand {1..5..1.5}", () => ours.expand('{1..5..1.5}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..5..0.5}", () => ours.expand('{1..5..0.5}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..10..2.5}", () => ours.expand('{1..10..2.5}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..5..2.0}", () => ours.expand('{1..5..2.0}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..5..1.25}", () => ours.expand('{1..5..1.25}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..5..0.0}", () => ours.expand('{1..5..0.0}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..20..10.5}", () => ours.expand('{1..20..10.5}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {01..05..1.5}", () => ours.expand('{01..05..1.5}'), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..5..1.5} rangeLimit false ignored", () => ours.expand('{1..5..1.5}', { rangeLimit: false }), 'RangeError', RL_MSG);
checkThrows("F1 expand {1..5..1.5} rangeLimit 100000 ignored", () => ours.expand('{1..5..1.5}', { rangeLimit: 100000 }), 'RangeError', RL_MSG);
check("F1 expand {5..1..1.5}", () => ours.expand('{5..1..1.5}'), ['5', '4', '3', '2', '1']);
check("F1 expand {1..1..1.5}", () => ours.expand('{1..1..1.5}'), ['1']);
check("F1 expand {a..e..1.5}", () => ours.expand('{a..e..1.5}'), ['a', 'b', 'c', 'd', 'e']);
check("F1 expand {1..5..10.5}", () => ours.expand('{1..5..10.5}'), ['1']);
check("F1 expand {5..1..2.0}", () => ours.expand('{5..1..2.0}'), ['5', '3', '1']);
check("F1 expand {5..1..1.5} transform displaced", () => ours.expand('{5..1..1.5}', { transform: (v) => v * 2 }), ['5', '4', '3', '2', '1']);
check("F1 compile {1..5..1.5}", () => ours.compile('{1..5..1.5}'), '(1,2,3,4,5)');
check("F1 compile {1..10..2.5}", () => ours.compile('{1..10..2.5}'), '(1,3,5,7,9)');
check("F1 compile {5..1..1.5}", () => ours.compile('{5..1..1.5}'), '(5,4,3,2,1)');
check("F1 compile {a..e..1.5}", () => ours.compile('{a..e..1.5}'), '(a,b,c,d,e)');
check("F1 compile {01..05..1.5}", () => ours.compile('{01..05..1.5}'), '(01,02,03,04,05)');
check("F1 compile {1..1..1.5}", () => ours.compile('{1..1..1.5}'), '1');
check("F1 compile {1..5..2.0}", () => ours.compile('{1..5..2.0}'), '(1,3,5)');
check("F1 compile {1..5..10.5}", () => ours.compile('{1..5..10.5}'), '1');
check("F1 compile {1..5..1.5} transform displaced", () => ours.compile('{1..5..1.5}', { transform: (v) => v * 2 }), '(1,2,3,4,5)');

/* ----------------- Final review F5: exotic step / maxLength ----------------- */
check("F5 maxLength '5' ignored", () => ours.expand('{1..5}', { maxLength: '5' }), ['1', '2', '3', '4', '5']);
check("F5 maxLength false ignored", () => ours.expand('{1..5}', { maxLength: false }), ['1', '2', '3', '4', '5']);
checkThrows("F5 step false", () => ours.expand('{1..5}', { step: false }), 'RangeError', RL_MSG);
check("F5 step true", () => ours.expand('{1..5}', { step: true }), ['1', '2', '3', '4', '5']);
check("F5 step {} falls to 1", () => ours.expand('{1..5}', { step: {} }), ['1', '2', '3', '4', '5']);
checkThrows("F5 step null", () => ours.expand('{1..5}', { step: null }), 'RangeError', RL_MSG);
check("F5 step '2'", () => ours.expand('{1..5}', { step: '2' }), ['1', '3', '5']);
checkThrows("F5 step 0", () => ours.expand('{1..5}', { step: 0 }), 'RangeError', RL_MSG);
check("F5 step 1.5 invalid", () => ours.expand('{1..5}', { step: 1.5 }), ['{1..5}']);
check("F5 step NaN falls to 1", () => ours.expand('{1..5}', { step: NaN }), ['1', '2', '3', '4', '5']);
check("F5 step function invalid", () => ours.expand('{1..5}', { step: () => 99 }), ['{1..5}']);
check("F5 compile step function invalid", () => ours.compile('{1..5}', { step: () => 99 }), '{1..5}');
check("F5 step function loses to pattern step", () => ours.expand('{1..5..2}', { step: () => 99 }), ['1', '3', '5']);
checkThrows("F5 step Symbol", () => ours.expand('{1..5}', { step: Symbol('s') }), 'TypeError', 'Cannot convert a Symbol value to a number');
checkThrows("F5 step Symbol alpha", () => ours.expand('{a..e}', { step: Symbol('s') }), 'TypeError', 'Cannot convert a Symbol value to a number');
checkThrows("F5 step Symbol 3-arg limit", () => ours.expand('{1..5..2}', { step: Symbol('s') }), 'TypeError', 'Cannot convert a Symbol value to a number');
check("F5 step Symbol 3-arg alpha wins", () => ours.expand('{a..e..2}', { step: Symbol('s') }), ['a', 'c', 'e']);
check("F5 step Symbol no range", () => ours.expand('{a,b}', { step: Symbol('s') }), ['a', 'b']);
checkThrows("F5 compile step Symbol", () => ours.compile('{1..5}', { step: Symbol('s') }), 'TypeError', 'Cannot convert a Symbol value to a number');
check("F5 compile step Symbol 3-arg wins", () => ours.compile('{1..5..2}', { step: Symbol('s') }), '(1|3|5)');
checkThrows("F5 step BigInt", () => ours.expand('{1..5}', { step: 10n }), 'TypeError', 'Cannot convert a BigInt value to a number');
checkThrows("F5 step BigInt alpha", () => ours.expand('{a..e}', { step: 10n }), 'TypeError', 'Cannot convert a BigInt value to a number');
check("F5 step BigInt 3-arg wins", () => ours.expand('{1..5..2}', { step: 10n }), ['1', '3', '5']);
checkThrows("F5 compile step BigInt", () => ours.compile('{1..5}', { step: 10n }), 'TypeError', 'Cannot convert a BigInt value to a number');
check("F5 step {valueOf:()=>2}", () => ours.expand('{1..5}', { step: { valueOf: () => 2 } }), ['1', '3', '5']);
check("F5 step [2]", () => ours.expand('{1..5}', { step: [2] }), ['1', '3', '5']);
check("F5 step new Number(2)", () => ours.expand('{1..5}', { step: new Number(2) }), ['1', '3', '5']);
checkThrows("F5 step {valueOf:()=>10n}", () => ours.expand('{1..5}', { step: { valueOf: () => 10n } }), 'TypeError', 'Cannot convert a BigInt value to a number');
checkThrows("F5 step {valueOf:()=>Symbol}", () => ours.expand('{1..5}', { step: { valueOf: () => Symbol('s') } }), 'TypeError', 'Cannot convert a Symbol value to a number');

/* ----------------- Final review F6: compile drops inherited fill keys ----------------- */
check("F6 compile inherited capture dropped", () => ours.compile('{1..3}', Object.assign(Object.create({ capture: true }), { foo: 1 })), '([1-3])');
check("F6 compile inherited-only capture dropped", () => ours.compile('{1..3}', Object.create({ capture: true })), '([1-3])');
check("F6 compile own capture kept", () => ours.compile('{1..3}', { capture: true }), '(([1-3]))');
check("F6 compile inherited transform dropped", () => ours.compile('{1..3}', Object.create({ transform: (v) => 'N' + v })), '([1-3])');
check("F6 compile inherited step dropped", () => ours.compile('{1..5}', Object.create({ step: 2 })), '([1-5])');
check("F6 compile inherited wrap dropped", () => ours.compile('{a..e..2}', Object.create({ wrap: true })), '(a|c|e)');
check("F6 create inherited capture dropped", () => ours.create('{1..3}', Object.create({ capture: true })), '([1-3])');
check("F6 braces inherited expand honoured", () => ours('{1..3}', Object.create({ expand: true })), ['1', '2', '3']);
check("F6 create inherited expand honoured", () => ours.create('{a,b}', Object.create({ expand: true })), ['a', 'b']);
checkThrows("F6 expand inherited maxLength honoured with own keys", () => ours.expand('{a,b}', Object.assign(Object.create({ maxLength: 2 }), { foo: 1 })),
  'SyntaxError', 'Input length (5), exceeds max characters (2)');
check("F6 expand inherited step ignored by fill", () => ours.expand('{1..5}', Object.assign(Object.create({ step: 2 }), { foo: 1 })), ['1', '2', '3', '4', '5']);
checkThrows("F6 expand inherited rangeLimit honoured with own keys", () => ours.expand('{1..3}', Object.assign(Object.create({ rangeLimit: 0 }), { foo: 1 })),
  'RangeError', RL_MSG);

/* ----------------- Final review F7: throwing transform message ----------------- */
checkThrows("F7 transform throws Error (no double prefix)", () => ours.expand('{1..3}', { transform: () => { throw new Error('boom'); } }),
  'Error', 'boom');
checkThrows("F7 transform throws Error on huge range", () => ours.expand('{1..100}{1..100}{1..100}', { transform: () => { throw new Error('boom'); } }),
  'Error', 'boom');
check("F7 compile transform ignored (reference never calls it in compile mode)",
  () => ours.compile('{1..3}', { transform: () => { throw new Error('boom'); } }), '([1-3])');
check("F7 compile transform N+v ignored", () => ours.compile('{1..3}', { transform: (v) => 'N' + v }), '([1-3])');

/* ----------------- Final review F14: sparse arrays ----------------- */
checkThrows("F14 sparse array hole", () => ours([, 'a']),
  'TypeError', "Cannot read properties of undefined (reading 'length')");
checkThrows("F14 sparse array middle hole", () => ours(['{a,b}', , '{1..3}']),
  'TypeError', "Cannot read properties of undefined (reading 'length')");
checkThrows("F14 explicit undefined throws like the reference", () => ours(['{a,b}', undefined]),
  'TypeError', "Cannot read properties of undefined (reading 'length')");

/* ----------------- Final review F5 follow-up: BigInt rangeLimit ----------------- */
// `napi_coerce_to_number` throws for BigInt (verified live), so `rangeLimit`
// is coerced through the global `Number()` function, like `step`. The
// reference's `Number(10n)` converts to 10.
check("F5 rangeLimit BigInt 10n", () => ours.expand('{1..5}', { rangeLimit: 10n }), ['1', '2', '3', '4', '5']);
checkThrows("F5 rangeLimit BigInt 2n", () => ours.expand('{1..5}', { rangeLimit: 2n }),
  'RangeError', RL_MSG);
// valueOf returning a BigInt/Symbol must behave like a raw BigInt/Symbol:
// the 3-arg pattern step wins, so no throw; the 2-arg case throws.
check("F5 step valueOf BigInt 3-arg wins", () => ours.expand('{1..5..2}', { step: { valueOf: () => 10n } }), ['1', '3', '5']);
check("F5 step valueOf Symbol 3-arg alpha wins", () => ours.expand('{a..e..2}', { step: { valueOf: () => Symbol('s') } }), ['a', 'c', 'e']);
if (ref) {
  checkBoth("dual F5 rangeLimit BigInt 10n", (b) => b.expand('{1..5}', { rangeLimit: 10n }));
  checkBoth("dual F5 rangeLimit BigInt 2n", (b) => b.expand('{1..5}', { rangeLimit: 2n }));
  checkBoth("dual F5 step valueOf BigInt 3-arg", (b) => b.expand('{1..5..2}', { step: { valueOf: () => 10n } }));
  checkBoth("dual F5 step valueOf Symbol 3-arg alpha", (b) => b.expand('{a..e..2}', { step: { valueOf: () => Symbol('s') } }));
}

/* ----------------- Final review F6 revised: fill keys are own-only ----------------- */
// `fill-range` reads options through `{ ...options }`, so an inherited
// fill key (step, transform, capture, wrap, shorthand, strictZeros,
// relaxZeros) is invisible to `fill` in BOTH modes — but `exceedsLimit`
// reads `options.step` by direct property access, so an inherited step
// still counts there (as the step for 2-arg ranges, the limit for
// 3-arg ranges). The split is observable: `{1..1500}` + inherited
// `step: 2` returns 1500 items (the limit check used step 2, the fill
// used step 1), while `{1..5..2}` + inherited `step: 2` throws
// (the limit slot is 2).
check("F6rev inherited step 10n ignored by fill", () => ours.expand('{1..5}', Object.create({ step: 10n })), ['1', '2', '3', '4', '5']);
check("F6rev inherited step 10n alpha ignored by fill", () => ours.expand('{a..e}', Object.create({ step: 10n })), ['a', 'b', 'c', 'd', 'e']);
check("F6rev inherited step Symbol alpha ignored by fill", () => ours.expand('{a..e}', Object.create({ step: Symbol('s') })), ['a', 'b', 'c', 'd', 'e']);
checkThrows("F6rev inherited step Symbol numeric throws in limit", () => ours.expand('{1..5}', Object.create({ step: Symbol('s') })),
  'TypeError', 'Cannot convert a Symbol value to a number');
check("F6rev inherited step 2 large range uses step 1 in fill", () => ours.expand('{1..1500}', Object.create({ step: 2 })).length, 1500);
checkThrows("F6rev inherited step 2 is the limit for 3-arg", () => ours.expand('{1..5..2}', Object.create({ step: 2 })),
  'RangeError', RL_MSG);
check("F6rev inherited step 10n is the limit for 3-arg", () => ours.expand('{1..5..2}', Object.create({ step: 10n })), ['1', '3', '5']);
check("F6rev inherited transform ignored in expand", () => ours.expand('{1..5}', Object.create({ transform: (v) => 'N' + v })), ['1', '2', '3', '4', '5']);
check("F6rev inherited step fn ignored by fill", () => ours.expand('{1..5}', Object.create({ step: () => 2 })), ['1', '2', '3', '4', '5']);
check("F6rev inherited step string ignored by fill", () => ours.expand('{1..5}', Object.create({ step: '2' })), ['1', '2', '3', '4', '5']);
check("F6rev non-enumerable own step seen by limit only", () => {
  const o = {};
  Object.defineProperty(o, 'step', { value: 2, enumerable: false });
  return ours.expand('{1..1500}', o).length;
}, 1500);
if (ref) {
  checkBoth("dual F6rev inherited step 10n", (b) => b.expand('{1..5}', Object.create({ step: 10n })));
  checkBoth("dual F6rev inherited step Symbol alpha", (b) => b.expand('{a..e}', Object.create({ step: Symbol('s') })));
  checkBoth("dual F6rev inherited step Symbol numeric", (b) => b.expand('{1..5}', Object.create({ step: Symbol('s') })));
  checkBoth("dual F6rev inherited step 2 large range", (b) => b.expand('{1..1500}', Object.create({ step: 2 })).length);
  checkBoth("dual F6rev inherited step 2 is limit for 3-arg", (b) => b.expand('{1..5..2}', Object.create({ step: 2 })));
  checkBoth("dual F6rev inherited transform ignored in expand", (b) => b.expand('{1..5}', Object.create({ transform: (v) => 'N' + v })));
  checkBoth("dual F6rev inherited step fn ignored", (b) => b.expand('{1..5}', Object.create({ step: () => 2 })));
  checkBoth("dual F6rev non-enumerable own step limit only", (b) => {
    const o = {};
    Object.defineProperty(o, 'step', { value: 2, enumerable: false });
    return b.expand('{1..1500}', o).length;
  });
}

/* ----------------- Final review F7 follow-up: non-Error throws stay raw ----------------- */
// The reference throws its own value: `throw 'oops'` reaches the caller
// as the string, `throw null` as null — not wrapped in an `Error`.
function checkRawThrow(label, fn, expected) {
  cases++;
  let caught;
  let threw = false;
  try { fn(); } catch (e) { caught = e; threw = true; }
  assertions++;
  assert.strictEqual(threw, true, `${label}: expected a throw`);
  assertions++;
  assert.strictEqual(typeof caught, typeof expected, `${label}: thrown typeof`);
  assertions++;
  assert.deepStrictEqual(caught, expected, `${label}: thrown value`);
}
checkRawThrow("F7 transform throws string raw", () => ours.expand('{1..3}', { transform: () => { throw 'oops'; } }), 'oops');
checkRawThrow("F7 transform throws number raw", () => ours.expand('{1..3}', { transform: () => { throw 42; } }), 42);
checkRawThrow("F7 transform throws null raw", () => ours.expand('{1..3}', { transform: () => { throw null; } }), null);
checkRawThrow("F7 transform throws undefined raw", () => ours.expand('{1..3}', { transform: () => { throw undefined; } }), undefined);
checkRawThrow("F7 transform throws object raw", () => ours.expand('{1..3}', { transform: () => { throw { code: 'X' }; } }), { code: 'X' });
checkRawThrow("F7 step valueOf throws string raw", () => ours.expand('{1..5}', { step: { valueOf: () => { throw 'oops'; } } }), 'oops');
if (ref) {
  checkBoth("dual F7 transform throws string raw", (b) => b.expand('{1..3}', { transform: () => { throw 'oops'; } }));
  checkBoth("dual F7 transform throws number raw", (b) => b.expand('{1..3}', { transform: () => { throw 42; } }));
  checkBoth("dual F7 transform throws null raw", (b) => b.expand('{1..3}', { transform: () => { throw null; } }));
  checkBoth("dual F7 transform throws undefined raw", (b) => b.expand('{1..3}', { transform: () => { throw undefined; } }));
  checkBoth("dual F7 transform throws object raw", (b) => b.expand('{1..3}', { transform: () => { throw { code: 'X' }; } }));
  checkBoth("dual F7 step valueOf throws string raw", (b) => b.expand('{1..5}', { step: { valueOf: () => { throw 'oops'; } } }));
}

console.log(`test-adversarial: OK (${assertions} assertions, ${cases} cases${ref ? ', dual-mode vs reference' : ', standalone (no reference)'})`);

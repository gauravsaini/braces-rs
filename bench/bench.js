'use strict';
/**
 * bench.js — benchmark harness for braces-rs vs micromatch/braces v3.
 *
 * Methodology (per LEARNINGS.md #14/#15; G18 fixes):
 *  1. EQUIVALENCE GATE first: every bench input runs through both the JS
 *     reference and the Rust binding; deep-equality (order included) is
 *     required before any timing — speed on wrong output is worthless.
 *     The gate calls the EXACT same closures the timer calls (same
 *     options argument, same `patterns.map(...)` shape for expandMany),
 *     so a timed call can never diverge from a gated call.
 *  2. 5000-iteration warmup per case (V8 JIT gets its best shot).
 *     The cold-compile case skips warmup: warming it would pre-populate
 *     the range caches with the timed patterns.
 *  3. Batched fixed-duration measurement: the clock is read once per
 *     128 ops (not once per op), and ops/s = n / ACTUAL elapsed seconds
 *     (never a fixed 3.0 divisor; the final batch may overshoot the
 *     deadline and the overshoot is counted in the elapsed time).
 *  4. Inputs pre-allocated before timing — except the cold-compile
 *     case, where COLD_GEN runs inside the timed loop (generation is
 *     ~1–3% of the measured time, symmetric on both sides; pre-allocating
 *     the cold inputs is deferred to the next quiet re-bench, so the
 *     published cold numbers stay comparable to run-D).
 *  5. >=5 repetitions per case; median (P50) reported, min also shown.
 *     JS/RS run order alternates per repetition (no systematic
 *     first-run advantage).
 *  6. Same input / same output on both sides — no asymmetric work.
 *  7. Cold-compile case uses a fresh range per call (a new block of
 *     20,000 distinct ranges per repetition) so RR_CACHE /
 *     toRegexRange.cache cannot turn it into a 100% cache-hit test.
 *
 * Usage: node bench.js <path-to-micromatch-braces> <path-to-braces-rs>
 * e.g.   node bench.js /mnt/sdb1/braces-rs/micromatch-braces \
 *                     /mnt/sdb1/braces-rs/src-repo/napi
 * Shortened validation run (NOT for published numbers):
 *   BENCH_WARMUP=200 BENCH_DURATION_MS=200 BENCH_REPS=1 node bench.js ...
 */

const assert = require('assert');
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const jsPath = process.argv[2] || './micromatch-braces';
const rsPath = process.argv[3] || './napi';
const jsBraces = require(jsPath);
const rsBraces = require(rsPath);

const numEnv = (name, dflt) => {
  const v = Number(process.env[name]);
  return Number.isFinite(v) && v > 0 ? Math.floor(v) : dflt;
};
const WARMUP = numEnv('BENCH_WARMUP', 5000);
const DURATION_MS = numEnv('BENCH_DURATION_MS', 3000);
const REPS = numEnv('BENCH_REPS', 5);
const BATCH = 128; // clock reads happen once per BATCH ops, not once per op
const COLD_N = 20000; // distinct ranges per cold-compile repetition

function deepEq(a, b, label) {
  assert.deepStrictEqual(a, b, `equivalence failed for ${label}`);
}

function median(xs) {
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.floor(s.length / 2)];
}

/** Best-effort rustc version for results.json provenance. */
function rustcVersion() {
  const candidates = ['rustc', path.join(os.homedir(), '.cargo', 'bin', 'rustc')];
  for (const c of candidates) {
    try {
      return execFileSync(c, ['--version'], { encoding: 'utf8' }).trim();
    } catch {
      // try next candidate
    }
  }
  return 'unknown';
}

// ---------------- cases ----------------
// `options` is passed verbatim to BOTH the gate and the timer ({} when
// absent) — never `undefined` on one side and `{}` on the other.
const CASES = [
  { name: 'literal (no braces)', fn: 'expand', pattern: 'plain-literal-no-braces-here' },
  { name: 'small list', fn: 'expand', pattern: '{a,b,c}' },
  { name: 'padded range', fn: 'expand', pattern: '{001..300}' },
  { name: 'stepped range', fn: 'expand', pattern: '{0..100..10}' },
  { name: 'alpha range', fn: 'expand', pattern: '{a..z}' },
  { name: 'nested', fn: 'expand', pattern: '{a,{b..d},e}' },
  { name: 'big range', fn: 'expand', pattern: '{1..1000}' },
  { name: 'multi-group', fn: 'expand', pattern: 'user-{200..300}/project-{a,b,c}-{1..10}' },
  { name: 'non-flat multi-group', fn: 'expand', pattern: '(x)-{1..20}-{a,b,c}' },
  { name: 'expand nodupes', fn: 'expand', pattern: '{a,a}{b,b}', options: { nodupes: true } },
  { name: 'compile padded', fn: 'compile', pattern: '{001..300}' },
  { name: 'compile stepped', fn: 'compile', pattern: '{1..10..2}' },
  // NOTE: 'a/{b,c}/d' is a single FLAT brace, not nested — it used to be
  // mislabelled 'compile nested'. The real nested cases follow it.
  { name: 'compile flat', fn: 'compile', pattern: 'a/{b,c}/d' },
  { name: 'compile nested', fn: 'compile', pattern: '{a,{b..d},e}' },
  { name: 'compile nested deep', fn: 'compile', pattern: 'x/{a,{b,{c,d}}}/y' },
  { name: 'default compile', fn: 'default', pattern: '{a,b,c}' },
  { name: 'default expand', fn: 'default', pattern: '{a,b,c}', options: { expand: true } },
  {
    name: 'expandMany batch-100',
    fn: 'expandMany',
    patterns: Array.from({ length: 100 }, (_, i) => `file-{${i % 10},a,b}-{1..5}.txt`),
  },
  // Cold/uncached compile: a fresh range per call (see COLD_GEN below).
  // Gated on a fixed sample; timed on a fresh block per repetition.
  { name: 'compile cold (uncached)', fn: 'cold' },
];

// A fresh range per call: `{<n>..<n+299>}` with n = i + 1 unbounded, so no
// call can hit a range compiled by an earlier call on either side.
// NOTE: the sequence deliberately starts at n = 1, NOT 0 — not because
// `{000..299}` diverges (that divergence was fixed; compile and expand
// agree byte-identically on it, verified 2026-11-30), but to keep the
// cold numbers comparable to the published run-D table, which was
// measured with n starting at 1. Verified: every n in
// {1..3, 9, 10, 57, 99..101, 999..1001, 5000, 9999, 99999,
// 100000, 123456} agrees byte-identically.
const COLD_GEN = (i) => {
  const n = i + 1;
  return `{${String(n).padStart(3, '0')}..${n + 299}}`;
};

// ---------------- timed closures ----------------
// mk() builds the EXACT closures the gate and the timer both call.
const mk = (c) => {
  const o = c.options || {};
  if (c.fn === 'expandMany') {
    const ps = c.patterns;
    return [
      c.name,
      () => ps.map((p) => jsBraces.expand(p, o)),
      () => rsBraces.expandMany(ps, o),
    ];
  }
  if (c.fn === 'expand') {
    const p = c.pattern;
    return [c.name, () => jsBraces.expand(p, o), () => rsBraces.expand(p, o)];
  }
  if (c.fn === 'compile') {
    const p = c.pattern;
    return [c.name, () => jsBraces.compile(p, o), () => rsBraces.compile(p, o)];
  }
  if (c.fn === 'cold') {
    // Placeholder closures for the gate only: each side's first call
    // compiles COLD_GEN(0), so the gate compares identical work. The
    // timed cold run does NOT use these (see benchCold).
    return [c.name, () => jsBraces.compile(COLD_GEN(0), o), () => rsBraces.compile(COLD_GEN(0), o)];
  }
  const p = c.pattern;
  return [c.name, () => jsBraces(p, o), () => rsBraces(p, o)];
};

// ---------------- equivalence gate ----------------
console.log('== equivalence gate ==');
for (const c of CASES) {
  if (c.fn === 'cold') {
    // Gate a fixed sample of the cold generator (the timed run uses
    // fresh patterns per call, so it cannot be gated call-for-call).
    for (const i of [0, 1, 2, 57]) {
      deepEq(rsBraces.compile(COLD_GEN(i), {}), jsBraces.compile(COLD_GEN(i), {}), `compile cold sample ${i}`);
    }
    console.log('  ok: compile cold (uncached) [4 samples]');
    continue;
  }
  const [, jsFn, rsFn] = mk(c);
  deepEq(rsFn(), jsFn(), `${c.name}`);
  console.log(`  ok: ${c.name}`);
}
console.log('Correctness verified — outputs are byte-identical.\n');

// ---------------- timing ----------------
// One batched measurement: BATCH ops per clock read, ops/s from the
// ACTUAL elapsed wall time (final-batch overshoot included).
function timeSide(fn, durationMs) {
  let n = 0;
  const t0 = process.hrtime.bigint();
  const end = t0 + BigInt(durationMs) * 1000000n;
  let now = t0;
  while (now < end) {
    for (let i = 0; i < BATCH; i++) fn();
    n += BATCH;
    now = process.hrtime.bigint();
  }
  return n / (Number(now - t0) / 1e9);
}

function bench(label, jsFn, rsFn) {
  const jsTimes = [];
  const rsTimes = [];
  for (let r = 0; r < REPS; r++) {
    const runJs = () => {
      for (let i = 0; i < WARMUP; i++) jsFn();
      jsTimes.push(timeSide(jsFn, DURATION_MS));
    };
    const runRs = () => {
      for (let i = 0; i < WARMUP; i++) rsFn();
      rsTimes.push(timeSide(rsFn, DURATION_MS));
    };
    // Alternate run order per repetition: no systematic first-run edge.
    if (r % 2 === 0) {
      runJs();
      runRs();
    } else {
      runRs();
      runJs();
    }
  }
  return {
    label,
    js: median(jsTimes),
    jsMin: Math.min(...jsTimes),
    jsP50: median(jsTimes),
    rs: median(rsTimes),
    rsMin: Math.min(...rsTimes),
    rsP50: median(rsTimes),
  };
}

// Cold compile: fixed COLD_N distinct ranges per repetition, no warmup
// (warming would cache the timed patterns). Each repetition uses a fresh
// block, so every timed call is a cache miss on both sides.
function benchCold(label) {
  const jsTimes = [];
  const rsTimes = [];
  for (let r = 0; r < REPS; r++) {
    const base = r * COLD_N;
    const runJs = () => {
      const t0 = process.hrtime.bigint();
      for (let i = 0; i < COLD_N; i++) jsBraces.compile(COLD_GEN(base + i), {});
      return COLD_N / (Number(process.hrtime.bigint() - t0) / 1e9);
    };
    const runRs = () => {
      const t0 = process.hrtime.bigint();
      for (let i = 0; i < COLD_N; i++) rsBraces.compile(COLD_GEN(base + i), {});
      return COLD_N / (Number(process.hrtime.bigint() - t0) / 1e9);
    };
    if (r % 2 === 0) {
      jsTimes.push(runJs());
      rsTimes.push(runRs());
    } else {
      rsTimes.push(runRs());
      jsTimes.push(runJs());
    }
  }
  return {
    label,
    js: median(jsTimes),
    jsMin: Math.min(...jsTimes),
    jsP50: median(jsTimes),
    rs: median(rsTimes),
    rsMin: Math.min(...rsTimes),
    rsP50: median(rsTimes),
  };
}

const results = [];
for (const c of CASES) {
  process.stdout.write(`benching ${c.name} ... `);
  const r = c.fn === 'cold' ? benchCold(c.name) : bench(...mk(c));
  results.push(r);
  console.log(`js=${Math.round(r.js)}/s rs=${Math.round(r.rs)}/s`);
}

console.log(`\n== results (median ops/s, ${REPS} reps, ${DURATION_MS}ms each) ==`);
console.log('pattern | js ops/s | rs ops/s | speedup (rs/js)');
const rows = [];
for (const r of results) {
  const su = r.rs / r.js;
  const line = `${r.label} | ${Math.round(r.js)} | ${Math.round(r.rs)} | ${su.toFixed(2)}x`;
  console.log(line);
  rows.push({
    pattern: r.label,
    js: Math.round(r.js),
    rs: Math.round(r.rs),
    speedup: +su.toFixed(2),
    jsMin: Math.round(r.jsMin),
    rsMin: Math.round(r.rsMin),
    jsP50: Math.round(r.jsP50),
    rsP50: Math.round(r.rsP50),
  });
}
fs.writeFileSync(
  __dirname + '/results.json',
  JSON.stringify(
    {
      node: process.version,
      machine: os.platform() + '/' + os.arch(),
      cpus: os.cpus()[0].model,
      rustc: rustcVersion(),
      // Build flags in force at bench time. The .node under test was
      // built separately; a portable (non-native) build has RUSTFLAGS
      // unset/empty. Record exactly what the environment said.
      rustflags: process.env.RUSTFLAGS || '',
      harness: { warmup: WARMUP, durationMs: DURATION_MS, reps: REPS, batch: BATCH, coldN: COLD_N },
      results: rows,
    },
    null,
    2,
  ),
);
console.log('\nwrote bench/results.json');

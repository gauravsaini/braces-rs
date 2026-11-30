# Final Expert Review — braces-rs — 2026-11-30

**Lane:** final expert review (parent task, depth 2/2). **Repo:** `gauravsaini/braces-rs`.
**Start:** HEAD `181a9f6`, sandbox == box == remote, tree clean (box detached HEAD fixed
in step 0 with `git branch -f master HEAD && git checkout master` — local only, no push).
**End:** HEAD **`a29ab11`** (`a29ab1110a1f9720eaae01ffa90cc18ecfd1e347`), sandbox == box == remote,
tree clean on all three. Two commits, fast-forward push only, no force-push.

## Verdict: PASS (after fixes)

The 03:58 expert review FAILED all six areas (21 gaps G1–G21 + G22, all fixed in
`9585852` + `ff0884f`, box-verified 10:56). This final review, with fresh eyes, found
**14 new gaps F1–F14**: 12 real (fixed), 2 partly/refuted in part (see table). During
verification, probing found **3 further live bugs** the expert did not name (BigInt
coercion, valueOf wrong-object, raw-throw wrapping) — all fixed. After the fixes the
full battery is green on the box clone at the final HEAD (see § Verification).

**Expert run:** `agy --model gemini-4-neon-xhigh --dangerously-skip-permissions -p`, on the
box, 12:51–13:06 AEDT 30 Nov 2026 (pid 3731171). Prompt md5 `35e0f3cec7ef091c1c18f1de1be20cfd`.
Raw output: `~/workspace/braces-rs-final-review-raw.md` (41,050 bytes, md5
`a4734a999d90568e838fada24c95e103`). **Limitation:** the expert ran inside the confined
`antigravity-cli` snap — no `node`/`rustc`/`cargo`, `/mnt/sdb1` denied — so it ran **zero
live probes**; all its verdicts are static-only, runtime marked UNVERIFIED (BLOCKED).
The coordinator ran live probes on the box before and after the expert (12:44–14:40 AEDT)
and every fix below carries probe or inspection evidence. Overall expert verdict: FAIL,
14 gaps F1–F14.

**Bench honesty:** box load 8.9–9.4 throughout (kernel/neural lanes busy). The only bench
numbers from this lane are a shortened spot-check (200 ms, 1 rep): 19/19 win, 1.12x–4.20x
— a smoke check only, **never presented as quiet/clean**. A genuinely quiet re-bench is
still owed (open item). The spot-check overwrote `bench/results.json` once; it was
restored from git immediately (md5 `fb87e646…` re-verified) before any commit.

## Gaps table (expert claim → triage verdict → fix)

| Gap | Expert claim | Triage | Fix (commit) |
|-----|--------------|--------|--------------|
| F1 P0 | fractional pattern steps wrong | CONFIRMED live. JS displaces options + coerces step as limit; RS ignored `args[3]`, used full options | core `exceeds_limit` + displaced `FillOptions::default()` in walk/flat/compile; compile joins `FillOut::List` per `compile.js:44` (`d55abd3`) |
| F2 P0 | CI.yml publishes zero Linux binaries | CONFIRMED by inspection. All 4 Linux builds commented out; publish `needs` only macOS/Windows test | re-enabled on ubuntu-22.04 / ubuntu-24.04-arm (native, no `--use-napi-cross`, `arch` fixed to match runner); new `test-linux-binding` job; publish needs both (`a29ab11`) |
| F3 P1 | exports `types` order | CONFIRMED by inspection (`import: {default, types}`, `require` bare string) | `types` FIRST in both branches; `require` now an object. Verified: ESM + CJS consumer `tsc` probes pass, `@arethetypeswrong/cli` "No problems found", all 4 modes green (`a29ab11`) |
| F4 P1 | tests.yml gaps | PARTLY confirmed. Clone-without-`npm install` real; `BRACES_REF` missing from conformance + adversarial real; `--platform` consistency real. `rust-toolchain@stable` claim REFUTED (`@stable` is the action version; no `toolchain:` input → reads `rust-toolchain.toml`) — NOT changed | `npm install --omit=dev` in clone; `BRACES_REF` to conformance + adversarial; `--platform` added; conformance/adversarial/typecheck added to CI.yml test jobs (`a29ab11`) |
| F5 P1 | `opts_arg` type errors | CONFIRMED live, extensive (maxLength/step coercions vs JS) | `maxLength` Number-only; `step` via `JsUnknown` with `StepVal::{Invalid,Symbol,BigInt}`; `exceeds_limit` returns `Result`; `fill()` explicit arms; `BracesOptions.step` removed (napi cannot express it) (`d55abd3`) |
| F6 P1 | inherited options | MIXED; expert prescription WRONG direction, and my first fix was also WRONG (revised — see § F6 revision). Real divergence is compile-path only at first, then the fill-range spread proved fill keys are own-only in BOTH modes | fill keys own-only both modes; `step` split into `limit_step` (inherited-honoured, exceedsLimit) + fill step (own-only). `OptsMode`/`peek_expand` deleted (`d55abd3`) |
| F7 P1 | throwing transform | PARTLY confirmed. No DoS (RS 8 ms vs JS 1 ms; expert's <50 ms bar already passes). Real defects: double-prefixed message + Abort not short-circuiting + raw throws wrapped in `Error` (found during verification) | message fix; `TransformOut::Abort`; non-Error throws re-thrown raw via immediate `napi_throw` + marker (references cannot hold primitives) (`d55abd3`) |
| F8 P1 | pack OOM | Confirmed by inspection (`Vec::with_capacity` can abort, bypassing `catch_unwind`) | checked capacity + `try_reserve_exact` in all four `pack_*`; `pack_batch` precomputes then reserves once (`d55abd3`) |
| F9 P1 | root `private:false` + d.ts | CONFIRMED. Root `private: false` vs napi `0.1.0`; `index.d.ts:41` `transform?: string \|…` contradicts its own line-18 comment. `index.d.mts:10` sub-point SETTLED — `pnpm --dir napi run typecheck` PASSES, dropped | `private: true`; `string \|` removed (`a29ab11`) |
| F10 P1 | README examples wrong | CONFIRMED live (all three) | `expand('a/{b,c}')` → `['a/b','a/c']`; `create('{1..3}')` → `'([1-3])'`; `braces('{a,b}/file-{1..3}.txt')` → `['(a|b)/file-([1-3]).txt']` (`a29ab11`) |
| F11 P1 | bench/docs dishonesty | CONFIRMED all (stale small-list range, "three clean runs" vs admitted load, self-contradictory compile-flat sentence, wrong fallback deltas, hardcoded `/mnt/sdb1` path, COLD_GEN in timed loop) | ranges/deltas recomputed from the two JSON files (JS +1.1% to −59.8%, RS −5.8% to −58.5%, compile padded −18.7%/−27.5%); "clean runs" → "runs (all under load)"; README perf caveat added; bench.js comment fixed (comment only — loop untouched, pre-allocation deferred to quiet re-bench) (`a29ab11`) |
| F12 P2 | corpus coverage | PARTLY confirmed. 0 fractional-step / `{000..299}` / `1e21` / `1e23` / `1e999999999` fixtures real. Expert's "0 NBSP fixtures" WRONG — 3 existed (NBSP inside a word, not NBSP-only). Stale comments in `bench.js` + `test-adversarial.js` (latter fixed in-lane) | generator gains fractional steps, NBSP-only, `{000..299}`, `1e21`/`1e23`/`1e999999999`, `{step: 1.5}`; output path fixed to write next to itself; corpus regenerated on the box: **2119 fixtures (+111)**, gate 2092/27/0 (`d55abd3` + `a29ab11`) |
| F13 P2 | PUBLISH.md sizes stale | CONFIRMED (`.node` 820,952 B vs 794.3kB claimed; `index.js` 9,758 B vs 7.8kB; `package.json` 2,110 B vs 1.9kB) | fresh `npm pack --dry-run` LAST, after rebuild: shasum `5fe70e73…`, 400.0 kB / 852.2 kB, 9 files (`a29ab11`) |
| F14 P2 | hygiene | Mostly REFUTED (`powi` vs `pow` at 1e23 — byte-identical; `unwrap()`s — inputs provably non-NaN; `flatten`/`append` recursion — bounded depth ≤2; magic transform tags — internal only). Two confirms: sparse arrays + `opt_transform` double read | sparse arrays fixed (indexed `for` loop); `opt_transform` double read NOT fixed (no observable effect except pathological getters; documented) (`d55abd3`) |

## Live bugs found during verification (not in the expert's list)

1. **BigInt step on 3-arg patterns** — RS threw `TypeError: Cannot convert a BigInt value
   to a number` where JS returns values (`{1..5..2}` + `10n`). Root cause: `napi_coerce_to_number`
   throws on BigInt in this environment (verified in napi-2.16.17 source). Fix: `js_to_number`
   via the global `Number` function (mirrors `js_to_string`); applied at 3 sites incl. a new
   BigInt arm in `opt_range_limit`. New `.node` md5 `537f8c46…`.
2. **valueOf inspected the wrong object** — `opt_step`'s Object branch called valueOf on the
   OPTIONS object (`obj.raw()`) instead of the step value (`v.raw()`); the branch was dead code.
   Fix: `v.raw()`. New `.node` md5 `e04572a6…`.
3. **F6 revision** — dual-mode run failed on `dual F6 expand inherited step + own`: JS ignores
   inherited `step: 2` in expand. Root cause (reference source): fill-range's `fill` opens with
   `let opts = {...options}` — a spread copies only OWN ENUMERABLE keys — in BOTH modes.
   Correct model: fill keys own-only both modes; `limit_step` inherited-honoured. Discriminator:
   `{1..1500}` inherited step 2 → JS 1500 items (limit path sees it), RS now 1500 (was 750).
   New `.node` md5 `c3e5d3ea…`.
4. **F7 raw-throw follow-up** — JS throws the RAW value when a transform throws a string/number/
   null/undefined/plain-object; RS wrapped it in `Error`. First attempt (napi reference slot)
   failed: `napi_create_reference` rejects primitives (status 1 = `napi_invalid_arg`). Final
   approach: re-throw the raw value immediately at capture (`napi_throw`) and store only a
   marker; the entrypoint returns a dummy `Error` that napi-rs's `throw_into` replaces with the
   pending exception. Also simplified: `take_transform_error()`/`guard()` no longer take `env`
   (the marker arm does zero N-API calls) — this fixed the 3 napi lib unit tests that broke on
   the `env` threading. New `.node` md5 `14cd3f17…` (final).
5. **chain.js segfault at 512 KB** — the PROBE's bug (`JSON.stringify` on the 4999-deep AST
   recurses in JS), not a library bug. Corrected probe (`chain2.js`, iterative node walk):
   parse OK, 15,001 nodes, process alive at 512 KB and 1 MB.

## Verification (box clone, final HEAD `a29ab11`, load 9.3)

| Gate | Result |
|------|--------|
| core `cargo test -p braces-core` | **45/45** (9 lib + 1 conformance + 7 CVE + 21 lane_a_gaps + 7 multigroup) |
| napi lib `cargo test -p braces-napi` | **5/5** |
| conformance `node tools/check-conformance.js` | **2092 pass / 27 artifact / 0 real-fail / 2119 total** |
| multigroup / CVE / artifacts / silence (`pnpm --dir napi run test`) | **88 / 62 / 71 / OK** |
| adversarial standalone / dual-mode | **206 assertions, 192 cases / 394 assertions, 286 cases** |
| typecheck `pnpm --dir napi run typecheck` | exit 0 |
| ESM smoke | OK |
| stack: CVE @ `ulimit -s 1024` (1 MB) | OK (62 assertions) |
| stack: chain(4999) parse @ 512 KB / 1 MB | OK, 15,001 nodes, process alive |
| stack: chain(4999) expand/compile/stringify @ 512 KB | OK |
| bench spot-check (200 ms, 1 rep, load ~9 — NOT clean) | 19/19 win, 1.12x–4.20x |
| F3 exports | ESM + CJS consumer `tsc` OK; ATTW "No problems found", 4/4 green |
| F13 pack | `npm pack --dry-run`: shasum `5fe70e73720c355fe509705a2960a75a7307dc7c`, 400.0 kB / 852.2 kB, 9 files |

One core-test failure occurred mid-lane and was fixed in-lane: `conformance.rs` asserted
the hardcoded count 2008; updated to 2119 (fixture count + pass count). Final full run
above is green with no failures.

**Sync discipline:** sandbox == box verified by file-list diff + combined md5 of all 30
changed files (`12c10a63…` both sides). One bulk rsync silently failed to transfer 9 files
(doc/workflow edits) and one file (`napi/package.json`) — caught by the manifest diff,
re-synced individually, re-verified. One early rsync flattened 8 files into the repo root;
verified byte-identical-or-stale vs their real paths and removed (own accidental copies).
The box merge initially aborted on the dirty tree; the worktree was reset with
`git checkout -- .` (content already committed in the sandbox and pushed) and then
fast-forwarded — nothing was lost.

## Commits (pushed fast-forward, remote == local verified)

- `d55abd3` — `fix: final expert review — F1/F5/F6/F7/F8/F14 correctness fixes`
  (17 files: core, napi, tests, regenerated corpus + binding.js/d.ts)
- `a29ab11` — `docs: final expert review — packaging, CI and docs honesty`
  (13 files: workflows, README/BENCH/DIVERGENCES/PUBLISH, bench.js, package.json files,
  pnpm-lock, conformance-report)

`.node` files are gitignored (not tracked) — the fresh build (`14cd3f17…`, 822,168 B) stays
on the box only. `napi/binding.js` + `napi/binding.d.ts` ARE tracked (generated by the
pinned @napi-rs/cli 2.18.4) and were committed as regenerated (formatting churn from the
CLI version: semicolons dropped, `U16String` type names).

## Documented deviations from the expert's prescribed steps

- F4 `rust-toolchain@stable` claim refuted — not changed.
- F6 direction reversed — own-only for compile fill keys became own-only for BOTH modes
  (fill-range spread), with the `limit_step` split.
- F7 DoS framing rejected — 8 ms is not a DoS; message + raw-throw are the real defects.
- Bench cold loop — comment-only fix; loop untouched (changing it would invalidate run-D
  cold numbers; pre-allocation deferred to the quiet re-bench).
- F14 `powi`/unwrap/flatten/tags — refuted / no-fix, documented above.
- F9 `index.d.mts` sub-point — settled by passing typecheck, dropped.
- F2 publish gating on `tests.yml` via `needs` is impossible (cross-workflow) — left as an
  open item, not pretended otherwise.
- F12 JS-fatal patterns `{1e21..1e21}`, `{1e23..1e23}`, `{9007199254740992..9007199254740994}`
  EXCLUDED from the generator (verified V8-fatal in child processes, exit 133) — covered in
  adversarial dual-mode only.

## Remaining open items

1. **Genuinely quiet re-bench** — box never quieted (load 8.9–9.4 all lane); run-D numbers
   stay the published ones, now honestly labeled as under-load.
2. **npm publish** — needs the user's `NPM_TOKEN` + `v*` tag; never attempted. Tarball now
   contains only `braces-rs.linux-x64-gnu.node`; the other triples must be built (CI.yml
   now builds them) before a real publish works everywhere.
3. **Publish gating on `tests.yml`** — cannot be expressed via `needs` (cross-workflow);
   needs repo settings (branch protection / required checks), not a workflow edit.
4. **`opt_transform` double read** (P2 nit) — not fixed; no observable effect except
   pathological getters.
5. **Clippy / rustfmt unverifiable on the box** — neither toolchain (stable nor 1.98.1) has
   them installed; no CI gate covers them.
6. **Prettier `--check` not run** — prettier is unavailable in the sandbox and on the box
   (root devDep never installed); edits follow surrounding style; neither workflow gates on it.
7. **Windows aarch64 `arch: x64` in CI.yml** — pre-existing value, left untouched (the
   runner is x64; `setup-node` arch is the runner's node arch). Flagged, not changed: no
   evidence it is broken.
8. **Non-enumerable inherited option corner in `nopts`** — covered for own keys only.
9. **Expert review was static-only** (snap confinement) — runtime verdicts in this report
   are the coordinator's live probes, not the expert's.

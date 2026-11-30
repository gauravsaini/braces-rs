# Box verification — braces-rs, 2026-11-30

Coordinator: subagent (parent: main agent). Trigger: user approved the
goal at 08:36 AEDT 30 Nov 2026 ("Goal approve kar diya hai... Since goal
is approved, anything in between is also approved. Stay honest in your
fixes and ask expert opinion in case you face any challenges.") — that
approval explicitly covers verifying, building, testing, and benchmarking
the cloned repo on the box.

## State at resume (verified by coordinator, 08:37 AEDT)

- Box clone: `/mnt/sdc3/muse/braces-rs`, HEAD
  `ff0884f88ba6221be5fc7e9a7d49ec37d2b37b67`, tree clean, `/mnt/sdc3`
  52G free. No re-clone needed.
- Sandbox HQ: `~/workspace/braces-rs`, master == origin/master ==
  `ff0884f`, tree clean.
- Box: 8 CPUs, loadavg 2.35 at 08:37 (one neural python process
  `pro_node_box.py` at ~81% of 1 core; no QEMU `run_kernel` running).
  Toolchain: rustc/cargo 1.98.1 (`~/.cargo/bin`, not on default PATH),
  Node v20.19.4. JS reference: `/mnt/sdb1/braces-rs/micromatch-braces`.
  No `.node`/`.so` in the fresh clone yet — build required.
- Previous box coordinator (db77392a) stopped at step 1 on the
  execution-risk safeguard; nothing was run from the clone. That block
  is lifted by the 08:36 goal approval (scope: this lane only).

## Lanes

- VERIFY (child 76bdc926): G1–G22 fix-presence spot-check, portable
  build + fingerprint, full battery, P0 probe re-run. Findings:
  `/mnt/sdc3/muse/braces-rs/FINDINGS-BOX-VERIFY.md`.
- BENCH: spawns after VERIFY completes (needs the fresh `.node` and a
  quiet window; never under load).

## Results

### VERIFY lane — PASS (child 76bdc926, completed 08:43 AEDT)

- **Spot-check G1–G22: 22/22 PASS, 0 missing.** No code changed, no commits.
- **Build (portable, no RUSTFLAGS):** `cargo build --release` exit 0
  (54.76 s), `CARGO_TARGET_DIR=/home/muse/.target/braces-rs-box`.
  `.so` 820,952 bytes, mtime 08:40 AEDT, sha256
  `f349d5f13ea11c4b18c8c9e194804b62c6c4de6f57481847193b0d6625c6c3c9`.
  `.node` `napi/braces-rs.linux-x64-gnu.node`, 820,952 bytes, mtime
  08:41 AEDT, identical sha256, md5
  `40c6ad52c240c42f2767a0e3ea19eb76` — **byte-identical to the run-D
  build** (same size + md5). Assembled by copying the `.so` (no
  node_modules/napi-CLI on the box), as run-D did. **0 warnings**
  (forced recompile of both crates, grep found zero warning lines).
- **Battery — all 12 gates green:** core 41 passed; napi lib 5 passed;
  conformance 1981/27/0; multigroup 88; CVE 62; artifacts 71;
  adversarial 126 dual / 100 standalone; silence OK; CVE @1 MB OK;
  deep chain @512 KB OK; ESM `['a','b']`.
- **P0 probes: 15/16 MATCH.** The one non-match is a documented safety
  divergence: G15 `expand('{1e23..1e23}')` — RS returns `["1e+23"]` in
  0.10 ms (the exact JS-specified value); the JS reference itself dies
  with a V8 fatal growing the array forever. Same class as G6
  (`["9007199254740992"]`, JS also V8-fatal — confirmed). Documented in
  DIVERGENCES.md §8. G15 compile path MATCHES byte-identical.
- **Load:** 2.25–4.63 across the run (8 CPUs; neural python process
  live throughout). No bench run made.
- Findings: `/mnt/sdc3/muse/braces-rs/FINDINGS-BOX-VERIFY.md` (box).
  `.verify-ready` touched 08:43 AEDT. Both files untracked; tree
  otherwise clean. No expert consultation needed; no commits/push.

### BENCH lane — PASS (child 1fd3b15f, completed ~10:53 AEDT)

- **Binary re-verified:** `.node` md5
  `40c6ad52c240c42f2767a0e3ea19eb76`, 820,952 bytes, mtime 08:41 — same
  before and after the bench. No rebuild.
- **Quiet window: NEVER quiet — 0/14 checks, 08:44–10:36 AEDT.**
  1-min load 2.64–23.40; blockers: neural Lane C `recompute_600_bf16.py`
  (322–373%), Vistiq blender/pytest/`vistiq loop` (up to 497%), kernel
  `run_kernel` T767 (97.8% from 09:51), Kevin tsx node (336%).
  Quietest observed: 08:46, load 3.06 — still not quiet. Per the brief
  the lane ran ONCE at window end as a declared FALLBACK run:
  10:36:14–10:46:48 AEDT, load 16.85 → 14.95, exit 0, equivalence gate
  19/19 ok. Full log: `/mnt/sdc3/muse/braces-bench/quiet-window.log`.
- **New results — `bench/results.json` md5
  `5ea1dfb6cd21040e253ec262b3296eb0` (preserved in-repo as
  `bench/results-fallback-2026-11-30.json`; run-D file restored as
  `bench/results.json` afterwards, md5 `fb87e646…` re-verified, so the
  published table stays run-D). 19/19 patterns > 1.0x (median),
  range 1.14x–3.90x: 17 WIN, 2 THIN (compile flat 1.14x, default
  compile 1.14x), 0 FAIL.**

| pattern | new speedup | run-D | delta |
|---------|---:|---:|---:|
| literal | 3.13x | 2.80x | +0.33 |
| small list | 3.90x | 4.14x | −0.24 |
| padded range | 1.75x | 1.66x | +0.09 |
| stepped range | 1.42x | 1.86x | −0.44 |
| alpha range | 1.84x | 1.63x | +0.21 |
| nested | 1.63x | 1.61x | +0.02 |
| big range | 1.42x | 1.32x | +0.10 |
| multi-group | 1.91x | 1.94x | −0.03 |
| non-flat multi-group | 2.07x | 2.23x | −0.16 |
| expand nodupes | 2.34x | 1.35x | +0.99 |
| compile padded | 1.80x | 2.02x | −0.22 |
| compile stepped | 1.89x | 1.78x | +0.11 |
| compile flat | 1.14x | 1.08x | +0.06 |
| compile nested | 1.21x | 1.13x | +0.08 |
| compile nested deep | 1.31x | 1.27x | +0.04 |
| default compile | 1.14x | 1.17x | −0.03 |
| default expand | 1.49x | 1.63x | −0.14 |
| expandMany batch-100 | 2.19x | 1.99x | +0.20 |
| compile cold (uncached) | 3.10x | 2.76x | +0.34 |

- **Honest read:** every absolute ops/s is down vs run D (js −1% to
  −60%, rs −6% to −59%); compile family fell most (~50–60%).
  `expand nodupes` +0.99 is a LOAD ARTIFACT (JS −55%, RS −22%), not
  an improvement — never cite 2.34x as the build getting faster.
  `stepped range` −0.44 is the mirror image. Thin patterns' rep
  ranges overlap under load: worst-rep RS vs median JS is 0.92x
  (compile flat), 0.97x (default compile), 0.96x (compile nested
  deep); min-vs-min still wins (1.04x / 1.31x / 1.08x). No pattern in
  the 1.0x–1.05x band, so no confirmation run and no expert call were
  triggered; no perf fix implemented. `.bench-ready` touched 10:53 AEDT.
- Findings: `/mnt/sdc3/muse/braces-rs/FINDINGS-BOX-BENCH.md` (box),
  pulled back byte-verified (md5 `ad029810…` both sides).
- **Lane recommendation (accepted):** gate PASS stands — superiority
  re-confirms even under adverse load — but the fallback table is NOT
  published as clean numbers. A genuinely quiet re-bench is still owed
  before these numbers are quoted; until then the fallback run stands
  as the honest record, load context attached.

## Pull-back, restore, commit (coordinator)

- Pulled back via `box-sync.sh pull` (no `--delete`), byte-verified
  by md5 both sides: `FINDINGS-BOX-VERIFY.md` (`43acc3e0…`),
  `FINDINGS-BOX-BENCH.md` (`ad029810…`), fallback `bench/results.json`
  → `bench/results-fallback-2026-11-30.json` (`5ea1dfb6…`).
- Run-D `bench/results.json` restored on the box from the lane's backup
  (`/mnt/sdc3/muse/braces-bench/results-runD.json`, md5 `fb87e646…`
  re-verified after restore); box tree then clean except untracked
  findings + `.verify-ready`/`.bench-ready` markers (markers stay on
  the box only, not committed).
- Committed from the sandbox (conventional commit, explicit pathspecs):
  `BOX-VERIFY-2026-11-30.md`, `FINDINGS-BOX-VERIFY.md`,
  `FINDINGS-BOX-BENCH.md`, `bench/results-fallback-2026-11-30.json`,
  `BENCH.md` (fallback-run note; run-D table untouched). Pushed
  fast-forward; remote head == local head verified; tree clean.
  No force-push, no npm publish.

## Final verdict

**BOX LANE PASS.** Fixes G1–G22 verified present on a fresh box clone;
full battery green on the box; benchmarks re-confirm superiority
**19/19, 1.14x–3.90x median** on the fallback run under heavy load
(and 19/19, 1.08x–4.14x on the clean run-D table, which remains the
published numbers). Thinnest: compile flat 1.14x / default compile
1.14x — within noise of parity on worst reps under load; pre-existing
FFI floor, not a regression. Open item: genuinely quiet re-bench when
the box frees up (neural Lane C + Vistiq + kernel lanes were the
blockers); npm publish still needs the user's `NPM_TOKEN` + `v*` tag.

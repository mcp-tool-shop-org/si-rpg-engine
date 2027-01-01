# si-rpg-engine: how it works

Mapped at 2027-01-01 from commit b406b15 by Atlas 1.28.0.

## What this is

Deterministic 3D RPG tick: the model proposes, a checker admits, and the host draws committed frames. (written by a person)

20 parts, mostly JSON data (619 files) and Markdown (108); code in JavaScript (143), Rust (10), TypeScript (3), shell (3), CSS (2), Astro (1) and HTML (1). Work enters through 19 doors; the busiest is CI, which reaches 11 parts. It deploys a site to GitHub Pages. People run host, load, play and replay. fuzz_box_step, fuzz_mesh_validate and fuzz_solver_step are commands built from fuzz (nothing ships them). bench, host, load, play, propose, replay and write-golden are commands of a private package (nothing ships them).

## What changed since 2027-01-01 (f6a7855)

- CI's pull request trigger no longer names `.github/workflows/ci.yml`, `atlas/**`, `codecov.yml`, `fixtures/**`, `fuzz/**`, `harness/**`, `package-lock.json`, `package.json`, `packages/**`, `predicates/**`, `solver/**`, `tools/**`, `tsconfig.json` and `worlds/**`.
- CI now also runs tools/verify-archives.test.mjs.
- Release now also runs harness/binding.test.js, harness/bundle.test.js, harness/caps.test.js and 51 more.
- And 1 more change to a door.
- package.json is now also read by tools/publish-release.sh and tools/verify-archives.test.mjs.
- tools/publish-release.sh is now read by tools/verify-archives.test.mjs.
- tsconfig.json is now also read by .github/workflows/release.yml.
- release-tests is a new part, drawn from `tools/*.test.mjs`.
- 1 file added and 13 changed content, across 5 parts.

## What comes in

1. **CI.** On a pull request; on a push to main touching 14 paths; or by hand. Runs harness/binding.test.js, harness/bundle.mjs, harness/bundle.test.js and 57 more; checks fixtures/golden-arith.txt, fixtures/golden.txt, harness/arith.mjs and 106 more.
2. **Release.** When a tag matching `v*` is pushed; or by hand. Runs harness/binding.test.js, harness/bundle.test.js, harness/caps.test.js and 54 more; checks harness/arith.mjs, harness/behaviour.mjs, harness/bundle.mjs and 107 more.
3. **Corpus.** On a schedule (`17 6 * * 1`), Monday at 06:17 UTC; or by hand. Runs harness/corpus.mjs and solver/build.mjs.
4. **Deploy site to GitHub Pages.** On a push to main touching 2 paths; or by hand. Runs site/astro.config.mjs and site/src/.
5. **OpenSSF Scorecard.** On a `branch_protection_rule` event; on a schedule (`53 22 * * 4`), Thursday at 22:53 UTC; or by hand. Runs no file this map can see.
6. **propose** (a command of a private package, which nothing ships). Runs packages/propose/bin/propose.js.
7. **bench** (a command of a private package, which nothing ships). Runs packages/bench/bin/bench.js.
8. **host** (a command of a private package, which nothing ships, from package.json). Runs packages/host/bin/host.js.
9. **host** (a command people run, from packages/host/package.json). Runs packages/host/bin/host.js.
10. **load** (a command of a private package, which nothing ships, from package.json). Runs packages/load/bin/load.js.
11. **load** (a command people run, from packages/load/package.json). Runs packages/load/bin/load.js.
12. **write-golden** (a command of a private package, which nothing ships). Runs harness/sim.mjs and harness/write-golden.js.
13. **play** (a command of a private package, which nothing ships, from package.json). Runs packages/tick/bin/play.js.
14. **play** (a command people run, from packages/tick/package.json). Runs packages/tick/bin/play.js.
15. **replay** (a command of a private package, which nothing ships, from package.json). Runs packages/tick/bin/replay.js.
16. **replay** (a command people run, from packages/tick/package.json). Runs packages/tick/bin/replay.js.
17. **fuzz_box_step** (a command built from fuzz, which nothing ships). Runs fuzz/fuzz_targets/fuzz_box_step.rs.
18. **fuzz_mesh_validate** (a command built from fuzz, which nothing ships). Runs fuzz/fuzz_targets/fuzz_mesh_validate.rs.
19. **fuzz_solver_step** (a command built from fuzz, which nothing ships). Runs fuzz/fuzz_targets/fuzz_solver_step.rs.

## What happens through CI

1. The workflow runs 10 files in bench, 24 files in harness, packages/host/host.test.js in host, packages/load/load.test.js in load, packages/propose/propose.test.js and packages/propose/record.test.js in propose, and 22 files in 8 more places; it checks fixtures/golden-arith.txt and fixtures/golden.txt in fixtures, 16 files in harness, packages/bench/ in bench, packages/tool/ in cli-support, packages/frame/frame.js, packages/frame/hash.js and packages/frame/types.d.ts in frame, and 56 files in 9 more places.
   1. Inside harness/bundle.mjs, `makeBundle` does, in order: `withRecords` and `captureBundle` (tick).
   2. Inside harness/course.test.js, `stepRun` does, in order: `recordRun` and `createWorld` (tick).
   3. Inside harness/outcome.test.js, `translatedRun` does, in order: `productInit`, `recordRun`, `createWorld` (tick), `sleepWatch` and `applyProductAct`.
   4. Inside harness/restore.test.js, `plantedRerun` does, in order: `replayTo`, `events.mjs` (4 steps), `replayTo`, `createWorld` (tick), `createHasher` (frame), `endLine` and `endLine`.
   5. Inside harness/soundness.test.js, `evict` does, in order: `createWorld` (tick) and `createHasher` (frame).
   6. Inside harness/sweep.test.js, `sweepOf` does, in order: `loadScene` (tick) and `sweep.js` (load, 3 steps).
   7. **`loadScene`** (tick) runs, in order: `createWorld`, `validateMesh` and `beliefRefusal`.
   8. **`sweep`** (load) runs, in order: `loadIntentRules` (tick), `createWorld`, `createMemory`, `createRestorableTick` and `worldFloor`.
   9. Inside packages/bench/finding.test.js, `run` does, in order: `copyCheckout`, `plants.js` (3 steps) and `runBench`.
   10. **`runBench`** runs, in order: `samePath`, `oneTreePerProcess`, `listFiles`, `readAnchors`, `trees.js` (4 steps) and `build.js` (4 steps).
   11. Inside packages/bench/rungs.test.js, `run` does, in order: `copyCheckout`, `apply` and `runBench`.
   12. **`runBench`** runs, in order: `samePath`, `oneTreePerProcess`, `listFiles`, `readAnchors`, `trees.js` (4 steps) and `build.js` (4 steps).
   13. Inside packages/propose/propose.test.js, `probeSession` does, in order:
      1. `loadRoles` (tick)
      2. `scratchWorld`
      3. `loadIntentRules`
      4. `createWorld`
      5. `createMemory`
      6. `createTick`
      7. `runSession`
      8. `settle`
      9. `writeSession`
   14. **`createTick`** (tick) runs, in order: `createHasher` (frame), `installMinds`, `mixMinds` and `commitFrame`.
   15. **`runSession`** runs, in order: `templateSlots`, `renderTemplate`, `beliefKeys` (tick), `buildSchema` and `record.js` (3 steps).
   16. Inside packages/propose/record.test.js, `verifyInHead` does, in order: `find` (bench), `copyCheckout`, `apply` and `apply`.
   17. Or, when `!p || p.inBase`, `verifyInHead` does `verifySession` instead.
   18. **`verifySession`** runs, in order:
      1. `manifestHash` (tick)
      2. `validateManifest`
      3. `canonical`
      4. `sha256`
      5. `canonical`
      6. `sha256`
      7. `canonical`
      8. `sha256`
      9. `canonical`
      10. `readRoleOutput`
      11. `stampProposal`
      12. `canonical`
   19. **`copyCheckout`** (bench) runs, in order: `copyTree` and `copyProduct`.
   20. Inside packages/tick/gate.test.js, `roleTick` does, in order: `catalogOf`, `loadIntentRules`, `createMemory`, `fixtureWorld`, `createWorld` and `createTick`.
   21. **`createTick`** runs, in order: `createHasher` (frame), `installMinds`, `mixMinds` and `commitFrame`.
   22. Inside packages/tick/load-hash.test.js, `snapshotAtLoad` does, in order: `createWorld` and `createHasher` (frame).
   23. Inside packages/tick/order.test.js, `firstHashes` does, in order: `createWorld`, `loadIntentRules`, `createMemory` and `createTick`.
   24. **`createTick`** runs, in order: `createHasher` (frame), `installMinds`, `mixMinds` and `commitFrame`.
   25. Inside packages/tick/tick.test.js, `fresh` does, in order: `fixtureWorld`, `createWorld`, `loadIntentRules`, `createMemory` and `createTick`.
   26. **`createTick`** runs, in order: `createHasher` (frame), `installMinds`, `mixMinds` and `commitFrame`.
2. It writes to solver/dist/, which is not tracked.
3. It runs git.
4. It uploads coverage to Codecov.

## Who reads the results

CI writes only to solver/dist/, which is not tracked.

## The other doors

**Release** runs harness/binding.test.js, harness/bundle.test.js, harness/caps.test.js and 54 more, checks harness/arith.mjs, harness/behaviour.mjs, harness/bundle.mjs and 107 more, writes to .release and solver/dist/, which are not tracked, runs git, and creates a GitHub release on a tag push.

**Corpus** runs harness/corpus.mjs and solver/build.mjs, reaches cli-support, frame, load and tick, writes to fixtures/sweep/verdicts.json and to solver/dist/, which is not tracked, runs git, and opens an issue when it fails.

**Deploy site to GitHub Pages** runs site/astro.config.mjs and site/src/, and deploys the site.

**OpenSSF Scorecard** runs no file this map can see and uploads a SARIF report to code scanning.

**propose** (a command of a private package, which nothing ships) runs packages/propose/bin/propose.js and reaches cli-support, frame, harness and tick.

**bench** (a command of a private package, which nothing ships) runs packages/bench/bin/bench.js, reaches cli-support, solver and tick, writes to fixtures/solver.sha256 and to solver/dist/, which is not tracked, and runs git.

**host** (a command of a private package, which nothing ships, from package.json) runs packages/host/bin/host.js and reaches cli-support, frame and tick.

**host** (a command people run, from packages/host/package.json) runs packages/host/bin/host.js and reaches cli-support, frame and tick.

**load** (a command of a private package, which nothing ships, from package.json) runs packages/load/bin/load.js, reaches cli-support, frame and tick, and runs git.

**load** (a command people run, from packages/load/package.json) runs packages/load/bin/load.js, reaches cli-support, frame and tick, and runs git.

**write-golden** (a command of a private package, which nothing ships) runs harness/sim.mjs and harness/write-golden.js, reaches cli-support, frame and tick, and writes to fixtures/golden-behaviour.json and fixtures/golden.txt.

**play** (a command of a private package, which nothing ships, from package.json) runs packages/tick/bin/play.js and reaches cli-support and frame.

**play** (a command people run, from packages/tick/package.json) runs packages/tick/bin/play.js and reaches cli-support and frame.

**replay** (a command of a private package, which nothing ships, from package.json) runs packages/tick/bin/replay.js, reaches cli-support and frame, and runs git.

**replay** (a command people run, from packages/tick/package.json) runs packages/tick/bin/replay.js, reaches cli-support and frame, and runs git.

**fuzz_box_step** (a command built from fuzz, which nothing ships) runs fuzz/fuzz_targets/fuzz_box_step.rs and reaches solver.

**fuzz_mesh_validate** (a command built from fuzz, which nothing ships) runs fuzz/fuzz_targets/fuzz_mesh_validate.rs and reaches solver.

**fuzz_solver_step** (a command built from fuzz, which nothing ships) runs fuzz/fuzz_targets/fuzz_solver_step.rs and reaches solver.

## What breaks what

- **cli-support** is imported by 6 parts (bench, harness, host, load, propose, tick) and sits on the path of 14 doors.
- **tick** is imported by 5 parts (bench, harness, host, load, propose) and sits on the path of 14 doors.
- **frame** is imported by 2 parts (harness, tick) and sits on the path of 13 doors.
- **solver** is imported by 1 part (fuzz), is run as a child process by 1 part (bench), and sits on the path of 7 doors.
- **harness** is imported by 1 part (propose), and by 1 more only from tests; it sits on the path of 5 doors.
- **load** is imported by 1 part (harness), and by 1 more only from tests; it sits on the path of 5 doors.
- **propose** is imported by 1 part (bench) and sits on the path of 3 doors.
- **fixtures/golden.txt** is written by harness and read by harness and workflows, and by 3 tests; a hand edit reaches every reader.

## What tends to change together

- **packages/propose/bin/propose.js** and **packages/propose/seat.js** changed together in 10 of 14 commits, inside the propose part.
- **packages/host/host.test.js** and **packages/host/session.js** changed together in 9 of 13 commits, inside the host part.
- **packages/propose/prompt.js** and **packages/propose/seat.js** changed together in 9 of 13 commits, inside the propose part.
- **packages/bench/bench.js** and **packages/bench/neutral.test.js** changed together in 5 of 8 commits, inside the bench part.
- **packages/propose/bin/propose.js** and **packages/propose/propose.test.js** changed together in 11 of 18 commits, inside the propose part.

2 files changed together with their own tests, as expected.

Confidence is low: fewer than 25 source files reach 10 revisions in the window.

Window: 180 days; a pair counts from 3 shared commits, since 20 source files reach 10 revisions and the floor had fallen; it rises back to 10 when 25 do.

## What no test touches

Every code part is imported by at least one test.

## Written but never read

- **fixtures/law-runs/** is written by harness/law-runs.mjs and read by nothing else in this repository.
- **fixtures/t7c-runs/** is written by tools/coordinator/t7c-runs.mjs and read by nothing else in this repository.

## Helpers that look duplicated

No two parts export a helper that looks alike.

## Generated, never hand-edited

- **fixtures/golden-behaviour.json** has a block written by harness/write-golden.js.
- **fixtures/golden.txt** is written by harness/write-golden.js.
- **fixtures/law-runs/** is written by harness/law-runs.mjs.
- **fixtures/solver.sha256** has a block written by solver/build.mjs when run without --check.
- **fixtures/sweep/verdicts.json** has a block written by harness/corpus.mjs.
- **fixtures/t7c-runs/** is written by tools/coordinator/t7c-runs.mjs.

## Hand-authored

People write .github/, docs/ and the repository root. The data in predicates/beliefs/, predicates/hazards/, predicates/intents/, predicates/roles/ and worlds/ is written by no code this map names; 2 writes with paths built at run time may land here.

## Where to start

.github/workflows/ci.yml → harness/bundle.mjs → packages/tick/bundle.js → packages/tick/runs.js → packages/tick/memory.js → packages/tick/trust.js

Read those in order to follow one pull request end to end.

Beside the path, packages/tick/bundle.js also calls packages/tick/difference.js and packages/tick/trace-line.js.

## What this map cannot see

- 19 imports could not be resolved: `harness/bundle.test.js` imports `../solver/dist/solver.mjs`, which a build generates; `harness/caps.test.js` imports `../solver/dist/solver.mjs`, which a build generates; `harness/corpus.mjs` imports `../solver/dist/solver.mjs`, which a build generates; and 16 more.
- 2 writes and 7 reads use paths built at run time and are not named here.
- 11 writes go to places this repository does not track, so they are not listed as generated.
- 37 writes and 83 reads go to a path their caller passes, not to this repository.
- 6 writes and 58 reads go to the directory the command is run in, not to this repository.
- 9 writes and 1 read go to a temporary directory or a path their caller passes, not to this repository.
- 2 writes and 6 reads go to the directory the command is run in or a path their caller passes, not to this repository.
- 1 read goes to a temporary directory, not to this repository.
- 11 commands are built at run time and not followed, 6 of them in tests.
- 35 files belong to no part: site/astro.config.mjs, site/package-lock.json, site/package.json and 32 more.
- Statistics confidence is low: fewer than 25 source files reach 10 revisions in the window.

Regenerate with `npx --yes @dogfood-lab/atlas map`.

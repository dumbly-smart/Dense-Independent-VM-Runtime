# Nested KVM divergence sweep (2026-12-24)

## Scope

This is a nested-only pilot inside a disposable 3 GiB Alpine VM. It is not a native-host KSM measurement and does not complete native KSM milestones. All runs used the same temporary DenseVM binary (SHA-256 `925ee9242f81acc464bb4dcd7bb70cf05b5113d1c8ddf61a00b2e0289a8e83ce`), built from the recorded one-line machine pin change to `pc-q35-11.0`; inner QEMU was 11.0.5, kernel 6.18.68-1-lts, two 256 MiB clones, and a 32 MiB (8,192-page) divergence region. The 0% pair from the earlier run was reused after confirming its binary hash, inner QEMU version, count, RAM, divergence scope, KSM states, and isolation checks.

Guest KSM tuning remained `pages_to_scan=100`, `sleep_millisecs=20`. Every accepted pair began and ended at guest KSM `run=0`; the control arm reported `run=0`, the KSM arm `run=1`, and the runner recorded restoration. Host KSM remained run=0 before and after each pair. Every outer VM exited successfully.

## Paired measurements

| Divergence | Pages | Control clone PSS KiB (before→after) | KSM clone PSS KiB (before→after) | KSM pages_shared / pages_sharing delta | KSM ksmd ticks | Elapsed s |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0% | 0 | 116383→116451 | 111944→112028 | 334 / 53 | 5 | reused; not re-timed |
| 5% | 410 | 114681→116397 | 112895→114595 | 337 / 52 | 4 | 34.561 |
| 10% | 819 | 116116→119468 | 112822→116166 | 338 / 52 | 6 | 34.848 |
| 25% | 2048 | 118819→126995 | 110689→118965 | 336 / 52 | 6 | 36.659 |
| 50% | 4096 | 119605→136069 | 112533→129007 | 332 / 53 | 4 | 34.79 |
| 100% | 8192 | 119387→152287 | 112362→145154 | 334 / 52 | 6 | 37.033 |

At 5% divergence, the instrumented run recorded available filesystem space and free inode counts around each arm:

| Point | Available bytes | Available inodes |
| --- | ---: | ---: |
| before-control | 1155280896 | 127123 |
| after-control | 909041664 | 127094 |
| before-ksm | 909037568 | 127093 |
| after-ksm | 664895488 | 127064 |

The JSON index records full clone PSS, RAM-mapping PSS, all KSM counter deltas, elapsed time, and artifact paths. `pages_shared` and `pages_sharing` are guest-kernel-global. Cross-arm PSS is noisy and does not directly attribute savings to KSM.

## Validation and failed attempts

Every indexed pair passed checks for requested percentage/page count, clone count, QEMU and binary identity, KSM arm state, guest KSM restoration/tuning, host KSM remaining disabled, and raw RAM/disk isolation. The repository summarizer was rerun on each pair’s exported raw results; its output matches the exported `comparison.json` after excluding only guest-local source paths. SHA-256 manifests cover each accepted attempt.

Recheck the committed export from the repository root with:

```sh
python3 experiments/ksm/verify_nested_sweep.py \
  results/2026-12-24/nested-ksm/divergence-sweep
```

The verifier is read-only. It checks the accepted index against raw page
counts and scope, KSM state and isolation flags, archive member and file
hashes, and recomputed paired summaries. It reports the reused 0% baseline's
limited provenance explicitly and retains failed/non-primary attempts without
counting them as accepted. A nonzero exit indicates missing or inconsistent
evidence.

Attempt 001 was rejected: the guest image was stale, the runner returned 2, and the observed percentage was 0%. Attempt 004 ran out of space in the guest root filesystem while writing the 5% pair/archive. Attempt 005 passed from a clean disk but lacked per-arm free-space/inode samples, so it is retained as a non-primary run. Instrumented attempt 008 passed and is the indexed 5% result.

## Limits

- All counters and PSS values are from the nested Alpine guest kernel. Host KSM was never written and stayed disabled.
- This two-clone synthetic probe does not estimate native host physical savings or establish production-scale density.
- Sequential PSS and global KSM measurements do not prove a causal saving from KSM.
- The machine pin change was made only in the temporary pilot build; repository runtime code is unchanged.

See `index.json` for exact data and paths.

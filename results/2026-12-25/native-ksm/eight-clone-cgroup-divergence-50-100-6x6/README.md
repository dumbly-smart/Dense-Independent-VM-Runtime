# Native host KSM divergence retry: 50% and 100%

The retry began and ended with host KSM disabled (`run=0`); the original host
setting was restored. It used eight clones and alternated control-first and
KSM-first order. All six pairs at 50% completed. Five of six pairs at 100%
completed; trial 06 stopped during the control arm's preflight because
`MemAvailable` was 2,323,384 KiB, below the 2,621,440 KiB required for eight
clones. Its KSM-first arm had already run, but the control arm did not produce a
paired result, so it is excluded from the 100% statistics. The runner log and
status JSON retain this diagnostic.

The 50% point's control-minus-KSM baseline-to-clone cgroup `anon` difference
had a median of 24,031,232 B (range 10,825,728–49,250,304 B) across six pairs.
Its median clone RAM-mapping PSS reduction was 9,073 KiB. The five completed
100% pairs had a median `anon` difference of 38,760,448 B (range
20,238,336–46,329,856 B) and median RAM-mapping PSS reduction of 8,512 KiB.
These are one-host synthetic measurements; cgroup and process scope do not
establish complete whole-host savings. See the [combined sweep report](../eight-clone-cgroup-divergence-6x6/README.md).

To collect a fresh complete six-pair 100% point, wait until at least 2.5 GiB
`MemAvailable`, then run from the repository root with KSM initially disabled:

```sh
experiments/cgroup/run-ksm-divergence-sweep.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-100-retry-6x6 \
  --percentages 100 --runs-per-point 6 --count 8 --sudo-ksm --alternate-order
```


A fresh six-pair 100% replication subsequently completed with host KSM restored; its data is saved separately in [`the final 100% retry`](../eight-clone-cgroup-divergence-100-retry-6x6/README.md) and used for the consolidated sweep. This earlier partial 100% attempt is retained as diagnostic evidence and is excluded from that summary.

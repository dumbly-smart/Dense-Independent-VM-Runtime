# Eight-clone KSM comparison with separate cgroup scopes per arm

Status: **complete**; three of three pairs completed. Host KSM started and
ended at `run=0`; restoration was verified. Each control and KSM probe used a
distinct temporary cgroup scope (six scopes total), and all were removed after
their probe. No cgroup OOM counters increased.

The workload used eight 256 MiB synthetic-initramfs clones, zero requested
divergence, QEMU 11.1.4, Linux 6.18.68-1-lts, and 4 KiB host pages. Raw cgroup
snapshots are in each arm's result JSON. Values below are medians across the
three pairs.

## Cgroup memory measurements

| Phase | Control `memory.current` | KSM `memory.current` | KSM minus control | Control `file` | KSM `file` | File-charge difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline ready | 1,853,714,432 B | 1,644,535,808 B | −209,178,624 B | 229,679,104 B | 14,528,512 B | −215,150,592 B |
| Clones before divergence | 715,165,696 B | 468,983,808 B | −246,181,888 B | 399,237,120 B | 181,977,088 B | −217,260,032 B |
| Clones after divergence | 715,096,064 B | 467,677,184 B | −247,418,880 B | 399,269,888 B | 181,997,568 B | −217,272,320 B |

At the clone-before-divergence snapshot, median `anon` was 300,687,360 B in
control and 273,100,800 B in KSM (−27,586,560 B). Median `kernel` was
12,595,200 B vs 12,423,168 B (−172,032 B); `sec_pagetables` was 1,671,168 B
in both arms. This is not a causal comparison of KSM's whole-host cost. The
KSM arm's `memory.current` was lower, but the `file` charge alone differed by
217 MB. Separate cgroups prevent one cgroup's counters from accumulating
across arms, but do not make page-cache residency or charge ownership equal.
The control always ran first, and cache state can carry across cgroup
lifetime boundaries.

## Process-level measurements

The KSM arm had lower measured clone PSS in all three pairs. Median summed
clone PSS was 26,520 KiB lower (26,495–29,165), and median clone RAM-mapping
PSS was 7,928 KiB lower (7,648–10,137). Clone processes reported median 3,302
summed `ksm_merging_pages` (3,145–3,447) and 10,384 KiB KSM in RAM mappings
(9,584–10,752). These measurements confirm KSM activity in the clone arm but
do not resolve the cgroup file-cache difference or prove general whole-host
memory savings.

The arm-specific cgroup experiment improved accounting scope isolation, but
its result remains inconclusive for net memory benefit. A stronger comparison
would need balanced arm order and cache conditions that can be observed or
controlled without globally dropping host caches.

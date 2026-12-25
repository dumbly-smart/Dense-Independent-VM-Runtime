# Eight-clone KSM cgroup divergence sweep

Status: **incomplete at 100%**. Six balanced-order pairs completed at each of
0%, 5%, 10%, 25%, and 50% divergence. Five pairs completed at 100%; the sixth
pair stopped at the memory preflight. The initial 50% attempt failed before
this retry and is retained in the original raw sweep. The retry completed all
six 50% pairs. KSM started and ended disabled (`run=0`), and restoration was
verified in both runs.

This sweep compares template COW alone (control) with template COW plus host
KSM. Positive values below are control-minus-KSM differences: positive cgroup
`anon` means the control cgroup accumulated more charged anonymous memory from
the conventional-baseline snapshot to the clone snapshot. RAM-mapping PSS is
QEMU-process memory only. KSM counters are host-global. These measurements do
not include every host allocation and are not a complete net-savings estimate.

| Requested divergence | Completed pairs | Median cgroup `anon` difference | Observed range | Median `memory.current` difference | Median RAM-mapping PSS reduction |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0% | 6 | +28,510,208 B | +18,178,048 to +55,771,136 B | +25,853,952 B | 8,206 KiB |
| 5% | 6 | +35,248,128 B | +17,420,288 to +40,329,216 B | +38,574,080 B | 8,546.5 KiB |
| 10% | 6 | +29,677,568 B | +19,021,824 to +37,543,936 B | +27,983,872 B | 7,956 KiB |
| 25% | 6 | +30,623,744 B | +17,649,664 to +42,319,872 B | +28,739,584 B | 8,234 KiB |
| 50% | 6 | +24,031,232 B | +10,825,728 to +49,250,304 B | +24,643,584 B | 9,073 KiB |
| 100% | 5* | +38,760,448 B | +20,238,336 to +46,329,856 B | +40,574,976 B | 8,512 KiB |

`100%*` summarizes five completed pairs; it is not a six-pair point. The sixth
100% pair stopped because only 2,323,384 KiB `MemAvailable` remained while the
probe required at least 2,621,440 KiB for eight clones. No sixth paired result
was produced. KSM was restored to `run=0` after the failure. The retry evidence
and its runner logs are in [`the 50/100 retry`](../eight-clone-cgroup-divergence-50-100-6x6/README.md).

The median `anon`, `memory.current`, and RAM-mapping PSS differences do not
change monotonically with requested divergence. The ranges overlap broadly.
This one-host synthetic workload therefore does not establish that KSM savings
increase or decrease predictably with divergence. It does show positive median
control-minus-KSM charged-anon differences at every measured point, including
the five-pair partial 100% point. That scoped observation is not a guarantee of
whole-host memory savings or behavior on other workloads.

[`divergence.svg`](divergence.svg) and [`divergence.csv`](divergence.csv) show
all six requested levels. The plotted 100% point is explicitly partial. The
consolidated plotting input is [`consolidated-sweep.json`](consolidated-sweep.json);
it references the two raw sweep manifests rather than replacing them.

## Reproduction

The first run and the 50/100 retry are preserved separately under this
 directory. To obtain a fresh complete six-pair 100% point, run the following
when the host has at least 2.5 GiB `MemAvailable` and KSM is disabled:

```sh
experiments/cgroup/run-ksm-divergence-sweep.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-100-retry-6x6 \
  --percentages 100 --runs-per-point 6 --count 8 --sudo-ksm --alternate-order
```

The retry must use a new output directory. Its six pairs would be a fresh
replication, not a continuation of the existing five; report them separately or
combine only with explicit provenance. The saved partial result must not be
silently relabeled complete.

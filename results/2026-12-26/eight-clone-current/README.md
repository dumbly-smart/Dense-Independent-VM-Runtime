# Current-build eight-clone COW divergence probes

Two current `densevm probe` runs completed with eight 256 MiB KVM clones on
QEMU 11.1.4 / Linux 6.18.68-1-lts. KSM remained off (`mem-merge=off`) and
guest OOM was intentionally skipped. The raw results are
[`zero divergence`](eight-clones-zero-divergence.json) and
[`100% test-region divergence`](eight-clones-100-percent-divergence.json).

The two-phase result reported:

| Measure | Conventional baseline | Eight template clones before divergence |
| --- | ---: | ---: |
| Time until all VMs ready/resumed | 12,280 ms | 2,613 ms |
| Aggregate QEMU process PSS | 1,605,231 KiB | 319,633 KiB |
| Aggregate QEMU RSS | 1,795,588 KiB | 678,960 KiB |
| Aggregate shared bytes in clone RAM mappings | — | 209,560 KiB |
| Aggregate private-dirty bytes in clone RAM mappings | — | 19,696 KiB |

After the zero-percent requested divergence phase, clone PSS was 319,757 KiB
and aggregate template-mapping private-dirty was 19,768 KiB. The small change
is workload/background activity, not a controlled guest write. The common RAM
file was 256 MiB resident. The base disk allocated 200,704 bytes and overlays
allocated 69,701,632 bytes in total; this includes probe guest activity and
does not represent empty newly created overlay size.

The zero-percent result verified RAM isolation, full 64 MiB test-region disk isolation,
template immutability, backing chains, unique clone identity, and unique
VMGenID. Guest OOM was skipped. This is one synthetic-guest sample. PSS/RSS
describe QEMU processes and omit complete host/kernel/KVM accounting; no
cgroup scope was used. The approximately 5.0x process-PSS difference is not a
whole-host density claim or a statistical result.

## 100% of the probe region

Each point requested a write to only clone A's portion of a 32 MiB test
region. The table shows the measured aggregate PSS change and template-RAM
mapping divergence. There is one sample per point and no confidence interval.

| Requested divergence | Bytes written | Aggregate clone PSS change (KiB) | A `Private_Dirty` change (KiB) | Largest sibling change (KiB) |
| ---: | ---: | ---: | ---: | ---: |
| 0% | 0 | 124 | 20 | 28 |
| 5% | 1,679,360 | 1,826 | 1,668 | 32 |
| 10% | 3,354,624 | 3,442 | 3,316 | 48 |
| 25% | 8,388,608 | 8,283 | 8,236 | 28 |
| 50% | 16,777,216 | 16,617 | 16,448 | 28 |
| 100% | 33,554,432 | 33,058 | 32,856 | 40 |

At 100%, clone A gained 32,856 KiB private-dirty while each sibling changed
by at most 40 KiB. Aggregate clone PSS rose 33,058 KiB. The zero-percent
point has a small 124 KiB PSS increase from background/workload activity.
These measurements show the expected COW cost in the target mapping, but
remain synthetic process-level samples.

The plotted values and source table are [`divergence-curve.svg`](divergence-curve.svg)
and [`divergence-curve.csv`](divergence-curve.csv). Regenerate them with:

```sh
python3 experiments/live-kvm/plot_divergence.py \
  results/2026-12-26/eight-clone-current \
  --out results/2026-12-26/eight-clone-current/divergence-curve.svg
```

## Two-repeat sweep

To check whether the one-shot curve was stable, the same six points were run
twice each, sequentially, with fresh conventional baselines. Every run used
eight 256 MiB clones, dirtied only clone A's requested fraction of the 32 MiB
test region, kept KSM off, and passed the RAM/disk/identity/sibling checks.
Guest OOM was skipped. The compact summaries and logs are under
[`repeats/`](repeats/).

| A-only requested divergence | Clone PSS change, median (min–max) KiB | A `Private_Dirty` change, median (min–max) KiB |
| ---: | ---: | ---: |
| 0% | 148 (139–157) | 88 (88–88) |
| 5% | 1,792 (1,779–1,805) | 1,754 (1,740–1,768) |
| 10% | 3,416.5 (3,408–3,425) | 3,366 (3,360–3,372) |
| 25% | 8,364 (8,363–8,365) | 8,300 (8,288–8,312) |
| 50% | 16,564 (16,543–16,585) | 16,510 (16,504–16,516) |
| 100% | 32,971.5 (32,949–32,994) | 32,916 (32,916–32,916) |

These are ranges across only two sequential samples, not confidence intervals.
At the 100% point the measured `Private_Dirty` increase is close to the
requested 32 MiB write; aggregate QEMU process PSS also rises by about 32.2
MiB. This characterizes the tested RAM region and QEMU process accounting, not
whole-host memory savings. Kernel/KVM allocations and cgroup totals were not
included in these two-repeat measurements. The fresh baseline medians vary
between points, so they should not be interpreted as a controlled baseline
trend.

Run the same six points again from the repository root by choosing a
quota-free `OUT_ROOT` that does not already exist. Each point creates a fresh
output directory and runs two probes in sequence:

```sh
OUT_ROOT=/path/on/a/quota-free/filesystem/densevm-eight-cow-repeats
for percent in 0 5 10 25 50 100; do
  python3 experiments/configurable_ram/repeat.py \
    --count 8 --ram-mib 256 --repeats 2 \
    --divergence-percent "$percent" \
    --skip-guest-oom --discard-run-artifacts \
    --out "$OUT_ROOT/percent-$(printf '%03d' "$percent")"
done
```

The runner writes each point's `summary.json`, per-run result JSON, and logs
under its output directory. The checked-in `repeats/` tree is those compact
artifacts copied into this result bundle after the temporary VM images were
removed.

The repeated-range plot and machine-readable source table are
[`divergence-curve-repeated.svg`](divergence-curve-repeated.svg) and
[`divergence-curve-repeated.csv`](divergence-curve-repeated.csv). Regenerate:

```sh
python3 experiments/live-kvm/plot_divergence.py \
  results/2026-12-26/eight-clone-current \
  --repeats results/2026-12-26/eight-clone-current/repeats \
  --out results/2026-12-26/eight-clone-current/divergence-curve-repeated.svg
```

Reproduce from the repository root:

```sh
target/debug/densevm probe --count 8 --skip-guest-oom \
  --divergence-percent 0 --out /home/xtrmn8/densevm-eight-clones-current

target/debug/densevm probe --count 8 --skip-guest-oom \
  --divergence-percent 100 --out /home/xtrmn8/densevm-eight-clones-100-current
```

The temporary VM directory was removed after copying its JSON into this
repository to release host storage quota. The command creates a fresh output
directory; choose a short path on a filesystem with sufficient free space.

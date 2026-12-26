# Repeated current-host VM density samples

This experiment compared ordinary QEMU/KVM baseline guests with DenseVM
template clones at 2, 4, 8, 16, and 32 guests. Each count ran twice, sequentially,
on one host using QEMU 11.1.4 and Linux 6.18.68-1-lts. Every guest had one
vCPU and 128 MiB configured RAM. KSM was off, the probe requested 0% RAM
divergence, and the guest OOM subexperiment was skipped.

| Guest count | Configured guest RAM | Baseline ready (median ms) | Clone resume (median ms) | Baseline PSS (median KiB) | Clone PSS before/after (median KiB) | Baseline / clone PSS | PSS reduction before divergence |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 256 MiB | 1,688 | 444 | 344,267.5 | 112,223 / 112,291 | 3.07× | 67.4% |
| 4 | 512 MiB | 3,350.5 | 1,085 | 672,643 | 182,837.5 / 182,935 | 3.68× | 72.8% |
| 8 | 1,024 MiB | 7,450.5 | 2,215 | 1,326,296 | 321,551.5 / 321,703.5 | 4.12× | 75.8% |
| 16 | 2,048 MiB | 14,213 | 4,197 | 2,634,259 | 602,619.5 / 602,771 | 4.37× | 77.1% |
| 32 | 4,096 MiB | 28,106.5 | 8,732 | 5,252,225.5 | 1,161,081.5 / 1,161,339 | 4.52× | 77.9% |

The PSS ratio divides aggregate conventional QEMU-process PSS by aggregate
clone QEMU-process PSS before intentional RAM divergence. It excludes KVM and
host-kernel memory and must not be read as a whole-host density gain. The
two-sample min/max ranges are in each `count-NNN/summary.json`; these are
sequential observations, not confidence intervals. The small `Private_Dirty`
delta after the 0% RAM phase ranged from 8 to 110 KiB across the medians and
reflects activity outside the requested divergence write.

`baseline ready` measures ordinary guest boot/readiness. `clone resume` starts
from an already prepared frozen template, so it excludes the cost of booting
and freezing that template. These timings are not a first-use comparison.

## Disk measurement limit

The probe verifies disk isolation by writing a complete 64 MiB guest test
region in a clone. Consequently the measured aggregate clone overlay
allocation was 67,710,976 to 77,664,256 bytes, while ordinary baseline disk
allocation was 401,408 to 6,422,528 bytes. The baseline did not perform an
equivalent disk mutation. These values include the probe's deliberate write
and cannot establish disk savings or the empty-overlay startup footprint.

## Reproduction

Choose a short output path on a quota-free filesystem. The QEMU Unix socket
path limit is 107 bytes; a deeply nested path inside this repository exceeded
that limit and the preflight refused before launching QEMU. That failed
preflight is retained in [`failures/long-qmp-socket-path/repeat-01.log`](failures/long-qmp-socket-path/repeat-01.log).

```sh
OUT_ROOT=/path/on/a/quota-free/filesystem/dvmdensity
for count in 2 4 8 16 32; do
  python3 experiments/configurable_ram/repeat.py \
    --count "$count" --vcpus 1 --ram-mib 128 --repeats 2 \
    --divergence-percent 0 --skip-guest-oom --discard-run-artifacts \
    --out "$OUT_ROOT/count-$(printf '%03d' "$count")"
done

python3 experiments/configurable_ram/summarize_density.py \
  "$OUT_ROOT" --out "$OUT_ROOT/density-summary.csv"
```

The checked-in CSV is [`density-summary.csv`](density-summary.csv). Raw
per-run result JSON and logs are retained under each count directory. Large
temporary VM artifacts were discarded by the repeat runner.

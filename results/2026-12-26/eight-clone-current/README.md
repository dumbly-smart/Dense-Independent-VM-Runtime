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

The matching eight-clone run requested 100% divergence for the 32 MiB test
region in clone A only. Before its write, aggregate clone PSS was 320,527 KiB
and aggregate template-mapping `Private_Dirty` was 19,588 KiB. After the
write, those values were 353,585 KiB and 52,524 KiB. Clone A's mapping gained
32,856 KiB private-dirty; each of the seven siblings changed by at most 48
KiB. Aggregate clone PSS rose 33,058 KiB. The baseline in this sequential run
was 1,615,848 KiB aggregate PSS. This directly records the expected COW cost
in the target mapping, while remaining one synthetic process-level sample.
See [`eight-clones-100-percent-divergence.json`](eight-clones-100-percent-divergence.json).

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

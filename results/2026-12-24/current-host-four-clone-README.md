# Current-host four-clone KVM sample

One current-build `densevm probe --count 4 --skip-guest-oom` completed on
QEMU 11.1.4 and Linux 6.18.68-1-lts. It used four one-vCPU, 256 MiB clones;
the host had 5,107,204 KiB available at preflight and DenseVM required
2,097,152 KiB. Host KSM was `run=0`.

The four ordinary baseline processes summed to 817,482 KiB PSS. The four
template clones summed to 180,563 KiB process PSS before the default 32 MiB
test-region divergence and 213,527 KiB after it. The template RAM mappings'
PSS was 36,311 KiB before and 69,236 KiB after; `Private_Dirty` was 10,160 KiB
before and 43,084 KiB after. All guest RAM/disk isolation, backing, identity,
and clone-survival checks passed. The base image allocated 200,704 bytes and
the four overlays together allocated 68,370,432 bytes.

Each QEMU reported `/proc/PID/ksm_stat`, but all KSM merging and process-profit
counters were zero because KSM was disabled. This is current-host COW evidence,
not a positive KSM result. Guest OOM was skipped. Process PSS excludes kernel
and KVM allocations, so these figures are not whole-host memory totals.

The raw probe directory was temporary and removed after extracting the compact
machine-readable record in [`current-host-four-clone.json`](current-host-four-clone.json).

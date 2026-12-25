# Current-build guest kernel crash isolation

The ignored `guest_kernel_crash_does_not_kill_sibling_clones` integration
test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26. It ran three
template clones, intentionally crashed one guest kernel, and verified the
crash was observed inside that guest while its QEMU process stayed alive and
the other clones survived. The raw JSON is
[`guest-kernel-crash-isolation.json`](guest-kernel-crash-isolation.json).

This demonstrates guest-kernel crash isolation for the tested synthetic
guest and QEMU process configuration. It does not prove isolation for every
device or host failure. All three clones resumed in 801 ms in this run.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  guest_kernel_crash_does_not_kill_sibling_clones -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.

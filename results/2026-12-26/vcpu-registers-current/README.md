# Current-build two-vCPU register snapshots

The ignored `clones_report_independent_vcpu_register_snapshots` integration
test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26. It resumed two
two-vCPU template clones and captured QMP general-purpose and control-register
snapshots for both vCPU indexes. The raw JSON is
[`two-vcpu-register-snapshots.json`](two-vcpu-register-snapshots.json).

The saved QMP snapshots contain 32 general-purpose register values per clone
across CPU 0 and CPU 1, plus CR0, CR2, CR3, CR4, and EFER for each CPU. The
guest's workload GS-base markers were distinct between clones. The run took
10,446 ms for both clones to resume.

This confirms the capture path sees both vCPU indexes and that each QEMU
process has its own live architectural snapshot. These values were sampled
while the guest workload was running; they are not expected to match between
clones. The result does not independently mutate every register or MSR, and
does not prove full architectural-state equivalence or pending-interrupt
isolation. It adds no evidence for unmeasured device state. The evidence is
one synthetic-guest run with no cgroup measurement.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  clones_report_independent_vcpu_register_snapshots -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.

# Current-build IA32_TSC_AUX clone isolation

The ignored `guest_tsc_aux_writes_are_private_for_every_vcpu` integration
test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26. It wrote and
read MSR `IA32_TSC_AUX` (`0xc0000103`) on CPU 0 and CPU 1 in each of two
clones, checked that the sibling retained its value after each write, then
restored both originals. All four cross-clone write sequences verified; the
test reports both originals restored. The raw JSON is
[`two-vcpu-tsc-aux-isolation.json`](two-vcpu-tsc-aux-isolation.json).

This verifies one MSR on two vCPUs in the tested synthetic guest and host. It
does not generalize to other MSRs, APIC state, or pending interrupts. The two
clones resumed in 401 ms in this single run.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  guest_tsc_aux_writes_are_private_for_every_vcpu -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.

# Current-build QMP NMI isolation

The ignored `qmp_nmi_delivery_is_observed_only_by_the_target_clone`
integration test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26.
It injected one NMI through clone A's QMP endpoint and sampled each guest's
NMI counter. A changed from 0 to 1; B remained at 0. Both clones resumed in
391 ms. Raw output is
[`two-clone-nmi-isolation.json`](two-clone-nmi-isolation.json).

This verifies QMP NMI delivery remained within the targeted QEMU process for
the tested synthetic guest. It does not test queued maskable interrupts,
other virtual devices, or exact interrupt timing.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  qmp_nmi_delivery_is_observed_only_by_the_target_clone -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.

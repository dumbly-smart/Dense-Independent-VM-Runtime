# Current-build QMP keyboard interrupt isolation

The ignored `qmp_keyboard_interrupt_is_observed_only_by_the_target_clone`
integration test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26.
It sent an i8042 keyboard event through clone A's QMP endpoint and sampled
the guests' keyboard-related interrupt counters. While both clones were
running, A's count went from 9 to 10 and B stayed at 9. A send attempted while
A was QMP-paused did not increment either guest's count; after resume the
test proceeded with the running-send check. Raw data, including QMP and LAPIC
diagnostics, is in
[`two-clone-keyboard-isolation.json`](two-clone-keyboard-isolation.json).

This is a single synthetic-guest test of the QMP keyboard/i8042 path. The
paused-send sample found no LAPIC IRR/ISR pending indication; it does not
establish queued maskable-interrupt behavior, other device IRQ paths, or
precise timing.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  qmp_keyboard_interrupt_is_observed_only_by_the_target_clone -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.

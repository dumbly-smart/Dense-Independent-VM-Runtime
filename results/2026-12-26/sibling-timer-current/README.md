# Current-build running-sibling timer progress

The ignored `running_sibling_timerfd_continues_when_other_vm_is_paused`
integration test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26.
It paused clone A in three trials and clone B in three trials. In every
approximately 1.2-second interval, the unpaused sibling remained QMP-running,
responded `PONG`, and accumulated 120 or 121 expirations from its 10 ms
`CLOCK_MONOTONIC` timerfd. Every paused clone resumed successfully. Raw data
is in [`six-timer-sibling-trials.json`](six-timer-sibling-trials.json).

This establishes timerfd progress in the running sibling for this QEMU,
kernel, and synthetic workload. It does not establish exact APIC interrupt
timing, all guest timer types, or behavior during host scheduling stalls.
Both clones resumed in 954 ms in this single probe run.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  running_sibling_timerfd_continues_when_other_vm_is_paused -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.

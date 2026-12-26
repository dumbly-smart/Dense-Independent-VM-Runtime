# Current-build interrupted-probe cleanup

The ignored `interruption_reaps_owned_qemu_processes` integration test passed
on 2026-12-26. It launched `densevm probe`, waited until its first owned QEMU
endpoint existed, sent SIGTERM to the test-owned DenseVM supervisor, and
verified the supervisor exited unsuccessfully after reporting cleanup. The
test then scanned `/proc` and asserted no QEMU command line still referenced
the test output path. No matching process remained. The shell command and its
successful test output are recorded in the repository history for this
result; the test does not emit a probe `result.json` because it intentionally
interrupts the probe before completion.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  interruption_reaps_owned_qemu_processes -- --ignored --exact --nocapture
```

The temporary directory was removed after the test passed. This verifies
cleanup for the exercised SIGTERM path and owned process set; it does not
prove cleanup after SIGKILL, host crash, or every process-tree race.

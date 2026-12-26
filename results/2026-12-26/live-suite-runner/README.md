# Serial live KVM suite runner validation

The new `experiments/live-kvm/run-suite.sh` runner completed all 11 opt-in
KVM integration tests on QEMU 11.1.4 / Linux 6.18.68-1-lts. It ran one test
at a time, preserved each test's result JSON and log, and removed each newly
created temporary VM directory after its test passed. The interruption test
has no `result.json` by design; its log records its process cleanup check.

[`summary.json`](summary.json) reports 11/11 passed. The individual JSON
files and logs are alongside it. This suite is a single-host validation, and
each test page in the [`current KVM suite index`](../current-kvm-suite/README.md)
states its own scope.

Reproduce with a new output directory:

```sh
experiments/live-kvm/run-suite.sh \
  --out /tmp/densevm-live-suite-results \
  --tmp-root /home/xtrmn8
```

Choose an existing, writable, short temporary root on a filesystem without
caller quota. The runner does not change host KSM or require sudo. It retains
failed tests' temporary files for diagnosis.

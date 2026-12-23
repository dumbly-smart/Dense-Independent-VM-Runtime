# Paired KSM experiment

`experiments/ksm/run.sh` runs the same DenseVM probe twice: first with template
copy-on-write only, then with QEMU KSM eligibility enabled while Linux KSM is
temporarily active. The default experiment uses two clones, zero requested
divergence, and skips the guest OOM workload to keep the comparison bounded.
Both runs use the same clone count, guest, divergence percentage, and workload
options.

Build DenseVM and run the read-only preflight:

```sh
cargo build
experiments/ksm/run.sh --check-only
```

The preflight reports whether `/sys/kernel/mm/ksm/run` is readable, initially
disabled (`0`), and writable by the current process. If it is not writable,
the explicit `--sudo-ksm` option uses `sudo` only for the KSM `run` switch;
DenseVM and its QEMU children remain under the invoking user. The script asks
for sudo credentials before beginning the control run, then uses noninteractive
`sudo tee` to enable KSM for the second probe and restore the original value.
Without that option, the process itself must be allowed to write the control.
The read-only `--check-only` command does not authenticate sudo; its `ready`
status means the requested write mode and prerequisites are available, not
that sudo credentials have been verified. The actual run verifies credentials
before starting either probe.

When using sudo for only the sysfs writes, run:

```sh
experiments/ksm/run.sh \
  --out /path/to/new-output-directory \
  --count 2 \
  --divergence-percent 0 \
  --sudo-ksm
```

If the current user already has write access, omit `--sudo-ksm`. The regular
invocation is:

```sh
experiments/ksm/run.sh \
  --out /path/to/new-output-directory \
  --count 2 \
  --divergence-percent 0
```

Pass `--guest DIR` to compare using a prepared guest. Guest OOM testing is
skipped by default; `--include-guest-oom` opts into that workload. The harness
refuses to start when KSM is already enabled or the output directory exists.
It checks the `run` value between phases and after the KSM probe. In direct
mode, DenseVM's `KsmGuard` enables KSM and restores it. In `--sudo-ksm` mode,
the harness toggles only the `run` control while DenseVM observes the already
enabled state; an exit trap attempts to restore the original `0` after errors,
INT, TERM, or HUP. It forwards those signals to an active DenseVM probe before
restoring KSM. `run-status.json` records the final observed value and whether it
matches the initial state. Sudo credentials are refreshed before restoration
if their timestamp expired. If another host actor changes KSM to a different
state during the run (such as `run=2` for unmerging), cleanup refuses to
overwrite an observed mismatch and records it. The restore check follows sudo
authentication to catch changes during a password prompt. The sysfs interface
does not provide an atomic compare-and-swap, so coordinate with administrators
to avoid concurrent KSM changes during the final check/write. SIGKILL, power
loss, or a sudo policy that prevents the final write can bypass or defeat
cleanup; inspect the recorded status and host setting after any interrupted
run.

The output directory contains:

* `preflight.json`: host permissions, initial KSM state, and run configuration.
  `ksm_write_mode` records whether the harness uses direct writes or the
  explicitly requested sudo-only control path.
* `template-cow/result.json`: control probe.
* `template-cow-plus-ksm/result.json`: KSM-enabled probe.
* `comparison.json`: paired clone PSS, RAM-mapping PSS, KSM counter deltas, and
  `ksmd` CPU ticks.
* `run-status.json`: completion/failure stage and KSM restoration check.

The summary rejects pairs with different clone counts, guest RAM sizes,
divergence sizes or scopes, guest image provenance, QEMU/kernel versions, or
host page-size/KVM configuration. It also verifies that the control result
observed KSM `run=0` and the KSM result observed `run=1`; canonical numeric
strings from sysfs are normalized to integers. Missing measurements stay
`null`.
KSM counters and `ksmd` CPU ticks are host-global; other processes can affect
them. The PSS values are summed QEMU process measurements and do not include
all kernel/KVM allocations. A positive `pages_shared` delta alone does not
prove those pages came from DenseVM.

The reference host cannot perform the positive run: KSM is disabled and its
`run` control is not writable by the current user; noninteractive sudo is also
unavailable. The refusal is saved in
`results/2026-10-24/ksm-comparison-blocked/`; a fresh permission check is saved
at `results/2026-11-14/ksm-permission-check.json`. No host setting was changed.

A bounded nested-KVM pilot did run the paired experiment inside a disposable
Alpine guest. It observed positive guest-kernel KSM counter deltas and restored
the guest KSM switch. The outer host KSM switch stayed at `0`; those measurements
do not establish native-host sharing or density. Full method, raw results, and
the temporary QEMU 11.0.5 machine-pin diff are recorded in
[`nested-KVM pilot`](../results/2026-12-24/nested-ksm/README.md).
The follow-up nested sweep exercised 0%, 5%, 10%, 25%, 50%, and 100% writes to
one clone's 32 MiB RAM test region. It preserved a stale-image rejection and a
disk-full failure, while indexing clean runs for all six points. It remained
nested-only; PSS was noisy and did not establish native-host savings. See the
[`nested divergence sweep`](../results/2026-12-24/nested-ksm/divergence-sweep/README.md)
for run details, checksums, and limitations.

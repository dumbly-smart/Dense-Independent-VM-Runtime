# Running sibling timerfd progress during peer pause

## Result

On QEMU 11.1.4 / Linux 6.18.68-1-lts, the opt-in probe ran two 256 MiB KVM
clones and paused each clone in turn three times. Each pause lasted about 1.21
seconds. While its sibling was QMP-paused, the running VM returned `PONG` and
its 10 ms `CLOCK_MONOTONIC` timerfd accumulated 120–121 expirations. All six
paused VMs resumed and reported QMP `running` afterward.

This verifies that the tested timerfd and serial paths in a running sibling
continued while the other QEMU was paused. It does not measure exact APIC
interrupt delivery, all guest clocks/timers, or behavior under host scheduling
stalls. It is one synthetic guest configuration on one host and QEMU/kernel
pair.

## Reproduction

The synthetic initramfs embeds network modules from the running host kernel.
Use a kernel image whose version matches their vermagic. On the measured host,
all embedded modules declared `6.18.68-1-lts`, matching
`/boot/vmlinuz-linux-lts`.

```sh
cargo run -- probe \
  --out /tmp/densevm-sibling-timer \
  --skip-guest-oom \
  --divergence-percent 0 \
  --sibling-timer-isolation \
  --kernel /path/to/matching-vmlinuz
```

The command requires exactly two clones. It performs three 1.2-second trials
for each pause direction and fails the probe if the running sibling does not
respond, accumulate timerfd expirations, or report QMP `running`, or if the
paused guest cannot be resumed. `--kernel` applies only to the synthetic
guest; prepared guest directories continue using their recorded kernel.

## Attempts and host state

Attempt 001 used the default `/boot/vmlinuz-linux` image (version
`7.3.8-arch1-1`) with modules from `6.18.68-1-lts`. The guest failed before
`READY`; no timer trial was counted. The failure and mismatch evidence are
preserved in `attempt-001/failure.json`.

The successful retry used `/boot/vmlinuz-linux-lts`. Host KSM remained at
`run=0` and was never written. Post-run process inspection found no remaining
QEMU processes. Stale QMP socket files were checked for listeners before
removal and then removed.

Raw probe output: [`run-001.json`](run-001.json). Host/kernel and cleanup
provenance: [`provenance.json`](provenance.json). Failed first attempt:
[`attempt-001/failure.json`](attempt-001/failure.json).

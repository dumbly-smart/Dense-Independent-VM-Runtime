# 33-clone density attempt at 64 MiB

This attempt tests whether the live probe can move beyond the previously
measured 32-clone point. The command was:

```sh
target/debug/densevm probe --count 33 --ram-mib 64 --skip-guest-oom \
  --out results/2027-01-01/density-33-64
```

The probe's physical-memory preflight passed. Host `MemAvailable` was about
5.7 GiB before launch, with no swap configured. The first baseline VM did not
report `READY`; the probe returned `serial timeout waiting for READY` after
about 55 seconds and cleaned up QEMU. No baseline or clone measurements were
produced. The retained directory contains the generated synthetic initramfs,
disk images, and empty QEMU log from this failed attempt.

This does not extend the measured density result. The run also shows that the
64 MiB guest setting, while accepted by the RAM-size validator, is not a usable
configuration for this boot path on this host. A 33-clone run at 128 MiB needs
about 6.0 GiB under the current conservative preflight, above the host's
available physical RAM during this attempt. Swap is not counted by that
preflight.

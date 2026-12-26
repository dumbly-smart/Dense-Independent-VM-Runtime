# Debian 13 probe run 2 (flag)

## Command

    target/debug/densevm probe --guest $HOME/dv-scratch/debian-2 --count 2 --ram-mib 256 --vcpus 1 --skip-guest-oom --dhcp-identity --out $HOME/dv-scratch/fl-2

Run sequentially by a background driver with `timeout 900` per run. No other qemu-system process was running at launch.

## Exit code

Not captured. The driver script failed to write its status file (a variable was unset inside the script), so the probe's exit code was lost. Evidence available: result.json was written, the probe's stderr file was empty, and the final stdout line was:

    /home/xtrmn8/dv-scratch/fl-2/result.json

The exit code of this run has not been observed directly. Re-running with a fixed driver would be needed to record it.

## Host

- Kernel: 6.18.68-1-lts (`uname -r`)
- QEMU: QEMU emulator version 11.1.4

## Guest image

`$HOME/dv-scratch/debian-2`, rebuilt with the fixed agent from the Debian 13 archive (SHA-512 verified), by `examples/debian/prepare.sh`, metadata `identity_validation: false` (declared by the image, reason: dhcpcd fallback not verified in a booted guest).

## Files

- `result.json`: copy of `$HOME/dv-scratch/fl-2/result.json`, unmodified.
- `probe-stdout.log`: copy of the probe's stdout, unmodified.

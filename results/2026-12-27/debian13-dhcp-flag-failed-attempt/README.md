# Failed attempt: Debian 13 probe with --dhcp-identity (record of a failure)

This directory records a failed probe. It is kept as evidence and is not a passing result.

## Command

The saved stdout does not contain the command line, and no argv was recorded
in the run directory (it has no result.json). The invocation below is
reconstructed from the output paths in the saved stdout
(`/home/xtrmn8/dv-scratch/deb-run-2/...`, `--count 2`), the guest image path
recorded by `debian-prepare.log`, and the attempt's name. Treat the flags as
reconstructed, not verified:

    target/debug/densevm probe --guest $HOME/dv-scratch/debian --count 2 --ram-mib 256 --vcpus 1 --skip-guest-oom --dhcp-identity --out $HOME/dv-scratch/deb-run-2

## Outcome

- Exit code: 1
- Final error line: `densevm probe failed: serial timeout waiting for PROCESS-COUNT 1`
- Final line of stdout: `EXIT=1`

## Image

The guest image was `$HOME/dv-scratch/debian`, built at 02:00:09 +0530 by
`examples/debian/prepare.sh`. It predates the agent fix commit de81af3
(committed 02:12:22 +0530). The attempt therefore ran the agent built before the
fix.

## Host

- Kernel: 6.18.68-1-lts (`uname -r`)
- QEMU: QEMU emulator version 11.1.4 (`qemu-system-x86_64 --version`)

## Files

- `probe-stdout.log`: copy of `$HOME/dv-scratch/deb-run-2.stdout`, unmodified.

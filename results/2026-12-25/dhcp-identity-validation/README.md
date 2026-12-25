# Alpine DHCP identity validation attempt

The corrected Alpine fixture was built with a guest kernel whose embedded
release is `6.18.68-1-lts`, matching the host kernel modules copied into the
fixture. Its package tool is pinned to `apk-tools-static` `3.0.15-r0`, and the
installed OpenSSH package is `10.3_p1-r2`.

The planned two-clone command was:

```sh
cargo run -- probe \
  --guest /tmp/densevm-alpine-identity-20261225-match \
  --count 2 --skip-guest-oom \
  --out /tmp/densevm-identity-run-20261225-match
```

DenseVM refused to start QEMU because `/proc/meminfo` reported 1,091,252 KiB
`MemAvailable`, below its 2,097,152 KiB minimum for two clones. This attempt
did not observe a guest boot, clone resume, DHCP packet, memory sharing, or
identity isolation. The gate result and fixture artifact hashes are in
[`resource-gate.json`](resource-gate.json). Re-run the command when the host
has at least 2 GiB `MemAvailable`; do not disable or bypass the guard to obtain
this result.

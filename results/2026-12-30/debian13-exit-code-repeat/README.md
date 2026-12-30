# Debian 13 probe repeat with recorded exit codes

## Command

Run from the repository root, at commit `c4cb22c`, with the binary built by `cargo build --locked` at that commit. The six runs were executed in sequence by this script (saved as `t1-block.sh` in the agent's scratchpad, not committed):

```bash
S=$HOME/dv-scratch/ec; mkdir "$S"
for n in 1 2 3; do for arm in flag control; do
  args=(probe --guest "$HOME/dv-scratch/debian-2" --count 2 --ram-mib 256 --vcpus 1 --skip-guest-oom)
  [ "$arm" = flag ] && args+=(--dhcp-identity)
  timeout 900 target/debug/densevm "${args[@]}" --out "$S/$arm-$n" >"$S/$arm-$n.stdout" 2>"$S/$arm-$n.stderr"
  echo "$?" >"$S/$arm-$n.exit"
done; done
for f in "$S"/*/result.json; do jq -c '[.dhcp_identity.status,.dhcp_identity.unique,.ssh_host_keys.unique,.identity_unique,.ram_isolation,.disk_isolation]' "$f"; done
```

The per-run outputs were copied here as `<arm>-<n>.result.json`, `.stdout`, `.stderr` and `.exit`, unmodified. The full run directories (qcow2 overlays and `memory.img`, about 3 GB each) stay in `~/dv-scratch/ec` and are not committed.

## Commit

- Binary and runtime source: `c4cb22c` (the working tree was clean when `cargo build --locked` ran).
- While the runs were in progress, three commits were added to `main` by this project's own follow-up work: `757a89a` (test file), `8529c7c` and `cff9f95` (CI workflow). They change only `.github/workflows/tests.yml` and `experiments/durability/test_write_drop_trials.py`. No Rust, crate or experiment runtime file changed, so the binary used here matches the runtime code at `cff9f95`.

## Exit codes

| Run | Arm | Exit |
|---|---|---|
| flag-1 | `--dhcp-identity` | 0 |
| control-1 | none | 0 |
| flag-2 | `--dhcp-identity` | 0 |
| control-2 | none | 0 |
| flag-3 | `--dhcp-identity` | 0 |
| control-3 | none | 0 |

## Host and image

- Kernel: `uname -r` = `6.18.68-1-lts`
- QEMU: `QEMU emulator version 11.1.4`
- Image: `~/dv-scratch/debian-2`, `disk_sha256` = `0d938dd09990bc712f117a56583b7bd9427a0e3ba9a01b2d7b619bbe865d7ceb`, checked with `sha256sum` against `metadata.json` before the runs.
- Agent: `agent_sha256` = `3ee0c11c8db5dd3fdc3d1fff9c8cc857106fa9f6ba8122c5a5726381ed055f42` (from `metadata.json`, not re-hashed on the disk image).
- Live preflight before the runs: no `qemu-system-x86` process, `/sys/kernel/mm/ksm/run` = 0, `MemAvailable` = 7092580 kB.

## Result

`jq` summary per run, `[dhcp_identity.status, dhcp_identity.unique, ssh_host_keys.unique, identity_unique, ram_isolation, disk_isolation]`:

- flag-1, flag-2, flag-3: `["VERIFIED",true,true,true,true,true]`
- control-1, control-2, control-3: `["UNKNOWN",null,true,true,true,true]`

Pass criteria, all met:
- All six `.exit` files contain 0.
- Flag runs show `VERIFIED,true`.
- Control runs show `UNKNOWN,null`.
- The other four fields are `true` in every run.

## Limits

- The runs use the Debian image built before the SSH and DHCP changes in later tasks. They repeat the probe on that image and record the exit codes the earlier runs lost. They do not test new code.
- The control arm does not request the DHCP identity, so `UNKNOWN,null` is the expected value there. It does not show anything about the identifier the guest sends.
- These results do not show which SSH host keys sshd offers, and they do not show the identifier sent by `densevm-dhcp.service` itself. The DHCP check exercises only the agent's own dhcpcd run.
- Runs used 256 MiB guest RAM, 1 vCPU and 2 clones on a desktop host with other processes running.
- No claim is made about the host-memory sampler, the write-drop durability trials or any other distribution.

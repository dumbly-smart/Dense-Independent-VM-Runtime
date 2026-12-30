# Debian 13 identity profile: three probes with DHCP and offered SSH host keys

Date: 2026-12-30. Commit under test: `a4ff00b85cec1f2b859c5be26ee4173fa68de89a`
(`feat: declare the identity profile in Debian images`), branch `main`, clean tree.

## Commands

Image build (exit 0; output in `~/dv-scratch/debian-3-prepare.log`):

```sh
DENSEVM_ALPINE_GUEST=$HOME/dv-scratch/alpine sh examples/debian/prepare.sh \
    $HOME/dvm-resources/debian-13-genericcloud-amd64-20261217-2695.tar.xz \
    fa99a94c20404b39599616709aecb30b5fdc44097d140d81f1d69073b9d17dbf5ecc7118fbf546c5e9237e5f0a1626cd96ef8a4efbb07757393e8b35d0f6197e \
    $HOME/dv-scratch/debian-3
```

Tarball check: `sha512sum` of the archive equals the pinned value above (full 128 characters).

Probes, run one after another, each with `timeout 900`:

```sh
for n in 1 2 3; do
  timeout 900 target/debug/densevm probe --guest "$HOME/dv-scratch/debian-3" \
      --count 2 --ram-mib 256 --vcpus 1 --skip-guest-oom --ssh-offered-keys \
      --out "$HOME/dv-scratch/ip/run-$n" \
      >"$HOME/dv-scratch/ip/run-$n.stdout" 2>"$HOME/dv-scratch/ip/run-$n.stderr"
  echo "$?" >"$HOME/dv-scratch/ip/run-$n.exit"
done
```

`--dhcp-identity` was not passed. The DHCP step ran by default because the image
declares the identity profile (`dhcp_identity.requested_by_flag: false`).

## Exit codes

| Run | Exit | stderr bytes |
|---|---|---|
| 1 | 0 | 0 |
| 2 | 0 | 0 |
| 3 | 0 | 0 |

## Environment

- Host kernel (`uname -r`): `6.18.68-1-lts`
- QEMU: `QEMU emulator version 11.1.4`
- KSM `run` at start of each probe: 0
- Host MemAvailable at start of probes: 6,314,620 kB to 6,504,176 kB
- Guest: 256 MiB RAM, 1 vCPU, two clones per probe, restricted user networking
- Image `debian-3`, from the pinned Debian 13.8 genericcloud image
  (source SHA-512 verified; size 228,467,204 bytes)

## Image checksums (from `guest-metadata.json`)

- `disk_sha256`: `4738c40afd26663985f323aa440eb45d0caca76ef5c42a1c3f8936af01f3f582`
  (recomputed on the qcow2 before the probes: matches)
- `agent_sha256`: `1057e0d6e5c3df392ff9c8349b02be075af831f94f579a5dbbb269b3f5a8a95d`
- `identity_validation`: `true`
- `boot_tested` (metadata field): `false`

## Result

All three runs passed every criterion:

| Criterion | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| Exit code 0 | yes | yes | yes |
| `identity_validation` true | yes | yes | yes |
| `identity_validation_verified` true | yes | yes | yes |
| `dhcp_identity.status` VERIFIED | yes | yes | yes |
| `ssh_host_keys.offered.status` VERIFIED | yes | yes | yes |
| Six distinct offered fingerprints across two clones | yes (6 of 6) | yes (6 of 6) | yes (6 of 6) |

The offered-key check compares each clone's keys reported by `ssh-keyscan` over
guest loopback with its key files; `matches_key_files` is true in all runs.

## Files

- `run-N.result.json`: unmodified `result.json` from probe run N
- `run-N.stdout`, `run-N.stderr`, `run-N.exit`: raw captured output and exit status
- `guest-metadata.json`: unmodified `metadata.json` written by `prepare.sh`
- `SHA256SUMS`: checksums of the files above

## Limits

- Three probes on one host, one image, one day. Not a sample of hosts or guest images.
- The DHCP check exercises the guest agent's own `dhcpcd` run and observes option 61
  with an AF_PACKET observation. It does not observe the identifier sent by `densevm-dhcp.service` itself.
- The offered-key check runs `ssh-keyscan` against `127.0.0.1` inside the guest. It shows
  what sshd offers locally; it does not test a host-to-guest network path.
- The probes booted this image, but `boot_tested` in the metadata is written by
  `prepare.sh` and still reads `false`. It was not changed.
- Restricted user networking only; no shared target LAN.
- Guest RAM 256 MiB and 1 vCPU. Other sizes are not covered.
- Large overlays, `memory.img` and `machine-state` stay under `~/dv-scratch` and are not
  in this directory.

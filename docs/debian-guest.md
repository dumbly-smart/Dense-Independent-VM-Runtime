# Debian 13 prepared guest

Status: the image builder and the host-side kind check exist. The guest has
not been booted, the DenseVM agent is not installed in it, and no identity or
isolation result exists for it. `probe --guest` cannot pass on it yet.

## Preparation

[`examples/debian/prepare.sh`](../examples/debian/prepare.sh) takes a local
copy of the
[pinned genericcloud archive](https://cloud.debian.org/images/cloud/trixie/20261217-2695/debian-13-genericcloud-amd64-20261217-2695.tar.xz)
and its SHA-512. It does not download anything.

```sh
DENSEVM_ALPINE_GUEST=/path/to/prepared-alpine-guest \
sh examples/debian/prepare.sh debian-13-genericcloud-amd64-20261217-2695.tar.xz \
  fa99a94c20404b39599616709aecb30b5fdc44097d140d81f1d69073b9d17dbf5ecc7118fbf546c5e9237e5f0a1626cd96ef8a4efbb07757393e8b35d0f6197e \
  /path/to/new-debian-guest
```

`DENSEVM_ALPINE_GUEST` names a directory made by `examples/alpine/prepare.sh`.
Its kernel and stage-1 initramfs are hash-checked and copied, because that
initramfs already mounts `/dev/vda` as ext4 and switches to `/sbin/init`.
Without the variable the disk is still built, but `probe` rejects the
directory because `kernel` and `initramfs.cpio` are missing.

No signature file was found next to the archive. Trust rests on HTTPS and the
pinned SHA-512, and `metadata.json` records that limit with every edit made.

## Agent behavior that depends on the guest

All of these are in `experiments/cow-memory/guest-init.rs`. None has run in a
Debian guest.

| Function | Alpine | Debian |
|---|---|---|
| `network_set` | `/bin/busybox ip` | `ip` from `iproute2` |
| `read_vmgenid_reseed_event_count` | `/bin/busybox dmesg` | `dmesg` from `util-linux` |
| `dhcp_identity_probe` | `/bin/busybox udhcpc` | No `udhcpc` in the image, so the reply is `ERROR`; see below. |
| `services` | `SERVICES init= syslogd= crond= getty=` | `SERVICES systemd= journald= networkd= getty=`, chosen when `/etc/debian_version` exists |

`guest_tool_argv` uses BusyBox whenever `/bin/busybox` exists. Otherwise it
looks for a standalone program in `/usr/sbin`, `/usr/bin`, `/sbin`, and
`/bin`, and returns an error if there is none.

Files that only the Alpine builder creates:

| Path | Used by |
|---|---|
| `/modules/{failover,net_failover,virtio_net}.ko.zst` | `load_module`; the agent panics at startup without them. They must match the reused kernel. |
| `/var/lib/densevm/` and `disk-probe.bin` | `disk_path`, `vmgenid_reaction_read`, `dhcp_identity_probe` |
| `/etc/densevm-identity-validation` | `dhcp_identity_probe`; without it the reply is `UNKNOWN`. |

`/bin/sleep`, `ssh-keygen`, `/etc/ssh`, `/etc/machine-id`, and `/etc/hostname`
are not BusyBox-specific.

## Disk test target

`disk_path` in the agent checks files, not the distribution:

1. `/var/lib/densevm/disk-probe.bin` is a regular file: use that file.
2. Otherwise `/densevm-raw-disk` is a regular file: use `/dev/vda`. Only
   `build_initramfs` in `src/probe.rs` creates this marker, for the synthetic
   guest whose 64 MiB disk holds no filesystem. Writes open the device with
   `O_EXCL`, which Linux refuses with `EBUSY` while the device is mounted.
3. Otherwise: return an error. Disk commands reply `ERROR ...` and write
   nothing.

The Debian builder creates neither file yet, so an agent started on its
current image refuses every disk command. The VMGenID baseline is saved when
rule 1 applies. Tests in `tests/guest_protocol.rs` cover the three rules; the
`EBUSY` refusal is not covered by a test.

## What the next change must provide

- An installed agent binary, a systemd unit that starts it on ttyS0, the
  modules above, and the `/var/lib/densevm` files.
- A decision on DHCP identity and on the running SSH server, both below.

## DHCP identity: open question

The agent and the host both require DHCP option 61 to be `00` followed by the
16 machine-id bytes. In systemd v257, `systemd-networkd` cannot send that:

- `ClientIdentifier=mac` sends `01` and the MAC address.
- `ClientIdentifier=duid`, the default, sends `ff`, a 4-byte IAID, and a DUID.
  The default DUID holds a hash of the machine ID, not the ID itself.
- `SendOption=61:...` adds a second option 61 after the first; the agent's
  parser reads the first.

So no `.network` setting makes networkd pass the current check, and the
builder keeps networkd's default. Without `udhcpc`, `dhcp-identity-probe`
replies `ERROR` when `/etc/densevm-identity-validation` exists. Installing
Debian's `udhcpc` would test that client, not networkd. Testing networkd needs
a separate expected identifier in both the agent and `src/probe.rs`, whose
result text also names BusyBox `udhcpc`.

`sd_id128_get_machine` keeps the first valid machine ID for the life of the
thread. If networkd reads one before cloning, clones that keep its DUID share
it until networkd restarts. Whether it does so before the clone's NIC is added
is unknown. The hostname networkd sends is read when it configures the link.

`network_set` may also conflict with networkd, which removes addresses it does
not manage when it starts configuring a link.

## Identity steps

Entropy reseed, machine-id, hostname, and SSH host-key rotation use the same
agent code and the same host sequence for both guests, with no Debian branch.

That sequence rewrites files; it does not restart services. The Debian image
includes `openssh-server`, and OpenSSH 10.0 loads host keys at startup and
passes them from memory to each session. If `ssh.service` runs in the template,
each clone would keep offering the template's key until sshd restarts, while
`ssh-identity-read` reports the new files as unique. The Alpine profile does
not start sshd. Fix this before treating the SSH check as valid on Debian.

## Unknown until a boot test

- Whether the process names and tool output match what the agent expects.
- Which DHCP client identifier networkd sends in each clone.
- Whether the image boots with the reused host kernel, whose modules are not
  in the image, and with the probe's default 256 MiB of RAM.
- Whether anything besides the agent writes to ttyS0. `ShowStatus=no` stops
  systemd status lines, but the kernel command line keeps `console=ttyS0`.

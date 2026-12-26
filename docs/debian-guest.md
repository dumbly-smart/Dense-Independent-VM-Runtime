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

## Agent paths that assume the Alpine guest

All of these are in `experiments/cow-memory/guest-init.rs`.

BusyBox applets:

| Function | Dependency | Debian consequence |
|---|---|---|
| `network_set` | `/bin/busybox ip` | Not in the image's package manifest; `iproute2` is. |
| `read_vmgenid_reseed_event_count` | `/bin/busybox dmesg` | Same; `util-linux` provides `dmesg`. |
| `dhcp_identity_probe` | `/bin/busybox udhcpc` | Same; the profile's DHCP client is `systemd-networkd`. |
| `services` | Process names `init`, `syslogd`, `crond`, `getty` | systemd names itself `systemd`, the login process is `agetty`, and the image has no cron or rsyslog package. |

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
- A Debian `services-read` reply. The host accepts only
  `SERVICES systemd=true journald=true networkd=true getty=true` for
  `debian-ext4-v1`. The kernel truncates process names to 15 characters, so
  the names to match are `systemd-journal` and `systemd-network`.
- A DHCP check for `systemd-networkd`. The host's result text in
  `src/probe.rs` also names BusyBox `udhcpc` for identity-validation runs.

## Unknown until a boot test

- Whether `systemd-networkd`, started in the template, uses the clone's new
  machine ID for its DHCP client identifier or a value cached before cloning.
- Whether the image boots with the reused host kernel, whose modules are not
  in the image, and with the probe's default 256 MiB of RAM.
- Whether anything besides the agent writes to ttyS0. `ShowStatus=no` stops
  systemd status lines, but the kernel command line keeps `console=ttyS0`.

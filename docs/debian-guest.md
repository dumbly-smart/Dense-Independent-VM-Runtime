# Debian 13 prepared guest

Status: the image builder installs the DenseVM agent, its boot unit, and the
DHCP and SSH configuration below. The guest has not been booted. Everything
here that depends on a running guest is configured, unverified, and no
identity or isolation result exists for it.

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
Without the variable the disk is still built, but without `/modules`, and
`probe` rejects the directory because `kernel` and `initramfs.cpio` are
missing.

The script also needs `rustc`, and `modinfo` with the modules of the reused
kernel installed on the host. It builds the agent in its own output directory
with the same `rustc` flags as the Alpine profile, and edits the filesystem
only through `debugfs`.

`sh examples/debian/test_prepare.sh NEW_SCRATCH_DIR` tests the builder on a
tiny fake Debian tree. It does not test the real image or a boot.

No signature file was found next to the archive. Trust rests on HTTPS and the
pinned SHA-512, and `metadata.json` records that limit with every edit made.

## Agent behavior that depends on the guest

All of these are in `experiments/cow-memory/guest-init.rs`. None has run in a
Debian guest.

| Function | Alpine | Debian |
|---|---|---|
| `network_set` | `/bin/busybox ip` | `ip` from `iproute2` |
| `read_vmgenid_reseed_event_count` | `/bin/busybox dmesg` | `dmesg` from `util-linux` |
| `dhcp_identity_probe` | `/bin/busybox udhcpc` | `dhcpcd`, because the image has no `udhcpc`; see below. |
| `services` | `SERVICES init= syslogd= crond= getty=` | `SERVICES systemd= journald= networkd= getty=`, chosen when `/etc/debian_version` exists |

`guest_tool_argv` uses BusyBox whenever `/bin/busybox` exists. Otherwise it
looks for a standalone program in `/usr/sbin`, `/usr/bin`, `/sbin`, and
`/bin`, and returns an error if there is none.

Files that the builder installs for the agent, as the Alpine builder does:

| Path | Content |
|---|---|
| `/usr/sbin/densevm-agent` | The agent, root-owned, mode 0755. |
| `/modules/{failover,net_failover,virtio_net}.ko.zst` | Host modules for the `kernel_release` in the Alpine metadata. The agent panics at startup without them. |
| `/var/lib/densevm/disk-probe.bin` | 4096 zero bytes, root-owned. |
| `/etc/densevm-identity-validation` | Empty marker. With it, `dhcp-identity-probe` runs a DHCP client instead of replying `UNKNOWN`. |

`densevm-agent.service` starts the agent at boot and restarts it if it exits.
The agent opens ttyS0 itself, as on Alpine. Three settings differ from a plain
service:

- It starts after networkd, the ttyS1 getty, and the machine-id commit. The
  host reads the service list right after `READY`, and the commit could
  otherwise race with the agent's write to `/etc/machine-id`.
- The ttyS1 getty uses `Type=exec` instead of `Type=idle`, so "after the
  getty" means that `agetty` is running.
- `OOMPolicy=continue` keeps systemd from stopping the agent when the kernel
  kills one of its memory-pressure workers.

`/bin/sleep`, `ssh-keygen`, `/etc/ssh`, `/etc/machine-id`, and `/etc/hostname`
are not BusyBox-specific.

`process-start` replies `PROCESS-STARTED` only once `/proc/PID/cmdline` of the
new `/bin/sleep 137` is filled in. Spawning can return a few milliseconds
earlier, while exec is still setting up the program. The host asks for the
count once, so a count of 0 in that gap ends in `serial timeout waiting for
PROCESS-COUNT 1`. dhcpcd does not affect the count, which matches only that
exact command line. An image prepared before this change still has the old agent.

## Disk test target

`disk_path` in the agent checks files, not the distribution:

1. `/var/lib/densevm/disk-probe.bin` is a regular file: use that file.
2. Otherwise `/densevm-raw-disk` is a regular file: use `/dev/vda`. Only
   `build_initramfs` in `src/probe.rs` creates this marker, for the synthetic
   guest whose 64 MiB disk holds no filesystem. Writes open the device with
   `O_EXCL`, which Linux refuses with `EBUSY` while the device is mounted.
3. Otherwise: return an error. Disk commands reply `ERROR ...` and write
   nothing.

The Debian builder creates the first file, so rule 1 applies. The VMGenID
baseline is then saved too. Tests in `tests/guest_protocol.rs` cover the three
rules; the `EBUSY` refusal is not covered by a test.

## DHCP identity

The agent and the host require DHCP option 61 to be `00` followed by the 16
machine-id bytes. systemd-networkd v257 cannot send that:

- `ClientIdentifier=` takes only `mac` or `duid` (`man/systemd.network.xml`,
  line 2350; `src/network/networkd-dhcp4.c`, line 2048).
- `mac` sends `01` and the MAC address. `duid` always sends `ff`, a 4-byte
  IAID, and a DUID (`src/libsystemd-network/sd-dhcp-client-id.c`,
  `sd_dhcp_client_id_set_iaid_duid`).
- `SendOption=61:...` adds a second option 61 after the first; the agent's
  parser reads the first.

The image contains `dhcpcd-base` 10.1.0, which can. A `clientid` in the form
`01:02:03` is sent as those exact bytes (`src/dhcpcd.conf.5.in`, line 205;
`src/if-options.c`, line 1065). So:

- networkd still runs, but `Unmanaged=yes` makes it ignore eth0. This also
  keeps it from removing the address that `network_set` adds.
- `densevm-dhcp.service` starts when eth0 appears and runs
  `/usr/lib/densevm/dhcp-eth0`. That script reads the current machine ID and
  passes it to dhcpcd as `--clientid=VALUE`. Without the `=`, dhcpcd ignores
  the value and sends `01` and the MAC address.
- The script fails, and systemd retries every second, until the machine ID is
  not zero and the hostname is the one the agent derives from it. No DHCP
  request should therefore carry the template's identity.

This is configured, unverified in a guest. Outside a guest, the script was run
once with the packaged binary (1:10.1.0-11+deb13u5) on a veth pair in a host
network namespace, and its DHCPDISCOVER carried `00` and the machine ID. No
server answered, so no lease was tested.

### Identity probe

Status: dhcpcd branch implemented; lease and identifier unverified until a
boot.

`dhcp_client_argv` (`experiments/cow-memory/guest-init.rs:1467`) runs `udhcpc`
whenever `guest_tool_argv` finds it, so the Alpine command does not change. Only
without `udhcpc` does it look for `dhcpcd`, and then runs, with the clone's
machine ID in place of `01:23:...`:

```sh
/usr/sbin/dhcpcd --oneshot --noipv6 --noipv4ll --noarp --timeout 8 \
  --script /var/lib/densevm/dhcp-noop.sh \
  --clientid=00:01:23:45:67:89:ab:cd:ef:01:23:45:67:89:ab:cd:ef eth0
```

Three choices are deliberate:

- `--noipv6`, not `--ipv4only`. `densevm-dhcp.service` already runs dhcpcd with
  `--ipv4only`. A second dhcpcd with that flag passes its arguments to the
  first and exits 0 without a lease. `--noipv6` selects another control socket.
- No `--nobackground`. dhcpcd 10.1.0 ignores `--timeout` with it, so the probe
  would hang without a server. The host waits 12 seconds for a reply
  (`src/probe.rs:293`); the agent needs at most about 10.
- No `--noconfigure`. With it, dhcpcd 10.1.0 gets a lease but never leaves
  one-shot mode. Unlike the `udhcpc` run, this one therefore sets the leased
  address and routes on eth0, as the service does.

Lines that decide the result:

| Line | Read by |
|---|---|
| `eth0: leased ADDRESS for N seconds`, on dhcpcd's stderr with exit status 0 | `dhcp_identity_reply`, `guest-init.rs:1530`. Without it the reply is `ERROR DHCP identity: dhcpcd did not obtain a lease: ...`. |
| `DENSEVM DHCP-IDENTITY VERIFIED 00MACHINE_ID` (34 hex digits), on ttyS0 | `dhcp_identity_probe`, then `dhcp_identities_are_unique`, both in `src/probe.rs`. The agent sends it (`guest-init.rs:1544`) only if it also captured a DHCP packet with that option 61. |

Outside a guest, the agent's probe function was run once with the packaged
dhcpcd on a veth pair in an unprivileged network namespace, against a small
test DHCP server. It got a lease, and the server received the expected option
61. The same command also got a lease while a dhcpcd started like the service
was running, and exited 1 when no server answered. dhcpcd ran without its
privilege separation there, so that part is untested.

The metadata keeps `identity_validation` false, so by default the host does not
run the step and reports DHCP identity as `UNKNOWN`. `--dhcp-identity` runs it
without a metadata change:

```sh
densevm probe --guest DEBIAN_GUEST_DIR --count 2 --ram-mib 256 --vcpus 1 \
  --skip-guest-oom --dhcp-identity --out NEW_OUTPUT_DIR
```

The flag is off by default, needs `--guest`, and cannot be combined with
`--range`. A guest whose agent has no DHCP profile installed replies `UNKNOWN`.
With the flag, a failed DHCP step is recorded in `result.json` instead of
stopping the probe; any status other than `VERIFIED` still makes it exit
nonzero. No guest has been booted with this flag yet.

### Identity fields in `result.json`

| Field | Meaning |
|---|---|
| `identity_validation` | Whether the guest metadata declares the identity-validation profile. `--dhcp-identity` does not change it. |
| `identity_validation_verified` | Result of the profile's combined SSH host-key and DHCP check. `null` when the profile is not declared, because the check did not run. |
| `dhcp_identity.requested_by_flag` | Value of `--dhcp-identity`. |
| `dhcp_identity.status` | `VERIFIED`, `FAILED`, or `UNKNOWN` (not run, or not supported by the guest's agent). |

Results written before 2026-12-27, and `debian13-probe-run-1`, have no top-level
`identity_validation` key; `jq` prints a missing key as `null`. In those files
`identity_validation_verified` is `true` even when the check did not run, so
read it only together with `guest.identity_validation`.

## Identity steps

Entropy reseed, machine-id, hostname, and SSH host-key rotation use the same
agent code and the same host sequence for both guests, with no Debian branch.
In clones that sequence finishes before the host adds the NIC. Baseline VMs
have a NIC from boot.

## SSH host keys

`identity-set` deletes `/etc/ssh/ssh_host_*` and runs `ssh-keygen -A` in each
clone, after the entropy reseed. That is not enough if sshd already runs:
OpenSSH 10.0 loads host keys at startup, so each clone would keep offering the
template's key. The image therefore keeps sshd, and any key, out of the
template:

- Host keys shipped in the image are removed.
- `ssh.service` is not started at boot. `ssh.socket` listens on port 22 and
  starts it on the first connection, when it reads the clone's new keys.
- Debian's `sshd-keygen.service`, which `ssh.socket` pulls in, is masked. It
  creates keys only on a first boot. The image ships an empty
  `/etc/machine-id`, which systemd does not treat as a first boot, so the mask
  is a precaution.

A clone that skips `identity-set` has no host key, so its sshd should fail to
start rather than share one. This is configured, unverified. A connection made
before `identity-set`, for example from inside the template, or a second
`identity-set` after a connection, would still leave an old key in memory.
`ssh-identity-read` reads the key files, not the key sshd offers; checking the
offered key needs a connection to each clone.

## Unknown until a boot test

- Whether the process names and tool output match what the agent expects.
- Whether the agent unit starts, and whether systemd reaches `READY` within
  the probe's 60 seconds.
- Which DHCP client identifier dhcpcd sends in each clone, and whether it gets
  a lease, both from the service and from the agent's probe.
- Whether the first SSH connection to each clone offers that clone's new key.
- Whether the image boots with the reused host kernel, whose modules are not
  in the image, and with the probe's default 256 MiB of RAM.
- Whether the image's APT and maintenance timers fire in clones and disturb
  measurements. They are still enabled.
- Whether anything besides the agent writes to ttyS0. `ShowStatus=no` stops
  systemd status lines and `systemd-firstboot.service` is masked, but the
  kernel command line keeps `console=ttyS0`.

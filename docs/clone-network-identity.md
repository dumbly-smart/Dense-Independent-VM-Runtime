# Persistent clone network identity ordering

## Why the order matters

QEMU migration restores device state as well as CPU state. A template NIC can
therefore restore its saved MAC after DenseVM supplied a different MAC on the
QEMU command line. The existing probe demonstrated this behavior: changing the
command-line MAC alone did not change the migrated guest NIC.

A clone also receives fresh kernel entropy and a new machine ID only after its
guest agent starts. If the restored NIC were already connected, a guest could
send DHCP or other traffic while it still had the template's identity.

## Clone startup sequence

Persistent clone startup follows this order:

1. Generate a host-random machine ID, locally administered unicast MAC, and
   per-clone entropy payload. Entropy payload bytes are not written to the
   registry or result metadata.
2. Build QEMU with `-S`, the private RAM mapping, a private qcow2 overlay, the
   template's restricted user-network backend, and its hotpluggable PCIe root
   port. Reject a template command that contains a saved NIC.
3. Restore the migration state while the clone is paused. Verify QMP reports
   the paused state and that `query-rx-filter` reports no NIC after migration.
   Then resume the guest without a virtual network adapter.
4. Send fresh entropy to the guest, force its kernel CRNG reseed, set and read
   back its machine ID and hostname, and rotate existing OpenSSH host keys when
   the guest agent supports them.
5. Use QMP `device_add` to attach a new `virtio-net-pci` NIC to the template's
   PCIe root port and restricted network backend, with the new MAC.
6. Check that QMP reports exactly one adapter with that MAC and that the guest
   reads the same address from `/sys/class/net/eth0/address`. Only then mark
   the clone `running`.

Any failed check makes clone startup fail and triggers cleanup of that clone's
QEMU process. QMP's [`device_add` command](https://qemu.readthedocs.io/en/master/interop/qemu-qmp-ref.html)
is used to create the independent adapter after the migrated machine state is
loaded.

## Template requirements and limits

The template must have one `-netdev` user backend with an explicit ID and a
`pcie-root-port` device with an explicit ID. The saved migration state must not
contain a NIC. DenseVM rejects a saved NIC rather than trying to change its
MAC after migration. The runtime currently adds one `virtio-net-pci` adapter;
other NIC models, backends, and PCI topologies are unsupported by this path.

The network backend is QEMU user networking with `restrict=on`; this provides
per-QEMU isolation for the supported runtime path. Range experiments that use
a shared virtual segment have their own separately configured NIC/hotplug
sequence.

This ordering proves the tested guest had no virtual NIC before its identity
was prepared and had the generated MAC after hotplug. It does not prove that
every distribution's DHCP client derives a unique client identifier from the
new machine ID. DHCP option 61 remains verified only for the tested BusyBox
`udhcpc` profile. Arbitrary userspace RNG caches, application identity caches,
and SSH implementations remain unknown.

The test guest captures DHCP option 61 from an untagged Ethernet/IPv4
client-to-server datagram. Its parser bounds reads by the IPv4 total length and
UDP length, rejects fragments, and checks the UDP ports and BOOTP request
header. Unit cases cover truncated frames, inconsistent lengths, and fragments;
these parser checks do not broaden the live identity evidence beyond the tested
BusyBox `udhcpc` profile.

## Live evidence

On QEMU 11.1.2 and Linux 7.2.11, a generated schema-v4 template and two
persistent clones completed this sequence. Both clone starts succeeded, both
guest-visible MACs differed, both machine IDs differed, their memory maps
resolved to the same template RAM file, and both stopped cleanly. The run
reported 2,307.88 ms to start both clones. Raw command and measurement data:
[`persistent-nic-identity-gating.json`](../results/kvm-recovery-2026-10-30/persistent-nic-identity-gating.json).

A subsequent eight-clone run using the same startup path verified eight
distinct MACs and machine IDs. Clone 1 dirtied all of the 32 MiB test region;
its QEMU PSS rose 32,718 KiB while sibling changes were small measurement
noise. After isolation checks, stopping clone 1 left all seven siblings
responsive with their own RAM and disk markers. Starting all eight took
9,236.98 ms. Aggregate QEMU-process PSS was 305,209 KiB before divergence and
338,986 KiB afterward; this excludes KVM/kernel memory and has no matched
conventional baseline, so it is not a host-wide density claim. The 2 GiB
configured total is eight guests configured with 256 MiB each, not measured
physical use. Raw run: [`persistent-eight-sibling-stop.json`](../results/kvm-recovery-2026-10-30/persistent-eight-sibling-stop.json).

On 2026-12-26, two-clone runs at 128 MiB, 1 GiB, and 2 GiB per guest used the
Alpine identity fixture with BusyBox `udhcpc` and OpenSSH. All three runs
verified unique MACs, machine IDs, SSH host-key fingerprints, and
machine-id-derived DHCP option 61 values. Each guest received a lease and
logged a VMGenID-triggered CRNG reseed before host entropy injection. RAM and
disk isolation passed, the source template RAM remained unchanged, and clone B
stayed responsive after clone A was killed. The separate guest OOM workload
was skipped. Aggregate
QEMU-process PSS was 342,937 KiB for the conventional baseline and 139,733 KiB
for the 128 MiB clones; at 1 GiB per guest it was 431,827 KiB for the baseline
and 130,839 KiB for the clones before divergence; at 2 GiB per guest it was
467,983 KiB for the baseline and 133,035 KiB for the clones before divergence.
After A wrote its 32 MiB test buffer, the 2 GiB clone PSS was 165,556 KiB.
These exclude kernel/KVM memory and are single samples, not whole-host savings
claims. Overlay allocation exceeded baseline disk allocation in all three
samples. Full measurements and limits:
[`configurable-RAM report`](../results/2026-12-26/configurable-ram/README.md).

A separate four-clone run at 1 GiB per guest verified unique MACs, machine
IDs, SSH host keys, DHCP identifiers and leases, VMGenID reseeding, RAM/disk
isolation, template integrity, and survival of the remaining clones after
clone 1 was stopped. Baseline QEMU-process PSS was 858,090 KiB; clone PSS was
212,278 KiB before and 245,398 KiB after A's 32 MiB write. The four overlays
allocated less disk space than the conventional baseline in this sample.
These figures exclude kernel/KVM memory and do not generalize from one run.

An eight-clone run at 512 MiB per guest verified unique machine IDs, MACs,
SSH host keys, DHCP identities and leases across all clones, plus RAM/disk
isolation, template integrity and survival after clone 1 was stopped. The
configured total was 4 GiB. Conventional aggregate QEMU PSS was 1,651,711 KiB;
clone PSS was 366,770 KiB before and 399,748 KiB after A's 32 MiB write.
Clone startup took 6,058 ms. These are one-run process measurements and
exclude kernel/KVM memory.

A sixteen-clone run at 128 MiB per guest also passed unique MAC, machine ID,
SSH key and DHCP client identifier checks across all clones, VMGenID reseed
checks, RAM/disk isolation, and sibling survival after clone 1 was stopped.
The configured total was 2 GiB. Baseline QEMU-process PSS was 2,637,575 KiB;
clone PSS was 758,676 KiB before and 791,408 KiB after A's 32 MiB write.
All sixteen clones resumed in 11,599 ms. These are one-run process readings,
not whole-host memory totals.

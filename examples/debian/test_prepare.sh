#!/bin/sh
# Test prepare.sh and dhcp-eth0 on a tiny fake Debian tree, without root, a
# network, or the real image. sfdisk, rustc, modinfo, and dhcpcd are shims;
# debugfs is the real program behind a shim that can drop writes.
set -eu
PATH="$PATH:/usr/sbin:/sbin"
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
top=${1:?usage: test_prepare.sh NEW_SCRATCH_DIR}
mkdir "$top"
top=$(CDPATH='' cd -- "$top" && pwd)
DEBUGFS=$(command -v debugfs)
SHIM_LOG="$top/log"
export DEBUGFS SHIM_LOG

passed=0
ok() { passed=$((passed + 1)); printf 'ok %s - %s\n' "$passed" "$1"; }
fail() { printf 'not ok - %s\n' "$1" >&2; exit 1; }
check() {
    label=$1
    shift
    "$@" >/dev/null 2>&1 || fail "$label"
    ok "$label"
}

# --- shims
mkdir "$top/bin" "$top/log"
cat >"$top/bin/sfdisk" <<'SHIM'
#!/bin/sh
echo '{"partitiontable":{"sectorsize":512,"partitions":[{"start":2048,"size":65536,"type":"linux"}]}}'
SHIM
# With DROP_WRITES set, "write" is skipped and debugfs still exits 0.
cat >"$top/bin/debugfs" <<'SHIM'
#!/bin/sh
if [ -n "${DROP_WRITES:-}" ] && [ "$1" = -w ]; then
    grep -v '^write' "$3" >"$3.kept"
    exec "$DEBUGFS" -w -f "$3.kept" "$4"
fi
exec "$DEBUGFS" "$@"
SHIM
cat >"$top/bin/rustc" <<'SHIM'
#!/bin/sh
printf '%s\n' "$*" >"$SHIM_LOG/rustc"
while [ "$#" -gt 1 ]; do
    [ "$1" != -o ] || printf 'fake agent\n' >"$2"
    shift
done
SHIM
cat >"$top/bin/modinfo" <<'SHIM'
#!/bin/sh
[ "$1 $2 $3 $4" = '-k test-kernel -F filename' ] || exit 1
printf 'fake %s\n' "$5" >"$SHIM_LOG/$5.ko.zst"
printf '%s\n' "$SHIM_LOG/$5.ko.zst"
SHIM
cat >"$top/bin/dhcpcd" <<'SHIM'
#!/bin/sh
printf '%s\n' "$*"
SHIM
chmod 755 "$top"/bin/*
PATH="$top/bin:$PATH"

# --- fake archive and stage-1 guest
tree="$top/tree"
units="$tree/usr/lib/systemd/system"
wants="$tree/etc/systemd/system/multi-user.target.wants"
mkdir -p "$tree/usr/bin" "$tree/usr/sbin" "$tree/etc/ssh" "$tree/var/lib" "$units" "$wants"
printf 'ID=debian\nVERSION_ID="13"\n' >"$tree/usr/lib/os-release"
echo 13.2 >"$tree/etc/debian_version"
touch "$tree/usr/bin/ssh-keygen" "$tree/usr/sbin/dhcpcd" "$units/ssh.socket" "$units/ssh.service" \
    "$units/serial-getty@.service" "$units/systemd-networkd.service"
echo secret >"$tree/etc/ssh/ssh_host_ed25519_key"
echo public >"$tree/etc/ssh/ssh_host_ed25519_key.pub"
echo keep >"$tree/etc/ssh/sshd_config"
ln -s /usr/lib/systemd/system/ssh.service "$wants/ssh.service"
truncate -s 32M "$top/fs.raw"
mkfs.ext4 -q -F -d "$tree" "$top/fs.raw"
truncate -s 1M "$top/disk.raw"
cat "$top/fs.raw" >>"$top/disk.raw"
tar -C "$top" --sparse -cJf "$top/image.tar.xz" disk.raw
rm "$top/disk.raw" "$top/fs.raw"
sha=$(sha512sum <"$top/image.tar.xz")
sha=${sha%% *}

stage1="$top/stage1"
mkdir "$stage1"
echo kernel >"$stage1/kernel"
echo initramfs >"$stage1/initramfs.cpio"
kernel_sha=$(sha256sum <"$stage1/kernel")
initramfs_sha=$(sha256sum <"$stage1/initramfs.cpio")
jq -n --arg k "${kernel_sha%% *}" --arg i "${initramfs_sha%% *}" \
    '{kind: "alpine-ext4-v1", kernel_release: "test-kernel", kernel_sha256: $k, initramfs_sha256: $i}' >"$stage1/metadata.json"
export DENSEVM_ALPINE_GUEST="$stage1"

prepare() { sh "$here/prepare.sh" "$top/image.tar.xz" "$sha" "$1" 2>"$top/stderr"; }

# --- successful build
prepare "$top/out" >/dev/null || { cat "$top/stderr" >&2; fail 'prepare.sh runs'; }
ok 'prepare.sh runs'
qemu-img convert -f qcow2 -O raw "$top/out/disk.qcow2" "$top/result.raw"
fs() { "$DEBUGFS" -R "$1" "$top/result.raw" 2>/dev/null; }
has_mode() { fs "stat $1" | grep -Eq "Type: regular +Mode: +$2 " && fs "stat $1" | grep -Eq '^User: +0 +Group: +0 '; }
links_to() { fs "stat $1" | grep -Fqx "Fast link dest: \"$2\""; }
exists() { fs "stat $1" | grep -q '^Inode:'; }
absent() { ! exists "$1"; }
same_as() { fs "cat $1" | cmp -s - "$2"; }
etc_units=/etc/systemd/system

check 'agent is root-owned and executable' has_mode /usr/sbin/densevm-agent 0755
check 'agent unit is installed' same_as "$etc_units/densevm-agent.service" "$here/densevm-agent.service"
check 'agent unit is enabled' links_to "$etc_units/multi-user.target.wants/densevm-agent.service" "$etc_units/densevm-agent.service"
head -c 4096 /dev/zero >"$top/zeros"
check 'disk probe file is 4096 zero bytes' same_as /var/lib/densevm/disk-probe.bin "$top/zeros"
check 'disk probe file is root-owned' has_mode /var/lib/densevm/disk-probe.bin 0644
check 'identity marker exists' has_mode /etc/densevm-identity-validation 0644
for module in failover net_failover virtio_net; do
    check "$module is installed" same_as "/modules/$module.ko.zst" "$top/log/$module.ko.zst"
done
check 'ttyS0 getty is masked' links_to "$etc_units/serial-getty@ttyS0.service" /dev/null
check 'first-boot prompt is masked' links_to "$etc_units/systemd-firstboot.service" /dev/null
fs 'cat /etc/systemd/network/10-densevm-eth0.network' >"$top/network"
check 'networkd leaves eth0 alone' grep -qx 'Unmanaged=yes' "$top/network"
check 'DHCP script is executable' has_mode /usr/lib/densevm/dhcp-eth0 0755
check 'DHCP unit follows eth0' links_to "$etc_units/sys-subsystem-net-devices-eth0.device.wants/densevm-dhcp.service" "$etc_units/densevm-dhcp.service"
check 'private host key is removed' absent /etc/ssh/ssh_host_ed25519_key
check 'public host key is removed' absent /etc/ssh/ssh_host_ed25519_key.pub
check 'other ssh files are kept' exists /etc/ssh/sshd_config
check 'sshd does not start at boot' absent "$etc_units/multi-user.target.wants/ssh.service"
check 'ssh.socket is enabled' links_to "$etc_units/sockets.target.wants/ssh.socket" /usr/lib/systemd/system/ssh.socket
check 'boot-time key generation is masked' links_to "$etc_units/sshd-keygen.service" /dev/null

agent_sha=$(fs 'cat /usr/sbin/densevm-agent' | sha256sum)
check 'metadata names the installed agent' test "${agent_sha%% *} false false" = \
    "$(jq -r '[.agent_sha256, .identity_validation, .boot_tested] | join(" ")' "$top/out/metadata.json")"
# The agent must be built exactly as in the Alpine profile.
flags() { grep -o -- '--edition=.* -O ' "$1"; }
check 'rustc flags match the Alpine profile' test "$(flags "$top/log/rustc")" = "$(flags "$here/../alpine/prepare.sh")"

# --- failures
if DROP_WRITES=1 prepare "$top/dropped" >/dev/null; then fail 'a dropped debugfs write is fatal'; fi
check 'a dropped debugfs write is fatal' grep -q 'could not write /etc/' "$top/stderr"
check 'a failed build leaves no output' test ! -e "$top/dropped"
jq 'del(.kernel_release)' "$stage1/metadata.json" >"$top/metadata.old"
cp "$top/metadata.old" "$stage1/metadata.json"
if prepare "$top/old" >/dev/null; then fail 'a stage-1 guest without kernel_release is refused'; fi
check 'a stage-1 guest without kernel_release is refused' grep -q 'no kernel_release' "$top/stderr"

# --- DHCP identifier
mkdir "$top/etc"
identity() { printf '%s\n' "$1" >"$top/etc/machine-id"; printf '%s\n' "$2" >"$top/etc/hostname"; }
dhcp() { sh "$here/dhcp-eth0" "$top/etc" 2>/dev/null; }
refuses() { ! dhcp; }
identity 0123456789abcdef0123456789abcdef densevm-0123456789ab
want='--nobackground --ipv4only --noipv4ll --clientid=00:01:23:45:67:89:ab:cd:ef:01:23:45:67:89:ab:cd:ef eth0'
check 'client identifier is 00 plus the machine ID' test "$(dhcp)" = "$want"
identity 00000000000000000000000000000000 densevm-000000000000
check 'the template identity is refused' refuses
identity 0123456789abcdef0123456789abcdef debian
check 'a machine ID the agent did not set is refused' refuses
identity 0123456789abcdef densevm-0123456789ab
check 'a short machine ID is refused' refuses
identity '0123456789abcdef0123456789abcdeg' densevm-0123456789ab
check 'a machine ID that is not hexadecimal is refused' refuses

printf '%s tests passed\n' "$passed"

#!/bin/sh
# Edit a Debian 13 genericcloud root filesystem into a prepared DenseVM guest
# without root, mounts, or chroot. The result has not been boot-tested; see
# docs/debian-guest.md for what is configured but unverified.
set -eu

pinned_url=https://cloud.debian.org/images/cloud/trixie/20261217-2695/debian-13-genericcloud-amd64-20261217-2695.tar.xz
pinned_size=228467204
pinned_sha512=fa99a94c20404b39599616709aecb30b5fdc44097d140d81f1d69073b9d17dbf5ecc7118fbf546c5e9237e5f0a1626cd96ef8a4efbb07757393e8b35d0f6197e

die() {
    printf 'prepare.sh: %s\n' "$*" >&2
    exit 1
}

if [ "$#" -ne 3 ]; then
    printf '%s\n' 'usage: prepare.sh TAR SHA512 OUT' \
        'optional: DENSEVM_ALPINE_GUEST=DIR reuses the kernel and stage-1 initramfs of a prepared Alpine guest' >&2
    exit 2
fi

# sfdisk, debugfs, and e2fsck are often outside an unprivileged user's PATH.
PATH="$PATH:/usr/sbin:/sbin"
missing=
for tool in debugfs sfdisk e2fsck jq qemu-img tar xz sha512sum sha256sum realpath dd od awk cmp rustc modinfo; do
    command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"
done
[ -z "$missing" ] || die "missing required tools:$missing (install them first; this script installs nothing)"

expected=$(printf '%s' "$2" | tr 'A-F' 'a-f')
case "$expected" in *[!0-9a-f]* | '') die 'invalid SHA-512' ;; esac
[ "${#expected}" -eq 128 ] || die 'invalid SHA-512 length'
[ -f "$1" ] || die "no such archive: $1"
archive=$(realpath "$1")
actual=$(sha512sum <"$archive")
actual=${actual%% *}
[ "$actual" = "$expected" ] || die "SHA-512 mismatch: expected $expected, got $actual"
archive_size=$(wc -c <"$archive")
if [ "$actual" = "$pinned_sha512" ]; then
    [ "$archive_size" -eq "$pinned_size" ] || die "pinned archive size is $archive_size, expected $pinned_size"
    pinned=true
else
    pinned=false
    printf '%s\n' 'warning: archive is not the pinned Debian image; metadata will not name a source URL' >&2
fi

script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH='' cd -- "$script/../.." && pwd)
out=$3
if [ -e "$out" ] || [ -L "$out" ]; then
    die "output already exists: $out"
fi

# The distribution image cannot supply stage 1: its initramfs expects a
# partitioned disk. Reuse the Alpine one, which mounts /dev/vda as ext4 and
# switches to /sbin/init, with the kernel it was prepared for.
stage1=
kernel_sha256=
initramfs_sha256=
kernel_release=
if [ -n "${DENSEVM_ALPINE_GUEST:-}" ]; then
    stage1=$(realpath "$DENSEVM_ALPINE_GUEST")
    [ -f "$stage1/metadata.json" ] || die "no Alpine metadata in $stage1"
    [ "$(jq -r .kind "$stage1/metadata.json")" = alpine-ext4-v1 ] || die 'DENSEVM_ALPINE_GUEST is not an alpine-ext4-v1 guest'
    kernel_sha256=$(sha256sum <"$stage1/kernel")
    kernel_sha256=${kernel_sha256%% *}
    initramfs_sha256=$(sha256sum <"$stage1/initramfs.cpio")
    initramfs_sha256=${initramfs_sha256%% *}
    [ "$kernel_sha256" = "$(jq -r .kernel_sha256 "$stage1/metadata.json")" ] || die 'Alpine kernel hash mismatch'
    [ "$initramfs_sha256" = "$(jq -r .initramfs_sha256 "$stage1/metadata.json")" ] || die 'Alpine initramfs hash mismatch'
    kernel_release=$(jq -r '.kernel_release // ""' "$stage1/metadata.json")
    [ -n "$kernel_release" ] || die 'Alpine metadata has no kernel_release; prepare that guest again'
fi

mkdir -m 700 "$out"
out=$(CDPATH='' cd -- "$out" && pwd)
# Only this script's own, incomplete output directory is ever removed.
trap 'cd / && rm -rf -- "$out"' EXIT
trap 'exit 1' HUP INT TERM
# Relative names below keep the output path out of debugfs command strings.
cd "$out"
mkdir work
image=root.raw

printf '%s\n' 'extracting disk.raw' >&2
tar --extract --xz --sparse --no-same-owner --file "$archive" --directory work disk.raw
if [ ! -f work/disk.raw ] || [ -L work/disk.raw ]; then
    die 'disk.raw in the archive is not a regular file'
fi
disk_size=$(wc -c <work/disk.raw)

sfdisk -J work/disk.raw >work/partitions.json
sector_size=$(jq -r '.partitiontable.sectorsize // 512' work/partitions.json)
jq -r '.partitiontable.partitions[] | [.start, .size, .type] | @tsv' work/partitions.json >work/partitions.tsv
matches=0
part_start=
part_size=
part_type=
while read -r start size type; do
    # ext2/3/4 superblock magic 0xEF53 is at byte 1080 of the filesystem.
    magic=$(dd if=work/disk.raw iflag=skip_bytes,count_bytes skip=$((start * sector_size + 1080)) count=2 status=none | od -An -tx1 | tr -d ' \n')
    [ "$magic" = 53ef ] || continue
    matches=$((matches + 1))
    part_start=$start
    part_size=$size
    part_type=$type
done <work/partitions.tsv
[ "$matches" -eq 1 ] || die "expected exactly one ext4 partition, found $matches"
offset=$((part_start * sector_size))
length=$((part_size * sector_size))
[ $((offset + length)) -le "$disk_size" ] || die 'root partition extends past the end of disk.raw'
dd if=work/disk.raw of="$image" bs=4M iflag=skip_bytes,count_bytes skip="$offset" count="$length" conv=sparse status=none
truncate -s "$length" "$image"
rm work/disk.raw

dfs() {
    debugfs -R "$1" "$image" 2>/dev/null
}

inode_of() {
    dfs "stat \"$1\"" >work/stat
    grep -q '^Inode:' work/stat
}

dfs 'stats -h' >work/stats
grep -Eq '^Filesystem features:.* extent( |$)' work/stats || die 'root partition is not ext4'
dfs 'cat /usr/lib/os-release' >work/os-release
if ! grep -Eq '^ID="?debian"?$' work/os-release || ! grep -Eq '^VERSION_ID="?13"?$' work/os-release; then
    die 'root partition is not Debian 13'
fi
version=$(dfs 'cat /etc/debian_version')
for path in /usr/bin/ssh-keygen /usr/sbin/dhcpcd /usr/lib/systemd/system/serial-getty@.service \
    /usr/lib/systemd/system/systemd-networkd.service /usr/lib/systemd/system/ssh.socket; do
    inode_of "$path" || die "image lacks $path"
done

# Replay the journal and apply only safe repairs before direct edits.
fsck_before=0
e2fsck -fp "$image" >work/fsck-before 2>&1 || fsck_before=$?
if [ "$fsck_before" -gt 1 ]; then
    cat work/fsck-before >&2
    die "source root filesystem failed e2fsck (exit $fsck_before)"
fi

: >work/edits.jsonl
record() {
    jq -cn --arg path "$1" --arg action "$2" --arg detail "$3" \
        '{path: $path, action: $action, detail: $detail}' >>work/edits.jsonl
}

# debugfs reports success even when a command fails, so every edit is read back.
edit() {
    debugfs -w -f work/commands "$image" >work/debugfs.log 2>&1 || {
        cat work/debugfs.log >&2
        die 'debugfs failed'
    }
}

ensure_dir() {
    if inode_of "$1"; then
        grep -q '^Inode:.*Type: directory' work/stat || die "$1 in the image is not a directory"
        return
    fi
    case "$1" in
        /*/*) ensure_dir "${1%/*}" ;;
    esac
    printf 'mkdir "%s"\nsif "%s" mode 040755\nsif "%s" uid 0\nsif "%s" gid 0\n' "$1" "$1" "$1" "$1" >work/commands
    edit
    inode_of "$1" || die "could not create $1"
    record "$1" mkdir 'root:root 0755'
}

# debugfs "write" does not resolve directories in its target name, hence cd.
begin_replace() {
    dir=${1%/*}
    name=${1##*/}
    ensure_dir "$dir"
    printf 'cd "%s"\n' "$dir" >work/commands
    if inode_of "$1"; then
        printf 'rm "%s"\n' "$name" >>work/commands
        action=replace
    else
        action=create
    fi
}

# install_file SOURCE TARGET DETAIL [MODE]
install_file() {
    mode=${4:-0644}
    begin_replace "$2"
    {
        printf 'write "%s" "%s"\n' "$1" "$name"
        printf 'sif "%s" mode 010%s\nsif "%s" uid 0\nsif "%s" gid 0\n' "$name" "$mode" "$name" "$name"
    } >>work/commands
    edit
    inode_of "$2" || die "could not write $2"
    grep -Eq "^Inode:.*Type: regular +Mode: +$mode" work/stat || die "wrong mode on $2"
    grep -Eq '^User: +0 +Group: +0 ' work/stat || die "wrong owner on $2"
    dfs "cat \"$2\"" | cmp -s - "$1" || die "read-back mismatch for $2"
    record "$2" "$action" "$3"
}

remove_path() {
    if ! inode_of "$1"; then return; fi
    printf 'rm "%s"\n' "$1" >work/commands
    edit
    if inode_of "$1"; then die "could not remove $1"; fi
    record "$1" remove "$2"
}

install_symlink() {
    begin_replace "$2"
    printf 'symlink "%s" "%s"\n' "$name" "$1" >>work/commands
    edit
    inode_of "$2" || die "could not link $2"
    grep -Fqx "Fast link dest: \"$1\"" work/stat || die "wrong symlink target for $2"
    record "$2" "$action" "symlink to $1; $3"
}

printf '%s\n' 'editing the root filesystem' >&2
: >work/empty
install_file work/empty /etc/fstab 'empty; stage 1 mounts the root and no other partition is attached'
install_file work/empty /etc/cloud/cloud-init.disabled 'disables cloud-init'

units=/etc/systemd/system
install_symlink /dev/null "$units/serial-getty@ttyS0.service" 'masked; ttyS0 carries the agent protocol'
install_symlink /usr/lib/systemd/system/serial-getty@.service "$units/getty.target.wants/serial-getty@ttyS1.service" 'login console on ttyS1'

if inode_of /etc/systemd/system.conf; then
    dfs 'cat /etc/systemd/system.conf' >work/system.conf.old
else
    printf '[Manager]\n' >work/system.conf.old
fi
awk '
    /^[[:space:]]*#?[[:space:]]*ShowStatus[[:space:]]*=/ { next }
    { print }
    /^[[:space:]]*\[Manager\][[:space:]]*$/ && !done { print "ShowStatus=no"; done = 1 }
    END { if (!done) print "[Manager]\nShowStatus=no" }
' work/system.conf.old >work/system.conf
install_file work/system.conf /etc/systemd/system.conf 'ShowStatus=no; other settings kept'

# The serial console units above leave ttyS0 to the agent. Type=exec makes the
# getty unit count as started only once agetty runs, so the agent, which is
# ordered after it, cannot announce READY too early.
cat >work/getty.conf <<'UNIT'
[Service]
Type=exec
UNIT
install_file work/getty.conf "$units/serial-getty@ttyS1.service.d/10-densevm.conf" 'start agetty without the idle delay'
install_symlink /dev/null "$units/systemd-firstboot.service" 'masked as a precaution; on a first boot it prompts on the console, ttyS0'

printf '%s\n' 'building the guest agent' >&2
# Keep these flags equal to examples/alpine/prepare.sh and src/probe.rs.
rustc --edition=2024 -C target-feature=+crt-static -C panic=abort -O "$repo/experiments/cow-memory/guest-init.rs" -o work/densevm-agent
agent_sha256=$(sha256sum <work/densevm-agent)
agent_sha256=${agent_sha256%% *}
install_file work/densevm-agent /usr/sbin/densevm-agent 'guest agent built from experiments/cow-memory/guest-init.rs' 0755
install_file "$script/densevm-agent.service" "$units/densevm-agent.service" 'runs the agent, which opens ttyS0 itself'
install_symlink "$units/densevm-agent.service" "$units/multi-user.target.wants/densevm-agent.service" 'enables the agent'
truncate -s 4096 work/disk-probe.bin
install_file work/disk-probe.bin /var/lib/densevm/disk-probe.bin '4096 zero bytes; disk test target'
install_file work/empty /etc/densevm-identity-validation 'identity-validation marker read by the agent'
if [ -n "$stage1" ]; then
    # The agent loads these itself, so they must match the reused kernel.
    for module in failover net_failover virtio_net; do
        source=$(modinfo -k "$kernel_release" -F filename "$module") || die "no $module module for kernel $kernel_release"
        case "$source" in *.ko.zst) ;; *) die "$module is not a .ko.zst file: $source" ;; esac
        cp "$source" "work/$module.ko.zst"
        install_file "work/$module.ko.zst" "/modules/$module.ko.zst" "from kernel $kernel_release"
    done
fi

cat >work/eth0.link <<'UNIT'
[Match]
OriginalName=en* eth*

[Link]
Name=eth0
UNIT
install_file work/eth0.link /etc/systemd/network/10-densevm-eth0.link 'names the single en*/eth* adapter eth0'
cat >work/eth0.network <<'UNIT'
[Match]
Name=eth0

[Link]
Unmanaged=yes
UNIT
install_file work/eth0.network /etc/systemd/network/10-densevm-eth0.network 'leaves eth0 to dhcpcd and the agent'
install_symlink /usr/lib/systemd/system/systemd-networkd.service "$units/multi-user.target.wants/systemd-networkd.service" 'enables systemd-networkd'
# networkd cannot send the client identifier the probe requires; dhcpcd can.
install_file "$script/dhcp-eth0" /usr/lib/densevm/dhcp-eth0 'runs dhcpcd with option 61 = 00 + machine-id' 0755
install_file "$script/densevm-dhcp.service" "$units/densevm-dhcp.service" 'DHCPv4 on eth0'
install_symlink "$units/densevm-dhcp.service" "$units/sys-subsystem-net-devices-eth0.device.wants/densevm-dhcp.service" 'starts DHCP when eth0 appears'

# sshd loads host keys into memory when it starts. Start it on the first
# connection, so a frozen template holds no key, and store or generate no key
# before the agent's identity-set command runs ssh-keygen -A in each clone.
if inode_of /etc/ssh; then
    dfs 'ls -p /etc/ssh' | awk -F/ '$6 ~ /^ssh_host_.*_key(\.pub)?$/ { print $6 }' >work/baked-keys
    while read -r key; do
        remove_path "/etc/ssh/$key" 'host key shipped in the image'
    done <work/baked-keys
fi
remove_path "$units/multi-user.target.wants/ssh.service" 'sshd does not start at boot'
install_symlink /usr/lib/systemd/system/ssh.socket "$units/sockets.target.wants/ssh.socket" 'starts sshd on the first connection'
install_symlink /dev/null "$units/sshd-keygen.service" 'masked as a precaution; on a first boot it creates host keys'

if ! e2fsck -fn "$image" >work/fsck-after 2>&1; then
    cat work/fsck-after >&2
    die 'edited root filesystem failed e2fsck'
fi

printf '%s\n' 'converting to qcow2' >&2
qemu-img convert -f raw -O qcow2 "$image" disk.qcow2
disk_sha256=$(sha256sum <disk.qcow2)
disk_sha256=${disk_sha256%% *}
if [ -n "$stage1" ]; then
    cp "$stage1/kernel" kernel
    cp "$stage1/initramfs.cpio" initramfs.cpio
    printf '%s  kernel\n%s  initramfs.cpio\n' "$kernel_sha256" "$initramfs_sha256" | sha256sum --check --status || die 'stage-1 copy hash mismatch'
else
    printf '%s\n' 'warning: DENSEVM_ALPINE_GUEST is unset; kernel, initramfs.cpio, and /modules are absent, so probe will reject this directory' >&2
fi

jq -n --slurpfile edits work/edits.jsonl \
    --arg version "$version" --argjson pinned "$pinned" --arg url "$pinned_url" \
    --arg archive "$archive" --arg sha512 "$actual" --argjson size "$archive_size" \
    --argjson start "$part_start" --argjson sectors "$part_size" --argjson sector_size "$sector_size" --arg type "$part_type" \
    --argjson fsck_before "$fsck_before" --arg disk_sha256 "$disk_sha256" --arg agent_sha256 "$agent_sha256" \
    --arg kernel_release "$kernel_release" --arg kernel_sha256 "$kernel_sha256" --arg initramfs_sha256 "$initramfs_sha256" '
    def optional: if . == "" then null else . end;
    {
        kind: "debian-ext4-v1",
        version: $version,
        source_url: (if $pinned then $url else null end),
        source_is_pinned_image: $pinned,
        source: $archive,
        source_sha512: $sha512,
        source_size_bytes: $size,
        source_trust: "HTTPS download plus the pinned SHA-512 only; no signature file was found in the source directory",
        root_partition: {start_sector: $start, sectors: $sectors, sector_size: $sector_size, type: $type},
        e2fsck_before_edits_exit: $fsck_before,
        edits: $edits,
        stage1_initramfs: {
            decision: "reuse the Alpine stage-1 initramfs and its kernel; the Debian kernel and initramfs are not used",
            included: ($initramfs_sha256 != "")
        },
        kernel_release: ($kernel_release | optional),
        kernel_sha256: ($kernel_sha256 | optional),
        initramfs_sha256: ($initramfs_sha256 | optional),
        disk_sha256: $disk_sha256,
        agent_sha256: $agent_sha256,
        boot_tested: false,
        identity_validation: false,
        identity_validation_reason: "the agent probes DHCP identity only through udhcpc, which this image lacks; see docs/debian-guest.md",
        services: ["systemd", "systemd-journald", "systemd-networkd", "serial-getty@ttyS1", "densevm-agent"],
        ssh: "sshd starts on the first connection; host keys come only from the agent after identity-set; configured, unverified",
        dhcp: "dhcpcd on eth0 with client identifier 00 + machine-id; configured, unverified",
        network: "restricted user networking; no shared target LAN"
    }' >metadata.json
rm -r work
chmod 444 disk.qcow2 metadata.json
[ -z "$stage1" ] || chmod 444 kernel initramfs.cpio
trap - EXIT
printf '%s\n' "$out"

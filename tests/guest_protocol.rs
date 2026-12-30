#[allow(dead_code)]
#[path = "../experiments/cow-memory/guest-init.rs"]
mod guest_init;

struct GuestRoot(std::path::PathBuf);

impl GuestRoot {
    fn new(name: &str, files: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("densevm-{name}-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for file in files {
            let path = root.join(file.trim_start_matches('/'));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        Self(root)
    }
}

impl Drop for GuestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn disk_target_is_the_probe_file_for_every_prepared_guest() {
    let alpine = GuestRoot::new(
        "disk-alpine",
        &["/etc/alpine-release", "/var/lib/densevm/disk-probe.bin"],
    );
    let debian = GuestRoot::new(
        "disk-debian",
        &["/etc/debian_version", "/var/lib/densevm/disk-probe.bin"],
    );
    for root in [&alpine, &debian] {
        assert_eq!(
            guest_init::disk_path(&root.0).unwrap(),
            "/var/lib/densevm/disk-probe.bin"
        );
    }
}

#[test]
fn disk_target_without_builder_evidence_is_an_error_not_the_raw_disk() {
    for (name, files) in [
        ("disk-no-files", &[][..]),
        ("disk-bare-debian", &["/etc/debian_version"][..]),
        ("disk-bare-alpine", &["/etc/alpine-release"][..]),
    ] {
        let root = GuestRoot::new(name, files);
        let error = guest_init::disk_path(&root.0).unwrap_err();
        assert!(error.to_string().contains("refusing to use /dev/vda"));
    }

    // A probe path that is a link to the disk must not be followed.
    let root = GuestRoot::new("disk-linked", &["/var/lib/densevm/other"]);
    std::os::unix::fs::symlink(
        root.0.join("var/lib/densevm/other"),
        root.0.join("var/lib/densevm/disk-probe.bin"),
    )
    .unwrap();
    assert!(guest_init::disk_path(&root.0).is_err());
}

#[test]
fn raw_disk_target_requires_the_synthetic_initramfs_marker() {
    let synthetic = GuestRoot::new("disk-synthetic", &["/densevm-raw-disk"]);
    assert_eq!(guest_init::disk_path(&synthetic.0).unwrap(), "/dev/vda");
    let both = GuestRoot::new(
        "disk-both",
        &["/densevm-raw-disk", "/var/lib/densevm/disk-probe.bin"],
    );
    assert_eq!(
        guest_init::disk_path(&both.0).unwrap(),
        "/var/lib/densevm/disk-probe.bin"
    );
}

#[test]
fn process_start_waits_until_the_command_line_is_visible() {
    use std::time::Duration;
    let root = GuestRoot::new("cmdline", &["cmdline"]);
    let cmdline = root.0.join("cmdline");
    let expected = guest_init::COUNTED_CMDLINE;
    // An empty file is what /proc shows while exec is still in progress.
    let error = guest_init::wait_for_cmdline(&cmdline, expected, Duration::from_millis(20))
        .expect_err("an empty command line must not count as started");
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);

    let writer = std::thread::spawn({
        let cmdline = cmdline.clone();
        move || {
            std::thread::sleep(Duration::from_millis(50));
            let staged = cmdline.with_extension("new");
            std::fs::write(&staged, expected).unwrap();
            std::fs::rename(staged, cmdline).unwrap();
        }
    });
    guest_init::wait_for_cmdline(&cmdline, expected, Duration::from_secs(10)).unwrap();
    assert_eq!(std::fs::read(&cmdline).unwrap(), expected);
    writer.join().unwrap();
}

#[test]
fn started_process_is_countable_at_once() {
    for _ in 0..20 {
        let mut child = guest_init::start_counted_process().unwrap();
        let cmdline = std::fs::read(format!("/proc/{}/cmdline", child.id()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(cmdline.unwrap(), guest_init::COUNTED_CMDLINE);
    }
}

#[test]
fn identity_and_network_setup_require_entropy_preparation() {
    let error = guest_init::identity_preparation_allowed(false).unwrap_err();
    assert!(error.contains("reseeded"));
    assert!(guest_init::identity_preparation_allowed(true).is_ok());
}

#[test]
fn shared_divergence_pages_are_deterministic_and_distinct_per_index() {
    const PAGES: usize = 32 * 256;
    let mut first = vec![0u8; PAGES * 4096];
    let mut second = vec![0xffu8; PAGES * 4096];
    guest_init::shared_ram_pages(&mut first, PAGES, 165).unwrap();
    guest_init::shared_ram_pages(&mut second, PAGES, 165).unwrap();
    assert!(first == second, "content must not depend on prior contents");

    let bodies: std::collections::HashSet<_> =
        first.chunks(4096).map(|page| page[1..].to_vec()).collect();
    assert_eq!(bodies.len(), PAGES);
    assert!(first.chunks(4096).all(|page| page[0] == 165));
}

#[test]
fn shared_divergence_marker_changes_only_byte_zero_of_each_page() {
    let mut a = vec![0u8; 4 * 4096];
    let mut b = a.clone();
    guest_init::shared_ram_pages(&mut a, 4, 165).unwrap();
    guest_init::shared_ram_pages(&mut b, 4, 166).unwrap();
    for (a, b) in a.chunks(4096).zip(b.chunks(4096)) {
        assert_eq!((a[0], b[0]), (165, 166));
        assert_eq!(a[1..], b[1..]);
    }
}

#[test]
fn shared_divergence_stays_inside_the_requested_pages() {
    let mut region = vec![0x5au8; 4 * 4096];
    guest_init::shared_ram_pages(&mut region, 0, 165).unwrap();
    assert!(region.iter().all(|byte| *byte == 0x5a));
    guest_init::shared_ram_pages(&mut region, 2, 165).unwrap();
    assert!(region[2 * 4096..].iter().all(|byte| *byte == 0x5a));
    let before = region.clone();
    assert!(guest_init::shared_ram_pages(&mut region, 5, 165).is_err());
    assert!(guest_init::shared_ram_pages(&mut region, usize::MAX, 165).is_err());
    assert!(region == before);
}

#[test]
fn extracts_dhcp_client_identifier_only_from_client_discover_packets() {
    let identifier = [0x00, 0x91, 0x82, 0x73, 0x64];
    let frame = dhcp_frame(68, 67, Some(&identifier));
    assert_eq!(
        guest_init::dhcpv4_client_identifier(&frame),
        Some(identifier.to_vec())
    );

    let reply = dhcp_frame(67, 68, Some(&identifier));
    assert_eq!(guest_init::dhcpv4_client_identifier(&reply), None);
    let missing = dhcp_frame(68, 67, None);
    assert_eq!(guest_init::dhcpv4_client_identifier(&missing), None);
}

#[test]
fn rejects_dhcp_frames_with_inconsistent_ip_and_udp_lengths() {
    let identifier = [0x00, 0x91, 0x82, 0x73, 0x64];
    let frame = dhcp_frame(68, 67, Some(&identifier));

    let mut truncated = frame.clone();
    truncated.pop();
    assert_eq!(guest_init::dhcpv4_client_identifier(&truncated), None);

    let mut short_ip_payload = frame.clone();
    short_ip_payload[16..18].copy_from_slice(&(20u16 + 8 + 239).to_be_bytes());
    assert_eq!(
        guest_init::dhcpv4_client_identifier(&short_ip_payload),
        None
    );

    let mut oversized_udp_payload = frame;
    let udp_len = u16::from_be_bytes([oversized_udp_payload[38], oversized_udp_payload[39]]);
    oversized_udp_payload[38..40].copy_from_slice(&(udp_len + 1).to_be_bytes());
    assert_eq!(
        guest_init::dhcpv4_client_identifier(&oversized_udp_payload),
        None
    );

    let mut trailing_ip_payload = dhcp_frame(68, 67, Some(&identifier));
    let ip_len = u16::from_be_bytes([trailing_ip_payload[16], trailing_ip_payload[17]]);
    trailing_ip_payload.push(0);
    trailing_ip_payload[16..18].copy_from_slice(&(ip_len + 1).to_be_bytes());
    assert_eq!(
        guest_init::dhcpv4_client_identifier(&trailing_ip_payload),
        None
    );
}

#[test]
fn rejects_reserved_and_fragmented_ipv4_dhcp_frames() {
    let identifier = [0x00, 0x91, 0x82, 0x73, 0x64];
    for fragment_flags in [0x8000u16, 0x2000, 0x0001] {
        let mut frame = dhcp_frame(68, 67, Some(&identifier));
        frame[20..22].copy_from_slice(&fragment_flags.to_be_bytes());

        assert_eq!(
            guest_init::dhcpv4_client_identifier(&frame),
            None,
            "must reject IPv4 flags/offset {fragment_flags:#06x}"
        );
    }
}

#[test]
fn accepts_ipv4_header_options_and_df_dhcp_packets() {
    let identifier = [0x00, 0x91, 0x82, 0x73, 0x64];
    let mut frame = dhcp_frame(68, 67, Some(&identifier));
    frame.splice(34..34, [1, 1, 0, 0]);
    frame[14] = 0x46;
    let ip_length = (frame.len() - 14) as u16;
    frame[16..18].copy_from_slice(&ip_length.to_be_bytes());
    frame[20..22].copy_from_slice(&0x4000u16.to_be_bytes());

    assert_eq!(
        guest_init::dhcpv4_client_identifier(&frame),
        Some(identifier.to_vec())
    );
}

#[test]
fn rejects_a_truncated_dhcp_client_identifier_option() {
    let identifier = [0x00, 0x91, 0x82, 0x73, 0x64];
    let mut frame = dhcp_frame(68, 67, Some(&identifier));
    let client_id_length_offset = 14 + 20 + 8 + 240 + 3 + 1;
    frame[client_id_length_offset] = 255;

    assert_eq!(guest_init::dhcpv4_client_identifier(&frame), None);
}

#[test]
fn derives_a_stable_dhcp_client_identifier_from_each_machine_id() {
    let identifier = "00000000000000000000000000000001";
    let client_id = guest_init::machine_id_client_identifier(identifier).unwrap();
    assert_eq!(client_id.len(), 17);
    assert_eq!(client_id[0], 0);
    assert_eq!(client_id[16], 1);
    assert!(guest_init::machine_id_client_identifier("not-a-machine-id").is_err());
}

#[test]
fn counts_vmgenid_triggered_kernel_rng_reseed_messages() {
    let log = "[    1.0] crng reseeded due to virtual machine fork\n[    2.0] unrelated message\n[    3.0] crng reseeded due to virtual machine fork\n";
    assert_eq!(guest_init::vmgenid_reseed_event_count(log), 2);
    assert_eq!(guest_init::vmgenid_reseed_event_count("no fork event\n"), 0);
}

#[test]
fn sums_guest_local_timer_interrupt_counts() {
    let interrupts = "           CPU0       CPU1\nLOC:        123        124   Local timer interrupts\nRES:          3          4   Rescheduling interrupts\n";
    assert_eq!(
        guest_init::local_timer_interrupt_count(interrupts),
        Some(247)
    );
    assert_eq!(
        guest_init::local_timer_interrupt_counts(interrupts),
        Some(vec![123, 124])
    );
    assert_eq!(
        guest_init::local_timer_interrupt_count("no LOC row\n"),
        None
    );
}

#[test]
fn sums_guest_non_maskable_interrupt_counts() {
    let interrupts = "           CPU0       CPU1\nNMI:          2          3   Non-maskable interrupts\nLOC:        123        124   Local timer interrupts\n";
    assert_eq!(
        guest_init::non_maskable_interrupt_count(interrupts),
        Some(5)
    );
    assert_eq!(
        guest_init::non_maskable_interrupt_count("no NMI row\n"),
        None
    );
}

#[test]
fn sums_only_the_guest_ps2_keyboard_interrupt_counters() {
    let interrupts = "           CPU0       CPU1\n  1:         12          8   IO-APIC   1-edge      i8042\n  9:          4          3   IO-APIC   9-fasteoi   acpi\n";
    assert_eq!(
        guest_init::ps2_keyboard_interrupt_count(interrupts),
        Some(20)
    );
    assert_eq!(
        guest_init::ps2_keyboard_interrupt_count("  9: 4 3 IO-APIC 9-fasteoi acpi\n"),
        None
    );
}

#[test]
fn parses_guest_rtc_epoch_seconds() {
    assert_eq!(
        guest_init::rtc_epoch_seconds("1792822284\n"),
        Some(1_792_822_284)
    );
    assert_eq!(guest_init::rtc_epoch_seconds("not available\n"), None);
}

#[test]
fn sets_and_restores_the_current_userspace_gs_base() {
    let original = guest_init::user_gs_base().unwrap();
    let probe = 0x12345000;
    guest_init::set_user_gs_base(probe).unwrap();
    assert_eq!(guest_init::user_gs_base().unwrap(), probe);
    guest_init::set_user_gs_base(original).unwrap();
    assert_eq!(guest_init::user_gs_base().unwrap(), original);
}

#[test]
fn rolls_rtc_alarm_time_forward_across_minute_and_day_boundaries() {
    assert_eq!(guest_init::rtc_alarm_time_after(12, 34, 56, 5), (12, 35, 1));
    assert_eq!(guest_init::rtc_alarm_time_after(23, 59, 58, 5), (0, 0, 3));
}

#[test]
fn formats_guest_rtc_time_for_alarm_diagnostics() {
    assert_eq!(guest_init::rtc_time_of_day(7, 3, 9), "07:03:09");
}

#[test]
fn extracts_rtc_alarm_enabled_and_pending_driver_fields() {
    assert_eq!(
        guest_init::rtc_alarm_driver_status(
            "rtc_time : 07:59:00\nalarm_IRQ : yes\nalrm_pending : no\n24hr : yes\n"
        ),
        "alarm_IRQ : yes; alrm_pending : no"
    );
    assert_eq!(
        guest_init::rtc_alarm_driver_flags("alarm_IRQ : yes\nalrm_pending : no\n"),
        (Some(true), Some(false))
    );
    assert_eq!(
        guest_init::rtc_alarm_driver_flags("alarm_IRQ : unknown\n"),
        (None, None)
    );
}

#[test]
fn parses_rtc_interrupt_counts_and_keeps_missing_counter_unknown() {
    assert_eq!(
        guest_init::rtc_interrupt_count("           CPU0 CPU1\n  8: 2 3 IO-APIC 8-edge rtc0\n"),
        Some(5)
    );
    assert_eq!(
        guest_init::rtc_interrupt_count("NMI: 2 3 Non-maskable interrupts\n"),
        None
    );
}

fn process_names(names: &[&str]) -> std::collections::HashSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn alpine_services_reply_keeps_its_exact_format() {
    assert_eq!(
        guest_init::services_reply(
            false,
            "init",
            &process_names(&["init", "syslogd", "crond", "getty"])
        ),
        "SERVICES init=true syslogd=true crond=true getty=true"
    );
    assert_eq!(
        guest_init::services_reply(false, "systemd", &process_names(&["agetty", "crond"])),
        "SERVICES init=false syslogd=false crond=true getty=false"
    );
}

#[test]
fn debian_services_reply_matches_the_host_contract() {
    let running = ["systemd", "systemd-journal", "systemd-network", "agetty"];
    assert_eq!(
        guest_init::services_reply(true, "systemd", &process_names(&running)),
        "SERVICES systemd=true journald=true networkd=true getty=true"
    );
    assert_eq!(
        guest_init::services_reply(true, "init", &process_names(&["getty"])),
        "SERVICES systemd=false journald=false networkd=false getty=false"
    );
}

#[test]
fn guest_tools_prefer_busybox_and_fall_back_to_standalone_programs() {
    let alpine = GuestRoot::new("tools-alpine", &["/bin/busybox", "/sbin/ip"]);
    let debian = GuestRoot::new("tools-debian", &["/usr/bin/ip", "/usr/bin/dmesg"]);
    for tool in ["ip", "dmesg", "udhcpc"] {
        assert_eq!(
            guest_init::guest_tool_argv(&alpine.0, tool).unwrap(),
            ["/bin/busybox", tool]
        );
    }
    assert_eq!(
        guest_init::guest_tool_argv(&debian.0, "ip").unwrap(),
        ["/usr/bin/ip"]
    );
    assert_eq!(
        guest_init::guest_tool_argv(&debian.0, "dmesg").unwrap(),
        ["/usr/bin/dmesg"]
    );
    let error = guest_init::guest_tool_argv(&debian.0, "udhcpc").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

const CLIENT_ID_HEX: &str = "000123456789abcdef0123456789abcdef";
const DHCP_SCRIPT: &str = "/var/lib/densevm/dhcp-noop.sh";

fn client_id() -> Vec<u8> {
    guest_init::machine_id_client_identifier(&CLIENT_ID_HEX[2..]).unwrap()
}

// The literals in this test are the udhcpc command and replies of commit
// 124dc0f, before the dhcpcd fallback existed. Alpine guests must keep them.
#[test]
fn alpine_udhcpc_command_and_replies_are_pinned() {
    // dhcpcd is present too: it must not displace udhcpc.
    let alpine = GuestRoot::new("dhcp-alpine", &["/bin/busybox", "/sbin/dhcpcd"]);
    let (client, argv) =
        guest_init::dhcp_client_argv(&alpine.0, &client_id(), DHCP_SCRIPT).unwrap();
    assert_eq!(client, guest_init::DhcpClient::Udhcpc);
    assert_eq!(
        argv.join(" "),
        "/bin/busybox udhcpc -i eth0 -f -n -q -t 1 -T 2 \
         -x 0x3d:000123456789abcdef0123456789abcdef -s /var/lib/densevm/dhcp-noop.sh"
    );
    assert_eq!(argv.len(), 15);

    let reply = |success, stderr, captured| {
        guest_init::dhcp_identity_reply(client, success, stderr, captured, CLIENT_ID_HEX)
            .map_err(|error| error.to_string())
    };
    assert_eq!(
        reply(true, "", Ok(true)).unwrap(),
        "DHCP-IDENTITY VERIFIED 000123456789abcdef0123456789abcdef"
    );
    assert_eq!(
        reply(
            false,
            "udhcpc: started\nudhcpc: no lease, failing\n",
            Ok(true)
        )
        .unwrap_err(),
        "BusyBox udhcpc did not obtain a lease: udhcpc: started\nudhcpc: no lease, failing\n"
    );
    assert_eq!(
        reply(true, "", Ok(false)).unwrap_err(),
        "DHCP packet did not contain the clone machine-id client identifier"
    );
    assert_eq!(
        reply(true, "", Err(std::io::Error::other("recv"))).unwrap_err(),
        "recv"
    );
}

#[test]
fn dhcpcd_is_used_only_without_udhcpc() {
    let debian = GuestRoot::new("dhcp-debian", &["/usr/sbin/dhcpcd"]);
    let (client, argv) =
        guest_init::dhcp_client_argv(&debian.0, &client_id(), DHCP_SCRIPT).unwrap();
    assert_eq!(client, guest_init::DhcpClient::Dhcpcd);
    assert_eq!(
        argv.join(" "),
        "/usr/sbin/dhcpcd --oneshot --noipv6 --noipv4ll --noarp --timeout 8 \
         --script /var/lib/densevm/dhcp-noop.sh \
         --clientid=00:01:23:45:67:89:ab:cd:ef:01:23:45:67:89:ab:cd:ef eth0"
    );

    let both = GuestRoot::new("dhcp-both", &["/usr/sbin/dhcpcd", "/usr/sbin/udhcpc"]);
    let (client, argv) = guest_init::dhcp_client_argv(&both.0, &client_id(), DHCP_SCRIPT).unwrap();
    assert_eq!(client, guest_init::DhcpClient::Udhcpc);
    assert_eq!(argv[0], "/usr/sbin/udhcpc");

    let neither = GuestRoot::new("dhcp-neither", &[]);
    let error = guest_init::dhcp_client_argv(&neither.0, &client_id(), DHCP_SCRIPT).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(error.to_string().contains("udhcpc"));
}

#[test]
fn dhcpcd_reply_needs_a_lease_line_and_the_captured_identifier() {
    let reply = |success, stderr, captured| {
        let client = guest_init::DhcpClient::Dhcpcd;
        guest_init::dhcp_identity_reply(client, success, stderr, captured, CLIENT_ID_HEX)
            .map_err(|error| error.to_string())
    };
    let leased = "dhcpcd-10.1.0 starting\neth0: leased 10.0.2.15 for 86400 seconds\n";
    assert_eq!(
        reply(true, leased, Ok(true)).unwrap(),
        "DHCP-IDENTITY VERIFIED 000123456789abcdef0123456789abcdef"
    );
    assert_eq!(
        reply(true, leased, Ok(false)).unwrap_err(),
        "DHCP packet did not contain the clone machine-id client identifier"
    );
    // A dhcpcd that hands its arguments to a running one exits 0, no lease.
    assert_eq!(
        reply(true, "sending commands to dhcpcd process\n", Ok(true)).unwrap_err(),
        "dhcpcd did not obtain a lease: sending commands to dhcpcd process"
    );
    assert_eq!(
        reply(
            false,
            "eth0: soliciting a DHCP lease\ntimed out\n",
            Ok(true)
        )
        .unwrap_err(),
        "dhcpcd did not obtain a lease: eth0: soliciting a DHCP lease; timed out"
    );
}

fn dhcp_frame(source_port: u16, destination_port: u16, client_id: Option<&[u8]>) -> Vec<u8> {
    let mut dhcp = vec![0u8; 240];
    dhcp[0] = 1;
    dhcp[236..240].copy_from_slice(&[99, 130, 83, 99]);
    dhcp.extend_from_slice(&[53, 1, 1]);
    if let Some(client_id) = client_id {
        dhcp.extend_from_slice(&[61, client_id.len() as u8]);
        dhcp.extend_from_slice(client_id);
    }
    dhcp.push(255);

    let ip_length = 20 + 8 + dhcp.len();
    let mut frame = vec![0u8; 14 + ip_length];
    frame[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
    frame[14] = 0x45;
    frame[16..18].copy_from_slice(&(ip_length as u16).to_be_bytes());
    frame[23] = 17;
    frame[34..36].copy_from_slice(&source_port.to_be_bytes());
    frame[36..38].copy_from_slice(&destination_port.to_be_bytes());
    frame[38..40].copy_from_slice(&((8 + dhcp.len()) as u16).to_be_bytes());
    frame[42..].copy_from_slice(&dhcp);
    frame
}

#[test]
fn ssh_offered_fingerprints_are_sorted_and_comma_joined() {
    let listing = "256 SHA256:zeta 127.0.0.1 (ECDSA)\n\
                   3072 SHA256:alpha 127.0.0.1 (RSA)\n\
                   256 SHA256:mid 127.0.0.1 (ED25519)\n";
    assert_eq!(
        guest_init::ssh_fingerprints(listing).unwrap(),
        "SHA256:alpha,SHA256:mid,SHA256:zeta"
    );
}

#[test]
fn ssh_offered_listing_without_a_fingerprint_is_an_error() {
    let error = guest_init::ssh_fingerprints("").unwrap_err();
    assert_eq!(
        error.to_string(),
        "ssh-keygen returned no SHA256 fingerprint"
    );
}

#[test]
fn ssh_offered_line_without_a_sha256_field_is_not_counted() {
    let listing = "256 MD5:00:11 127.0.0.1 (ECDSA)\n\
                   256 SHA256:only 127.0.0.1 (ED25519)\n\
                   garbage line\n";
    assert_eq!(
        guest_init::ssh_fingerprints(listing).unwrap(),
        "SHA256:only"
    );
}

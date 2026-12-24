use densevm::metrics::{
    MemoryTotals, estimate_ram_pages, parse_cgroup_memory, parse_ksm_stat, parse_smaps_for_path,
    parse_smaps_rollup, parse_tcg_translation_events, ram_mapping_report,
};

#[test]
fn counts_translation_block_trace_events_and_rejects_missing_events() {
    let trace = "translate_block tb:0x1, pc:0xfffffff0, tb_code:0x2\nexec_tb tb:0x1\ntranslate_block tb:0x3, pc:0xfe05b, tb_code:0x4\n";
    assert_eq!(parse_tcg_translation_events(trace).unwrap(), 2);
    assert!(parse_tcg_translation_events("exec_tb tb:0x1\n").is_err());
}

#[test]
fn parses_resident_shared_and_private_kib() {
    let sample = "Rss:                 120 kB\nPss:                  70 kB\nShared_Clean:         40 kB\nShared_Dirty:         20 kB\nPrivate_Clean:        10 kB\nPrivate_Dirty:        50 kB\nKSM:                   8 kB\n";
    let got = parse_smaps_rollup(sample).unwrap();
    assert_eq!(
        got,
        MemoryTotals {
            rss_kib: 120,
            pss_kib: 70,
            shared_clean_kib: 40,
            shared_dirty_kib: 20,
            private_clean_kib: 10,
            private_dirty_kib: 50,
            ksm_kib: Some(8),
        }
    );
}

#[test]
fn estimates_shared_and_private_ram_pages_from_smaps_totals() {
    let totals = MemoryTotals {
        rss_kib: 128,
        pss_kib: 80,
        shared_clean_kib: 48,
        shared_dirty_kib: 16,
        private_clean_kib: 32,
        private_dirty_kib: 32,
        ksm_kib: Some(12),
    };
    let pages = estimate_ram_pages(&totals, 4096).unwrap();
    assert_eq!(pages["page_size_bytes"], 4096);
    assert_eq!(pages["resident_pages_estimate"], 32);
    assert_eq!(pages["shared_pages_estimate"], 16);
    assert_eq!(pages["private_pages_estimate"], 16);
    assert_eq!(pages["private_dirty_pages_estimate"], 8);
    assert!(estimate_ram_pages(&totals, 0).is_err());
}

#[test]
fn reports_kib_totals_and_page_estimates_together_for_a_ram_mapping() {
    let totals = MemoryTotals {
        rss_kib: 128,
        pss_kib: 80,
        shared_clean_kib: 48,
        shared_dirty_kib: 16,
        private_clean_kib: 32,
        private_dirty_kib: 32,
        ksm_kib: Some(12),
    };
    let report = ram_mapping_report(&totals, 4096).unwrap();
    assert_eq!(report["private_dirty_kib"], 32);
    assert_eq!(report["page_estimates"]["shared_pages_estimate"], 16);
    assert_eq!(report["page_estimates"]["private_dirty_pages_estimate"], 8);
    assert_eq!(report["page_estimates"]["ksm_pages_estimate"], 3);
}

#[test]
fn missing_ksm_accounting_stays_unknown_and_malformed_values_fail() {
    let sample = "Rss: 4 kB\nPss: 4 kB\nShared_Clean: 0 kB\nShared_Dirty: 0 kB\nPrivate_Clean: 0 kB\nPrivate_Dirty: 4 kB\n";
    assert_eq!(parse_smaps_rollup(sample).unwrap().ksm_kib, None);
    assert!(parse_smaps_rollup(&format!("{sample}KSM: nope kB\n")).is_err());
}

#[test]
fn parses_per_process_ksm_status_without_discarding_future_fields() {
    let status = parse_ksm_stat(
        "ksm_rmap_items 128\nksm_zero_pages 3\nksm_merging_pages 24\nksm_process_profit -4096\nksm_merge_any: yes\nksm_mergeable: no\nfuture_counter 19\n",
    )
    .unwrap();
    assert_eq!(status["ksm_rmap_items"], 128);
    assert_eq!(status["ksm_merging_pages"], 24);
    assert_eq!(status["ksm_process_profit"], -4096);
    assert_eq!(status["ksm_merge_any"], true);
    assert_eq!(status["ksm_mergeable"], false);
    assert_eq!(status["future_counter"], 19);
    assert!(parse_ksm_stat("ksm_rmap_items 1\nksm_rmap_items 2\n").is_err());
    assert!(parse_ksm_stat("ksm_rmap_items\n").is_err());
    assert!(parse_ksm_stat("ksm_merging_pages invalid\n").is_err());
    assert!(parse_ksm_stat("ksm_mergeable maybe\n").is_err());
}

#[test]
fn rejects_missing_pss_instead_of_reporting_zero() {
    assert!(parse_smaps_rollup("Rss: 120 kB\n").is_err());
}

#[test]
fn sums_only_the_template_ram_file_mappings() {
    let sample = "1000-2000 rw-p 00000000 00:00 0 /tmp/memory.img\nRss: 40 kB\nPss: 20 kB\nShared_Clean: 30 kB\nShared_Dirty: 0 kB\nPrivate_Clean: 0 kB\nPrivate_Dirty: 10 kB\nKSM: 4 kB\n2000-3000 rw-p 00000000 00:00 0 [heap]\nRss: 90 kB\nPss: 90 kB\nShared_Clean: 0 kB\nShared_Dirty: 0 kB\nPrivate_Clean: 0 kB\nPrivate_Dirty: 90 kB\nKSM: 32 kB\n3000-4000 rw-p 00000000 00:00 0 /tmp/memory.img\nRss: 20 kB\nPss: 10 kB\nShared_Clean: 20 kB\nShared_Dirty: 0 kB\nPrivate_Clean: 0 kB\nPrivate_Dirty: 0 kB\nKSM: 8 kB\n";
    assert_eq!(
        parse_smaps_for_path(sample, "/tmp/memory.img").unwrap(),
        MemoryTotals {
            rss_kib: 60,
            pss_kib: 30,
            shared_clean_kib: 50,
            shared_dirty_kib: 0,
            private_clean_kib: 0,
            private_dirty_kib: 10,
            ksm_kib: Some(12),
        }
    );
    assert!(parse_smaps_for_path(sample, "/tmp/absent.img").is_err());
}

#[test]
fn supports_paths_with_spaces_and_rejects_shared_or_readonly_clone_mappings() {
    let sample = "1000-2000 rw-p 00000000 00:00 0 /tmp/a b.img\nRss: 4 kB\nPss: 4 kB\nShared_Clean: 0 kB\nShared_Dirty: 0 kB\nPrivate_Clean: 0 kB\nPrivate_Dirty: 4 kB\n";
    assert_eq!(
        parse_smaps_for_path(sample, "/tmp/a b.img")
            .unwrap()
            .pss_kib,
        4
    );
    assert!(densevm::metrics::verify_private_ram_mapping(sample, "/tmp/a b.img").is_ok());
    assert!(
        densevm::metrics::verify_private_ram_mapping(
            &sample.replace("rw-p", "rw-s"),
            "/tmp/a b.img"
        )
        .is_err()
    );
    assert!(
        densevm::metrics::verify_private_ram_mapping(
            &sample.replace("rw-p", "r--p"),
            "/tmp/a b.img"
        )
        .is_err()
    );
}

#[test]
fn parses_cgroup_v2_current_and_kernel_memory_breakdown() {
    let memory = parse_cgroup_memory(
        "1048576\n",
        "anon 500000\nfile 300000\nkernel 248576\npagetables 32768\nsec_pagetables 8192\nkernel_stack 4096\nslab 8192\npgfault 41\npgmajfault 3\n",
    )
    .unwrap();
    assert_eq!(memory["current_bytes"], 1_048_576);
    assert!(memory.get("memory_stat_bytes").is_none());
    assert_eq!(memory["memory_stat"]["kernel"], 248_576);
    assert_eq!(memory["memory_stat"]["pagetables"], 32_768);
    assert_eq!(memory["memory_stat"]["sec_pagetables"], 8_192);
    assert_eq!(memory["memory_stat"]["pgfault"], 41);
    assert_eq!(memory["memory_stat"]["pgmajfault"], 3);
}

#[test]
fn rejects_incomplete_or_malformed_cgroup_memory_samples() {
    assert!(parse_cgroup_memory("not a number", "kernel 1\n").is_err());
    assert!(parse_cgroup_memory("1", "kernel invalid\n").is_err());
    assert!(parse_cgroup_memory("1", "").is_err());
}

use densevm::report::summarize;
use serde_json::{Value, json};

fn memory(pss: u64) -> Value {
    json!({"pss_kib":pss,"rss_kib":pss+10,"private_clean_kib":0,"private_dirty_kib":20,"shared_clean_kib":10,"shared_dirty_kib":0})
}

fn result() -> Value {
    json!({"guest_ram_mib":256,"baseline":{"count":2,"vms":[{"memory":memory(1000)},{"memory":memory(1000)}]},"clones":{"count":2},"snapshots":{
        "before_divergence":{"template_file_resident_bytes":1024,"clones":[{"memory":memory(500),"ram_mapping":memory(100)},{"memory":memory(500),"ram_mapping":memory(100)}]},
        "after_divergence":{"template_file_resident_bytes":1024,"clones":[{"memory":memory(600),"ram_mapping":memory(200)},{"memory":memory(600),"ram_mapping":memory(200)}]}
    }})
}

#[test]
fn reports_measured_pss_and_a_separately_labeled_cache_upper_bound() {
    let report = summarize(&result()).unwrap();
    assert_eq!(report["baseline_process_pss_kib"], 2000);
    assert!(report["baseline_ksm"]["process_ksm_kib"].is_null());
    assert_eq!(report["before_divergence"]["process_pss_kib"], 1000);
    assert_eq!(report["after_divergence"]["process_pss_kib"], 1200);
    assert_eq!(
        report["before_divergence"]["process_pss_plus_full_template_cache_kib"],
        1001
    );
    assert_eq!(report["before_divergence"]["process_private_kib"], 40);
    assert!(report["before_divergence"]["ksm"]["process_ksm_kib"].is_null());
    assert_eq!(
        report["before_divergence"]["template_ram_mapping"]["pss_kib"],
        200
    );
    assert_eq!(
        report["before_divergence"]["template_ram_mapping"]["shared_mapped_kib"],
        20
    );
    assert_eq!(
        report["after_divergence"]["template_ram_mapping"]["private_kib"],
        40
    );
    assert_eq!(report["configured_guest_ram_kib"], 512 * 1024);
    assert_eq!(
        report["cgroup_memory"]["baseline"]["status"],
        "not-recorded"
    );
}

#[test]
fn reports_divergence_content_and_settle_only_when_recorded() {
    let mut data = result();
    let report = summarize(&data).unwrap();
    assert!(report["divergence_content"].is_null());
    assert!(report["settle_secs"].is_null());

    data["divergence_content"] = json!("shared");
    data["settle_secs"] = json!(30);
    let report = summarize(&data).unwrap();
    assert_eq!(report["divergence_content"], "shared");
    assert_eq!(report["settle_secs"], 30);
}

#[test]
fn reports_optional_baseline_ksm_metrics() {
    let mut data = result();
    for (index, vm) in data["baseline"]["vms"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        vm["memory"]["ksm_kib"] = json!((index as u64 + 1) * 4);
        vm["ksm_stat"] = json!({
            "status":"available",
            "fields":{
                "ksm_rmap_items":index as u64 + 2,
                "ksm_merging_pages":index as u64 + 1,
                "ksm_zero_pages":0,
                "ksm_process_profit":-4096,
                "ksm_mergeable":index == 0,
                "ksm_merge_any":false
            }
        });
    }
    let report = summarize(&data).unwrap();
    assert_eq!(report["baseline_ksm"]["process_ksm_kib"], 12);
    assert_eq!(report["baseline_ksm"]["process_ksm_rmap_items"], 5);
    assert_eq!(report["baseline_ksm"]["process_ksm_mergeable_vm_count"], 1);
    assert_eq!(report["baseline_ksm"]["process_ksm_profit_bytes"], -8192);
}

#[test]
fn preserves_optional_mapping_and_process_ksm_accounting() {
    let mut data = result();
    for (phase, first_pages, second_pages) in
        [("before_divergence", 3, 5), ("after_divergence", 7, 11)]
    {
        for (index, pages) in [first_pages, second_pages].into_iter().enumerate() {
            let clone = &mut data["snapshots"][phase]["clones"][index];
            clone["memory"]["ksm_kib"] = json!(pages * 4);
            clone["ram_mapping"]["ksm_kib"] = json!(pages * 2);
            clone["ksm_stat"] = json!({
                "status":"available",
                "fields":{
                    "ksm_merging_pages":pages,
                    "ksm_rmap_items":pages + 10,
                    "ksm_zero_pages":index as u64,
                    "ksm_process_profit":(pages as i64 * 4096) - 8192,
                    "ksm_mergeable":index == 0,
                    "ksm_merge_any":index == 1
                }
            });
        }
    }

    let report = summarize(&data).unwrap();
    assert_eq!(report["before_divergence"]["ksm"]["process_ksm_kib"], 32);
    assert_eq!(
        report["before_divergence"]["ksm"]["template_ram_mapping_ksm_kib"],
        16
    );
    assert_eq!(
        report["before_divergence"]["ksm"]["process_ksm_merging_pages"],
        8
    );
    assert_eq!(
        report["before_divergence"]["ksm"]["process_ksm_rmap_items"],
        28
    );
    assert_eq!(
        report["after_divergence"]["ksm"]["process_ksm_zero_pages"],
        1
    );
    assert_eq!(
        report["before_divergence"]["ksm"]["process_ksm_mergeable_clone_count"],
        1
    );
    assert_eq!(
        report["before_divergence"]["ksm"]["process_ksm_merge_any_clone_count"],
        1
    );
}

#[test]
fn preserves_cgroup_memory_samples_for_baseline_and_clone_snapshots() {
    let mut data = result();
    data["baseline"]["cgroup_memory_at_measurement"] = json!({
        "status":"measured",
        "current_bytes":1_900_000,
        "memory_stat":{"anon":1_500_000,"kernel":100_000},
        "memory_peak_bytes":2_000_000,
        "memory_events":{"max":1,"oom":0,"oom_kill":0}
    });
    data["snapshots"]["before_divergence"]["cgroup_memory"] = json!({
        "status":"measured",
        "current_bytes":900_000,
        "memory_stat":{"anon":400_000,"file":450_000,"kernel":50_000}
    });
    data["snapshots"]["after_divergence"]["cgroup_memory"] = json!({
        "status":"unavailable",
        "reason":"scope was removed"
    });

    let report = summarize(&data).unwrap();

    assert_eq!(
        report["cgroup_memory"]["baseline"]["current_bytes"],
        1_900_000
    );
    assert_eq!(
        report["cgroup_memory"]["baseline"]["memory_stat"]["kernel"],
        100_000
    );
    assert_eq!(
        report["cgroup_memory"]["baseline"]["memory_peak_bytes"],
        2_000_000
    );
    assert_eq!(
        report["cgroup_memory"]["baseline"]["memory_events"]["max"],
        1
    );
    assert_eq!(
        report["cgroup_memory"]["clones_before_divergence"]["current_bytes"],
        900_000
    );
    assert_eq!(
        report["cgroup_memory"]["clones_after_divergence"]["status"],
        "unavailable"
    );
}

#[test]
fn missing_measurements_are_errors_and_counts_must_match() {
    let mut data = result();
    data["snapshots"]["before_divergence"]["clones"][0]["memory"]
        .as_object_mut()
        .unwrap()
        .remove("pss_kib");
    assert!(summarize(&data).is_err());
    let mut data = result();
    data["clones"]["count"] = json!(8);
    assert!(summarize(&data).is_err());
}

use super::*;
use proptest::prelude::*;
use std::fs;

const HEADER: &str = "uid: 300000 576000 1708800 300000 652800 1939200";

fn little() -> Vec<u32> {
    vec![300_000, 576_000, 1_708_800]
}

fn big() -> Vec<u32> {
    vec![300_000, 652_800, 1_939_200]
}

#[test]
fn parses_both_clusters_and_ranks_the_top_frequency() {
    let text = format!("{HEADER}\n1000: 10 90 0 5 95 0\n1001: 1 2 3 4 5 6\n");
    let rows = parse(&text, &little(), &big());
    assert_eq!(rows.len(), 2);
    let a = &rows[0];
    assert_eq!(a.uid, 1000);
    assert_eq!(a.little_ticks, 100);
    assert_eq!(a.big_ticks, 100);
    assert_eq!(a.total_ticks, 200);
    assert_eq!(a.top_khz, 652_800);
    assert_eq!(a.top_pct, 47.5);
    assert_eq!(a.little[1].pct, 90.0);
    assert_eq!(a.big[1].ticks, 95);
}

#[test]
fn a_header_that_does_not_match_the_policy_lists_splits_at_the_second_lowest_opp() {
    let header = "uid: 300000 576000 300000 652800";
    let text = format!("{header}\n7: 10 20 30 40\n");
    let rows = parse(&text, &[300_000, 576_000, 1_708_800], &[]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].little_ticks, 30);
    assert_eq!(rows[0].big_ticks, 70);
}

#[test]
fn malformed_rows_are_skipped_not_panicked() {
    let text = format!("{HEADER}\nnot-a-uid: 1 2 3 4 5 6\n\n1000: 1 2\n");
    let rows = parse(&text, &little(), &big());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].uid, 1000);
    assert_eq!(rows[0].little_ticks, 3);
    assert_eq!(rows[0].big_ticks, 0);
}

#[test]
fn read_populates_rows_and_sorts_by_total() {
    let root = std::env::temp_dir().join(format!("surya-uid-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let p0 = root.join("sys/devices/system/cpu/cpufreq/policy0");
    let p6 = root.join("sys/devices/system/cpu/cpufreq/policy6");
    fs::create_dir_all(&p0).unwrap();
    fs::create_dir_all(&p6).unwrap();
    fs::write(
        p0.join("scaling_available_frequencies"),
        "300000 576000 1708800",
    )
    .unwrap();
    fs::write(
        p6.join("scaling_available_frequencies"),
        "300000 652800 1939200",
    )
    .unwrap();
    let proc = root.join("proc");
    fs::create_dir_all(&proc).unwrap();
    fs::write(
        proc.join("uid_time_in_state"),
        format!("{HEADER}\n1000: 10 90 0 5 95 0\n1001: 1 2 3 4 5 6\n"),
    )
    .unwrap();

    let snap = read(&root);
    assert_eq!(snap.little_freqs, little());
    assert_eq!(snap.big_freqs, big());
    assert_eq!(snap.rows.len(), 2);
    assert_eq!(snap.rows[0].uid, 1000);
    assert!(snap.rows[0].total_ticks > snap.rows[1].total_ticks);
    let _ = fs::remove_dir_all(&root);
}

proptest! {
    #[test]
    fn uid_parser_never_panics(header in ".*", rows in ".*") {
        let text = format!("{header}\n{rows}");
        let _ = parse(&text, &little(), &big());
    }
}

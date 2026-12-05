use super::*;
use proptest::prelude::*;
use std::fs;
use std::time::Instant;

const SAMPLE: &str = "\
          surya-prof-1234 [001] .... 100.000000: cpu_frequency_limits: min=1248000 max=1708800 cpu_id=0
   perf@2.2-servic-1051 [002] .... 101.500000: cpu_frequency_limits: min=0 max=1708800 cpu_id=0
";

#[test]
fn attributes_writers_and_counts_the_high_interval() {
    let t = parse(SAMPLE, 30);
    assert_eq!(t.events, 2);
    assert_eq!(t.transitions, 1);
    assert_eq!(t.high_ms, 1500);
    assert_eq!(t.low_ms, 0);
    assert_eq!(t.writers.len(), 2);
    assert_eq!(t.writers[0].comm, "perf@2.2-servic");
    assert_eq!(t.writers[0].pid, 1051);
    assert_eq!(t.writers[0].events, 1);
    let first = &t.timeline[0];
    assert_eq!(first.comm, "surya-prof");
    assert_eq!(first.pid, 1234);
    assert_eq!(first.min_khz, 1_248_000);
    assert_eq!(first.cpu_id, 0);
}

#[test]
fn accepts_the_group_prefixed_event_name() {
    let line = "          surya-prof-7 [000] .... 12.000000: power:cpu_frequency_limits: min=1248000 max=1708800 cpu_id=0";
    let ev = parse_limit_line(line).expect("group-prefixed line");
    assert_eq!(ev.comm, "surya-prof");
    assert_eq!(ev.pid, 7);
    assert_eq!(ev.ts_s, 12.0);
}

#[test]
fn tracks_the_big_cluster_against_its_own_floor() {
    let text = "\
          perf@2.2-servic-1051 [002] .... 100.000000: cpu_frequency_limits: min=979200 max=1939200 cpu_id=6
          perf@2.2-servic-1051 [002] .... 101.000000: cpu_frequency_limits: min=652800 max=1939200 cpu_id=6
";
    let t = parse(text, 30);
    assert_eq!(t.high_ms, 1000);
    assert_eq!(t.low_ms, 0);
    assert_eq!(t.transitions, 1);
}

#[test]
fn malformed_lines_are_ignored_not_panicked() {
    assert_eq!(parse_limit_line("garbage"), None);
    assert_eq!(
        parse_limit_line("  task-1 [000] ... cpu_frequency_limits: min=1"),
        None
    );
    assert_eq!(
        parse_limit_line("  task-x [000] ... cpu_frequency_limits: min=1 max=2 cpu_id=0"),
        None
    );
    let t = parse("garbage\n\n", 5);
    assert_eq!(t.events, 0);
    assert_eq!(t.timeline.len(), 0);
}

#[test]
fn a_fake_instance_captures_and_cleans_up() {
    let root = std::env::temp_dir().join(format!("surya-trace-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut inst = Instance::create(&root).expect("instance");
    fs::write(inst.path.join("trace"), SAMPLE).unwrap();
    let t = parse(&inst.capture(0).unwrap(), 0);
    assert_eq!(t.events, 2);
    let started = Instant::now();
    drop(inst);
    assert!(started.elapsed().as_secs() < 5);
    let _ = fs::remove_dir_all(&root);
}

proptest! {
    #[test]
    fn trace_parser_never_panics(line in ".*") {
        let _ = parse_limit_line(&line);
        let _ = parse(&line, 1);
    }
}

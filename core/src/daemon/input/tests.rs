use super::*;
use proptest::prelude::*;

const SAMPLE: &str = "\
           CPU0       CPU1       CPU2       CPU3       CPU4       CPU5       CPU6       CPU7
  4:    1014720    1050242     971182    1228066     682739     879439     512534     517098   PDC-GIC  19 Level     arch_timer
249:      32269     126894      26978      55780          0          4          6         12  msmgpio-dc   9 Edge      NVT-ts
";

#[test]
fn sums_the_touchscreen_irq_columns_only() {
    assert_eq!(
        parse_touch_count(SAMPLE),
        Some(32269 + 126894 + 26978 + 55780 + 4 + 6 + 12)
    );
}

#[test]
fn a_missing_touch_line_is_none() {
    let text = "\
           CPU0       CPU1
  4:          10         20   PDC-GIC  19 Level     arch_timer
";
    assert_eq!(parse_touch_count(text), None);
}

#[test]
fn a_malformed_count_is_none_not_a_partial_sum() {
    let text = "\
           CPU0       CPU1
249:         12      nope   msmgpio-dc   9 Edge      NVT-ts
";
    assert_eq!(parse_touch_count(text), None);
}

#[test]
fn a_header_without_cpu_columns_is_none() {
    assert_eq!(parse_touch_count("249: 1 2 NVT-ts\n"), None);
}

proptest! {
    #[test]
    fn interrupts_parser_never_panics(text in ".*") {
        let _ = parse_touch_count(&text);
    }
}

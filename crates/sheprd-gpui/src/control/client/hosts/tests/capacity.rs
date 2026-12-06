use crate::control::protocol::hosts::{
    Capacity, CapacityHost, CapacityMetric, CapacityRange, CapacityReason, CapacityVerdict,
};

#[test]
fn capacity_prints_a_sparkline_per_metric_and_the_verdict() {
    let capacity = Capacity {
        range: CapacityRange::Week,
        step_seconds: 4 * 3600,
        end: 0,
        hosts: vec![CapacityHost {
            id: "local".into(),
            host: "MacBook Pro".into(),
            verdict: CapacityVerdict::Upgrade,
            reason: CapacityReason::Full {
                metric: CapacityMetric::Memory,
                days: 15,
                of: 30,
            },
            cpu_peak: Some(61),
            memory_peak: None,
            cpu: vec![Some(0), None, Some(50), Some(100)],
            memory: vec![None, None, None, None],
        }],
        note: None,
    };
    assert_eq!(
        super::super::capacity::text(&capacity),
        "Last 7d, a step every 4 hours, each its busiest half hour\n\n\
         MacBook Pro  Time to upgrade: Memory at 90% or more on 15 of 30 days\n  \
         CPU      61%  ▁·▄█\n  \
         Memory     –  ····"
    );
}

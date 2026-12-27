use super::{LANES, lane};

#[test]
fn lanes_never_cross_and_the_last_ones_share() {
    let lanes: Vec<_> = (0..4).map(|index| lane(index, 4)).collect();
    assert_eq!(lanes, [4, 3, 2, 1]);
    let crowded: Vec<_> = (0..LANES + 3).map(|index| lane(index, LANES + 3)).collect();
    assert!(crowded.is_sorted_by(|a, b| a >= b));
    assert_eq!(crowded.first(), Some(&LANES));
    assert_eq!(crowded.last(), Some(&1));
}

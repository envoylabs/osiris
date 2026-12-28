use super::Measure;

#[test]
fn a_known_measure_maps_its_value_and_an_unknown_one_keeps_its_reason() {
    assert_eq!(Measure::Known(2).map(|n| n * 3), Measure::Known(6));
    assert_eq!(
        Measure::<u64>::unknown("no runs").map(|n| n * 3),
        Measure::unknown("no runs")
    );
}

#[test]
fn and_then_gives_the_measure_worked_out_from_a_known_value() {
    let halve = |n: u64| match n % 2 {
        0 => Measure::Known(n / 2),
        _ => Measure::unknown("odd"),
    };
    assert_eq!(Measure::Known(4).and_then(halve), Measure::Known(2));
    assert_eq!(Measure::Known(3).and_then(halve), Measure::unknown("odd"));
    assert_eq!(
        Measure::unknown("no runs").and_then(halve),
        Measure::unknown("no runs")
    );
}

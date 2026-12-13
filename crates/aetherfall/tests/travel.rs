#[path = "../src/home/travel.rs"]
mod travel;

use std::time::Duration;

use travel::{Direction, Leg, Travel, fade_alpha};

#[test]
fn both_directions_have_two_1500_ms_legs_and_one_midpoint() {
    let mut travel = Travel::default();
    assert_eq!(travel.leg(), None);
    assert_eq!(travel.alpha(), 0.0);

    for (direction, outgoing, incoming) in [
        (Direction::ToMatch, Leg::OutOfHome, Leg::IntoMatch),
        (Direction::ToHome, Leg::OutOfResults, Leg::IntoHome),
    ] {
        assert!(travel.request(direction));
        assert_eq!(travel.leg(), Some(outgoing));
        assert_eq!(travel.alpha(), 0.0);

        assert_eq!(travel.advance(Duration::from_millis(1_499)), None);
        assert_eq!(travel.leg(), Some(outgoing));
        assert_eq!(travel.advance(Duration::from_millis(1)), Some(direction));
        assert_eq!(travel.leg(), Some(incoming));
        assert_eq!(travel.alpha(), 1.0);
        assert_eq!(travel.advance(Duration::ZERO), None);

        assert_eq!(travel.advance(Duration::from_millis(1_499)), None);
        assert_eq!(travel.leg(), Some(incoming));
        assert_eq!(travel.advance(Duration::from_millis(1)), None);
        assert_eq!(travel.leg(), None);
        assert_eq!(travel.alpha(), 0.0);
    }
}

#[test]
fn active_travel_refuses_duplicate_and_opposite_requests_on_both_legs() {
    let mut travel = Travel::default();
    assert!(travel.request(Direction::ToMatch));

    assert_eq!(travel.advance(Duration::from_millis(750)), None);
    assert!(!travel.request(Direction::ToMatch));
    assert!(!travel.request(Direction::ToHome));
    assert_eq!(travel.leg(), Some(Leg::OutOfHome));
    assert_eq!(travel.alpha(), 0.5);
    assert_eq!(
        travel.advance(Duration::from_millis(750)),
        Some(Direction::ToMatch)
    );

    assert_eq!(travel.advance(Duration::from_millis(750)), None);
    assert!(!travel.request(Direction::ToMatch));
    assert!(!travel.request(Direction::ToHome));
    assert_eq!(travel.leg(), Some(Leg::IntoMatch));
    assert_eq!(travel.alpha(), 0.5);
    assert_eq!(travel.advance(Duration::from_millis(750)), None);
    assert!(travel.request(Direction::ToHome));
}

#[test]
fn a_long_frame_keeps_elapsed_time_past_the_midpoint() {
    let mut travel = Travel::default();
    assert!(travel.request(Direction::ToHome));
    assert_eq!(
        travel.advance(Duration::from_millis(2_250)),
        Some(Direction::ToHome)
    );
    assert_eq!(travel.leg(), Some(Leg::IntoHome));
    assert_eq!(travel.alpha(), 0.5);
    assert_eq!(travel.advance(Duration::from_millis(750)), None);
    assert_eq!(travel.leg(), None);
    assert_eq!(travel.alpha(), 0.0);
}

#[test]
fn a_frame_covering_both_legs_still_reports_the_midpoint_once() {
    for delta in [Duration::from_millis(2_999), Duration::MAX] {
        let mut travel = Travel::default();
        assert!(travel.request(Direction::ToMatch));
        assert_eq!(travel.advance(Duration::from_millis(1)), None);
        assert_eq!(travel.advance(delta), Some(Direction::ToMatch));
        assert_eq!(travel.leg(), None);
        assert_eq!(travel.alpha(), 0.0);
        assert_eq!(travel.advance(Duration::MAX), None);
    }
}

#[test]
fn fractional_milliseconds_accumulate_across_frames_and_legs() {
    let mut travel = Travel::default();
    assert!(travel.request(Direction::ToMatch));
    assert_eq!(travel.advance(Duration::from_micros(1_499_500)), None);
    assert_eq!(
        travel.advance(Duration::from_micros(750)),
        Some(Direction::ToMatch)
    );
    assert_eq!(travel.advance(Duration::from_micros(1_499_500)), None);
    assert_eq!(travel.leg(), Some(Leg::IntoMatch));
    assert_eq!(travel.advance(Duration::from_micros(250)), None);
    assert_eq!(travel.leg(), None);
}

#[test]
fn alpha_runs_in_opposite_directions_and_clamps_at_the_extremes() {
    for leg in [Leg::OutOfHome, Leg::OutOfResults] {
        assert_eq!(fade_alpha(leg, 0), 0.0);
        assert_eq!(fade_alpha(leg, 750), 0.5);
        assert_eq!(fade_alpha(leg, 1_500), 1.0);
        assert_eq!(fade_alpha(leg, u32::MAX), 1.0);
    }
    for leg in [Leg::IntoMatch, Leg::IntoHome] {
        assert_eq!(fade_alpha(leg, 0), 1.0);
        assert_eq!(fade_alpha(leg, 750), 0.5);
        assert_eq!(fade_alpha(leg, 1_500), 0.0);
        assert_eq!(fade_alpha(leg, u32::MAX), 0.0);
    }
}

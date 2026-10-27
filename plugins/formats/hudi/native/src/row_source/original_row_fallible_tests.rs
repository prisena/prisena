//! Child of the EXISTING value_alias_tests module. SOURCE ONLY / UNRUN.
//! One append-only module declaration makes its private observer available;
//! existing observer implementation/allocator bytes stay otherwise unchanged.
use super::*;
use crate::row_source::original_row;

#[test]
fn original_row_every_observed_fallible_bridge_ordinal_keeps_error_payment_to_drop() {
    fn input(control: &mut Control) -> RecordBatch {
        let (original, _) = lease(control);
        attach(Input::new(fixture(), original), Limits::default(), control).unwrap()
    }
    let mut control = Control::default();
    let admitted = input(&mut control);
    let (quoted, quote_observation) = observe(usize::MAX, || {
        original_row::quote(&admitted, 1, Limits::default(), &mut control).unwrap()
    });
    assert_eq!(quote_observation.ordinal, 0);
    let (output, observation) = observe(usize::MAX, || {
        original_row::slice(&admitted, 1, Limits::default(), &mut control).unwrap()
    });
    // Actual cumulative SUM, including slice/payment controls and existing
    // bridge scratch. The plain native test_alloc test separately isolates S.
    assert!(observation.total <= quoted.total_requested_bytes_upper);
    assert!(observation.peak <= quoted.total_requested_bytes_upper);
    let ordinals = observation.events[..observation.ordinal]
        .iter()
        .enumerate()
        .filter_map(|(ordinal, event)| event.fallible.then_some(ordinal))
        .collect::<Vec<_>>();
    assert!(!ordinals.is_empty());
    drop(admitted);
    drop(output);
    assert_eq!(control.live(), 0);
    for ordinal in ordinals {
        let mut control = Control::default();
        let admitted = input(&mut control);
        let (result, seen) = observe(ordinal, || {
            original_row::slice(&admitted, 1, Limits::default(), &mut control)
        });
        assert!(seen.events[ordinal].fallible);
        let error = result.unwrap_err();
        assert_eq!(error.classification(), "original row allocation");
        drop(admitted);
        // Unlike a bare attach error, the new error owns the SAME originally
        // admitted S/B subdivisions until its actual cause finishes Drop.
        assert!(control.live() > 0);
        drop(error);
        assert_eq!(control.live(), 0);
    }
}

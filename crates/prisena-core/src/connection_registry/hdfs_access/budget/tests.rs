//! D-H5: deterministic monotonic clock, no network and no real identities.
use super::*;
const CHECK: HdfsAcquisitionKind = HdfsAcquisitionKind::ConnectionCheck;
const DIRECT: HdfsAcquisitionKind = HdfsAcquisitionKind::ForegroundDirect;
const AUTO: HdfsAcquisitionKind = HdfsAcquisitionKind::AutomaticVisible;
fn completed(state: &mut State, kind: HdfsAcquisitionKind, now: Instant) -> u64 {
    let ordinal = state.debit(kind, now).unwrap();
    state.settle(ordinal, kind, None, now);
    ordinal
}
#[test]
fn refuses_acquisitions_after_the_shared_window_and_preserves_foreground_reserve() {
    let now = Instant::now();
    let mut state = State::new(now);
    for _ in 0..11 {
        completed(&mut state, DIRECT, now);
    }
    assert_eq!(
        state.query(AUTO, now).refusal,
        Some(HdfsKdcRefusal::RateLimited)
    );
    completed(&mut state, CHECK, now);
    assert_eq!(
        state.query(DIRECT, now).refusal,
        Some(HdfsKdcRefusal::RateLimited)
    );
    assert_eq!(state.query(DIRECT, now + WINDOW).used, 0);
    state.debit(AUTO, now + WINDOW).unwrap();
    assert_eq!(
        state.query(AUTO, now + WINDOW).refusal,
        Some(HdfsKdcRefusal::RateLimited)
    );
    assert_eq!(state.used, 1);
}
#[test]
fn refuses_browsing_while_auth_paused_and_allows_only_one_check_per_minute() {
    let now = Instant::now();
    let mut state = State::new(now);
    let first = state.debit(CHECK, now).unwrap();
    state.settle(first, CHECK, Some(HdfsFailureClass::Authentication), now);
    for kind in [DIRECT, AUTO, CHECK] {
        assert_eq!(
            state.query(kind, now).refusal,
            Some(HdfsKdcRefusal::AuthPaused)
        );
    }
    let second = state.debit(CHECK, now + WINDOW).unwrap();
    assert_eq!(
        state.query(CHECK, now + WINDOW).refusal,
        Some(HdfsKdcRefusal::AuthPaused)
    );
    state.settle(second, CHECK, None, now + WINDOW);
    assert_eq!(state.query(DIRECT, now + WINDOW).refusal, None);
    state.settle(
        first,
        CHECK,
        Some(HdfsFailureClass::Authentication),
        now + WINDOW,
    );
    assert!(!state.auth_paused);
    assert!(!State::new(now).auth_paused); // a replacement Binding starts clean
}
#[test]
fn refuses_automatic_policy_retries_and_applies_bounded_network_backoff() {
    let now = Instant::now();
    let mut state = State::new(now);
    let first = state.debit(DIRECT, now).unwrap();
    state.settle(
        first,
        DIRECT,
        Some(HdfsFailureClass::EnvironmentPolicy),
        now,
    );
    assert_eq!(
        state.query(AUTO, now).refusal,
        Some(HdfsKdcRefusal::AutomaticPaused)
    );
    assert_eq!(state.query(CHECK, now).refusal, None);
    let check = state.debit(CHECK, now).unwrap();
    state.settle(check, CHECK, None, now);
    for (index, delay) in [300, 600, 1200, 1800, 1800].into_iter().enumerate() {
        let ordinal = state.debit(DIRECT, now).unwrap();
        state.settle(ordinal, DIRECT, Some(HdfsFailureClass::Network), now);
        assert_eq!(
            state.retry_at,
            Some(now + Duration::from_secs(delay)),
            "attempt {index}"
        );
        assert_eq!(
            state.query(AUTO, now).refusal,
            Some(HdfsKdcRefusal::Backoff)
        );
        assert_eq!(state.query(DIRECT, now).refusal, None);
    }
    assert_eq!(
        state.query(CHECK, now - Duration::from_secs(1)).refusal,
        Some(HdfsKdcRefusal::Clock)
    );
}
#[test]
fn refuses_bursts_across_window_boundaries_and_preserves_concurrent_auth_failures() {
    let now = Instant::now();
    let mut state = State::new(now);
    completed(&mut state, DIRECT, now);
    for _ in 0..11 {
        completed(&mut state, DIRECT, now + WINDOW - Duration::from_secs(1));
    }
    assert_eq!(state.query(DIRECT, now + WINDOW).used, 11);
    state.debit(DIRECT, now + WINDOW).unwrap();
    assert_eq!(
        state.query(DIRECT, now + WINDOW).refusal,
        Some(HdfsKdcRefusal::RateLimited)
    );
    let now = now + WINDOW * 2;
    let mut state = State::new(now);
    completed(&mut state, DIRECT, now);
    let old = state.debit(DIRECT, now).unwrap();
    let newer = state.debit(DIRECT, now).unwrap();
    state.settle(newer, DIRECT, Some(HdfsFailureClass::Network), now);
    state.settle(old, DIRECT, Some(HdfsFailureClass::Authentication), now);
    assert!(state.auth_paused);
    let check = state.debit(CHECK, now).unwrap();
    state.settle(check, CHECK, None, now);
    state.settle(newer, DIRECT, Some(HdfsFailureClass::Authentication), now);
    assert!(!state.auth_paused);
}
#[test]
fn refuses_automatic_work_until_both_rate_constraints_have_headroom() {
    let now = Instant::now();
    let mut state = State::new(now);
    for _ in 0..10 {
        completed(&mut state, DIRECT, now);
    }
    state.debit(AUTO, now + Duration::from_secs(10)).unwrap();
    completed(&mut state, DIRECT, now + Duration::from_secs(20));
    let snapshot = state.query(AUTO, now + Duration::from_secs(20));
    assert_eq!(snapshot.refusal, Some(HdfsKdcRefusal::RateLimited));
    assert_eq!(snapshot.retry_at, Some(now + Duration::from_secs(70)));
    assert_eq!(state.query(AUTO, snapshot.retry_at.unwrap()).refusal, None);
}

#[test]
fn refuses_a_new_unproven_burst_after_success_leaves_the_rolling_window() {
    let now = Instant::now();
    let mut state = State::new(now);
    let first = state.debit(DIRECT, now).unwrap();
    assert_eq!(
        state.query(DIRECT, now).refusal,
        Some(HdfsKdcRefusal::RateLimited)
    );
    assert!(state.query(DIRECT, now).retry_at.is_some());
    state.settle(first, DIRECT, None, now);
    let second = state.debit(DIRECT, now).unwrap();
    let third = state.debit(DIRECT, now).unwrap();
    state.release_flight(second);
    state.release_flight(third);
    let later = now + WINDOW;
    let next = state.debit(DIRECT, later).unwrap();
    assert_eq!(
        state.query(DIRECT, later).refusal,
        Some(HdfsKdcRefusal::RateLimited)
    );
    state.release_flight(next);
    assert_eq!(state.query(DIRECT, later).refusal, None);
    assert_eq!(state.query(DIRECT, later).used, 1);
}

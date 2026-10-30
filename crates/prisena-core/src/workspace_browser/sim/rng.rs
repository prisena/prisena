//! Hand-written seeded randomness for the simulator.
//!
//! WP1 may not add `rand`/`proptest` or a new prisena-core dependency, so this
//! is xoshiro256** seeded through SplitMix64: a fixed, platform-independent
//! stream. Default seeds derive from the test name, so `cargo test` is
//! reproducible run to run. `PRISENA_SIM_SEED=<hex|decimal>` replays one seed;
//! `PRISENA_SIM_SEEDS=<count>` widens local exploration. A failing seeded body
//! prints its replay command before the panic unwinds out of `SeedReport`.

/// Replays exactly one seed in every seeded test it applies to.
pub(crate) const SEED_ENV: &str = "PRISENA_SIM_SEED";
/// Overrides the number of seeds each property explores.
pub(crate) const SEEDS_ENV: &str = "PRISENA_SIM_SEEDS";

pub(crate) fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// FNV-1a, used only to derive stable per-test base seeds and hash orders.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01B3)
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SimRng {
    state: [u64; 4],
}

impl SimRng {
    pub(crate) fn seeded(seed: u64) -> Self {
        let mut expand = seed;
        let mut state = [0; 4];
        for word in &mut state {
            *word = splitmix64(&mut expand);
        }
        if state == [0; 4] {
            // xoshiro's single forbidden state; SplitMix64 never yields it in practice.
            state[0] = 1;
        }
        Self { state }
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        let [s0, s1, s2, s3] = &mut self.state;
        let result = s1.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = *s1 << 17;
        *s2 ^= *s0;
        *s3 ^= *s1;
        *s1 ^= *s2;
        *s0 ^= *s3;
        *s2 ^= t;
        *s3 = s3.rotate_left(45);
        result
    }

    /// Uniform in `0..bound` by rejection sampling; 0 when `bound` is 0.
    pub(crate) fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return value % bound;
            }
        }
    }

    /// Uniform in `low..=high` (requires `low <= high`).
    pub(crate) fn between(&mut self, low: u64, high: u64) -> u64 {
        low + self.below(high - low + 1)
    }

    pub(crate) fn index(&mut self, len: usize) -> usize {
        self.below(len as u64) as usize
    }

    /// True with probability `numerator / denominator`.
    pub(crate) fn chance(&mut self, numerator: u64, denominator: u64) -> bool {
        denominator > 0 && self.below(denominator) < numerator
    }

    pub(crate) fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.index(items.len())])
    }

    /// Fisher–Yates.
    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        for end in (1..items.len()).rev() {
            let swap = self.index(end + 1);
            items.swap(end, swap);
        }
    }

    /// An independent stream, so one consumer's draws cannot shift another's.
    #[allow(
        dead_code,
        reason = "Independent consumer streams in other harness cohorts"
    )]
    pub(crate) fn fork(&mut self) -> Self {
        Self::seeded(self.next_u64())
    }
}

fn parse_seed(text: &str) -> Option<u64> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// The seeds a property explores: the replay override, else a stable list
/// derived from the test name.
pub(crate) fn seeds(test: &str, default_count: usize) -> Vec<u64> {
    if let Some(seed) = std::env::var(SEED_ENV)
        .ok()
        .and_then(|text| parse_seed(&text))
    {
        return vec![seed];
    }
    let count = std::env::var(SEEDS_ENV)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(default_count);
    let mut state = fnv1a(test.as_bytes());
    (0..count).map(|_| splitmix64(&mut state)).collect()
}

/// Prints how to replay `seed` when its scope unwinds from a failure.
pub(crate) struct SeedReport {
    test: &'static str,
    seed: u64,
}

impl SeedReport {
    pub(crate) fn new(test: &'static str, seed: u64) -> Self {
        Self { test, seed }
    }
}

impl Drop for SeedReport {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!(
                "simulation failed for seed {seed:#018x}; replay with \
                 {SEED_ENV}={seed:#018x} cargo test -p prisena-core --locked {test}",
                seed = self.seed,
                test = self.test,
            );
        }
    }
}

/// Runs `body` once per seed, each under a `SeedReport`.
pub(crate) fn for_each_seed(test: &'static str, default_count: usize, mut body: impl FnMut(u64)) {
    for seed in seeds(test, default_count) {
        let _report = SeedReport::new(test, seed);
        body(seed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_are_reproducible_and_bounded() {
        let mut first = SimRng::seeded(7);
        let mut second = SimRng::seeded(7);
        let a: Vec<u64> = (0..64).map(|_| first.next_u64()).collect();
        let b: Vec<u64> = (0..64).map(|_| second.next_u64()).collect();
        assert_eq!(a, b);
        assert_ne!(SimRng::seeded(8).next_u64(), a[0]);
        let mut rng = SimRng::seeded(1);
        for bound in [1, 2, 3, 7, 1_000, u64::MAX] {
            for _ in 0..64 {
                assert!(rng.below(bound) < bound);
            }
        }
        assert_eq!(rng.below(0), 0);
        let mut items: Vec<u32> = (0..32).collect();
        rng.shuffle(&mut items);
        items.sort_unstable();
        assert_eq!(items, (0..32).collect::<Vec<_>>());
    }

    #[test]
    fn default_seeds_are_stable_per_test_name() {
        if std::env::var(SEED_ENV).is_ok() || std::env::var(SEEDS_ENV).is_ok() {
            return; // an explicit replay/exploration run overrides the defaults
        }
        assert_eq!(seeds("a", 3), seeds("a", 3));
        assert_ne!(seeds("a", 1), seeds("b", 1));
        assert_eq!(parse_seed("0x10"), Some(16));
        assert_eq!(parse_seed(" 42 "), Some(42));
    }
}

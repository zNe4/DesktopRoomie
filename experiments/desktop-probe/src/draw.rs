//! Random choice by weight, shared by everything the host draws.

/// The step of a SplitMix64 state.
const STEP: u64 = 0x9e37_79b9_7f4a_7c15;

/// The output function of SplitMix64. It maps zero to zero, so a state derived
/// from another one must differ from it before mixing.
pub(crate) const fn mix(mut bits: u64) -> u64 {
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
    bits ^ (bits >> 31)
}

/// Advance a SplitMix64 state and return its next number.
pub(crate) fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(STEP);
    mix(*state)
}

/// The position that `seed % total weight` falls on, in order. `None` without
/// any weight. Callers bound the weights, so their sum fits.
pub(crate) fn weighted(weights: impl Iterator<Item = u32> + Clone, seed: u64) -> Option<usize> {
    let mut pick = seed.checked_rem(weights.clone().map(u64::from).sum())?;
    for (index, weight) in weights.enumerate() {
        match pick.checked_sub(weight.into()) {
            Some(rest) => pick = rest,
            None => return Some(index),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_drawn_exactly_as_often_as_its_weight() {
        for weights in [&[1, 1][..], &[1], &[3, 1, 1000, 7], &[5, 0, 2]] {
            let total: u32 = weights.iter().sum();
            let mut drawn = vec![0; weights.len()];
            for seed in 0..u64::from(total) {
                let index = weighted(weights.iter().copied(), seed).unwrap();
                assert_eq!(
                    weighted(weights.iter().copied(), seed + u64::from(total) * 9),
                    Some(index)
                );
                drawn[index] += 1;
            }
            assert_eq!(drawn, weights);
        }
        assert_eq!(weighted([].into_iter(), 5), None);
        assert_eq!(weighted([0, 0].into_iter(), 5), None);
    }

    #[test]
    fn numbers_are_splitmix64() {
        // Published test vector for the state 1234567.
        let mut state = 1234567;
        assert_eq!(
            [next(&mut state), next(&mut state), next(&mut state)],
            [
                6457827717110365317,
                3203168211198807973,
                9817491932198370423
            ]
        );
        assert_eq!(mix(0), 0);
    }
}

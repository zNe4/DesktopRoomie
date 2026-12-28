//! What she chooses. The runtime knows when a choice is needed, asks for it and
//! is answered in the same call. `Brain` sees only the values it is given, never
//! the window, the clock, the presenter, the cursor or the current pose.

use crate::autonomy::QuietRoutine;
use crate::draw;
use crate::held::{HeldHandle, HeldPerformance};

/// Separates the Held stream from the reaction stream of the same seed.
const HELD_DOMAIN: u64 = u64::from_be_bytes(*b"HeldDraw");

// No `Debug`, so that nothing prints what she decides by accident.
pub(crate) struct Brain {
    /// What she does on her own. Absent without autonomy.
    pub(crate) routine: Option<QuietRoutine>,
    /// A SplitMix64 state, advanced only by a pickup that has a choice.
    held: u64,
}

impl Default for Brain {
    /// The Held stream of seed zero. A state of zero would be the reaction
    /// stream of that seed.
    fn default() -> Self {
        Self {
            routine: None,
            held: draw::mix(HELD_DOMAIN),
        }
    }
}

impl Brain {
    /// Once, when the character is prepared, with the seed of her reactions.
    pub(crate) fn seed_held(&mut self, reaction_seed: u64) {
        self.held = draw::mix(reaction_seed ^ HELD_DOMAIN);
    }

    /// How this pickup carries her, of the performances that are declared. The
    /// only place that chooses it, and `None` only if there is none. A single
    /// performance needs no number.
    pub(crate) fn carry(&mut self, held: &[HeldPerformance]) -> Option<HeldHandle> {
        if held.len() < 2 {
            return held.first().map(|h| h.handle);
        }
        let seed = draw::next(&mut self.held);
        draw::weighted(held.iter().map(|h| h.weight), seed).map(|index| held[index].handle)
    }

    #[cfg(test)]
    pub(crate) fn held_state(&self) -> u64 {
        self.held
    }
}

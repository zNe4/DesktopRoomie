//! Which reaction answers a trigger: the one shared selection.
//!
//! A presenter translates its content into plain rules once and delegates its
//! `resolve_reaction` here. The selection is pure. The host owns cooldown time,
//! seeds and admission; package formats and what a performance shows belong to
//! the presenter.
use std::time::Duration;

use crate::draw;
use crate::intentional::{
    Capabilities, PerformanceTransitions, ReactionContext, ReactionHandle, ReactionOrigin,
    ReactionPosture, ReactionResolution, ReactionRuleId, ReactionTrigger, ResolvedReaction,
    Sustain,
};
use crate::overlay::{ChannelMask, ResolvedOverlay, ResolvedOverlays, MAX_OVERLAY_CHANNELS};
use crate::region::{RegionSet, MAX_REGIONS};
use crate::HostError;

/// Bounds on reactions. The host also refuses any resolution beyond them.
pub const MAX_REACTION_DURATION: Duration = Duration::from_secs(60);
pub const MAX_REACTION_COOLDOWN: Duration = Duration::from_secs(600);
/// Rule IDs are below this bound.
pub const MAX_REACTION_RULES: u32 = 64;
pub const MAX_REACTION_WEIGHT: u32 = 1000;

impl ReactionTrigger {
    /// Every origin the host dispatches this trigger from.
    pub const fn origins(self) -> &'static [ReactionOrigin] {
        use ReactionOrigin::*;
        match self {
            Self::Pet => &[Stroke, Popup, Developer],
            Self::Poke => &[Click, Developer],
            Self::IdleCue => &[Routine],
        }
    }
}

/// A finite front performance a rule can play.
#[derive(Clone, Copy, Debug)]
pub struct ReactionPerformance {
    pub handle: ReactionHandle,
    pub duration: Duration,
    /// Overlay channels the performance allows.
    pub channels: ChannelMask,
    pub transitions: PerformanceTransitions,
    /// Only for a performance that a `Pet` rule, or `bound_pet`, selects.
    pub sustain: Option<Sustain>,
}

impl ReactionPerformance {
    fn slow(&self) -> bool {
        self.sustain.is_some_and(|s| s.slow_strokes)
    }

    fn valid(&self) -> bool {
        !self.duration.is_zero()
            && self.duration <= MAX_REACTION_DURATION
            && self.transitions.valid()
            && self.sustain.is_none_or(|s| s.valid(self.duration))
    }

    fn resolved(&self, rule_id: Option<ReactionRuleId>, cooldown: Duration) -> ReactionResolution {
        ReactionResolution::Resolved(ResolvedReaction {
            handle: self.handle,
            rule_id,
            duration: self.duration,
            cooldown,
            channels: self.channels,
            transitions: self.transitions,
            sustain: self.sustain,
        })
    }
}

// Built once per character, at most 64 of them.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug)]
pub enum ReactionEffect {
    Performance(ReactionPerformance),
    /// One to eight overlays on distinct channels, drawn over the body.
    Overlays([Option<ResolvedOverlay>; MAX_OVERLAY_CHANNELS]),
}

/// One rule. An omitted condition matches everything. Its [`ReactionRuleId`] is
/// its position in the table.
#[derive(Clone, Copy, Debug)]
pub struct ReactionRule {
    pub trigger: ReactionTrigger,
    pub posture: Option<ReactionPosture>,
    pub ground: Option<bool>,
    pub origin: Option<ReactionOrigin>,
    /// Only for a `Poke` by a click or a `Pet` by a stroke. Such a rule never
    /// answers a request without a place, or one whose place cannot be told.
    pub region: Option<RegionSet>,
    pub weight: u32,
    pub cooldown: Duration,
    pub effect: ReactionEffect,
}

impl ReactionRule {
    fn admits(&self, trigger: ReactionTrigger, ctx: &ReactionContext) -> bool {
        self.matches(trigger, ctx.posture, ctx.origin)
            && self.ground.is_none_or(|g| g == ctx.ground)
            && self.region.is_none_or(|set| set.contains(ctx.region))
            && (!ctx.slow_stroke
                || matches!(&self.effect, ReactionEffect::Performance(p) if p.slow()))
    }

    fn matches(
        &self,
        trigger: ReactionTrigger,
        posture: ReactionPosture,
        origin: ReactionOrigin,
    ) -> bool {
        self.trigger == trigger
            && self.posture.is_none_or(|p| p == posture)
            && self.origin.is_none_or(|o| o == origin)
            && (self.region.is_none() || by_hand(origin))
    }

    /// Whether every channel the rule needs is in `available`.
    fn fits(&self, available: ChannelMask) -> bool {
        match &self.effect {
            ReactionEffect::Performance(_) => true,
            ReactionEffect::Overlays(overlays) => (overlays.iter().flatten())
                .all(|overlay| available.contains(usize::from(overlay.channel))),
        }
    }

    fn valid(&self, id: ReactionRuleId, regions: u8) -> bool {
        let effect = match self.effect {
            // Only petting has a hand that can keep it going.
            ReactionEffect::Performance(performance) => {
                performance.valid()
                    && (performance.sustain.is_none() || self.trigger == ReactionTrigger::Pet)
            }
            ReactionEffect::Overlays(overlays) => ResolvedOverlays {
                rule_id: id,
                cooldown: self.cooldown,
                overlays,
            }
            .valid(MAX_OVERLAY_CHANNELS as u8, ChannelMask(u8::MAX)),
        };
        effect
            && (1..=MAX_REACTION_WEIGHT).contains(&self.weight)
            && self.cooldown <= MAX_REACTION_COOLDOWN
            && self
                .origin
                .is_none_or(|origin| self.trigger.origins().contains(&origin))
            && self.region.is_none_or(|set| {
                set.valid(regions)
                    && self.trigger != ReactionTrigger::IdleCue
                    && self.origin.is_none_or(by_hand)
            })
    }
}

/// Whether a request from here has a place on her.
fn by_hand(origin: ReactionOrigin) -> bool {
    matches!(origin, ReactionOrigin::Click | ReactionOrigin::Stroke)
}

/// What a request can select, before cooldowns and channels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReactionCandidates {
    /// There are no `Pet` rules: a standing `Pet` plays the bound performance.
    PetBinding,
    /// Positions of the matching rules, in order. Possibly none.
    Rules(Vec<usize>),
}

/// A character's rules, checked once.
#[derive(Clone, Debug)]
pub struct ReactionTable {
    rules: Vec<ReactionRule>,
    /// Answers a standing `Pet`. Any `Pet` rule replaces it entirely.
    bound_pet: Option<ReactionPerformance>,
    can_sit: bool,
    regions: u8,
}

impl ReactionTable {
    /// `bound_pet` is the performance that answers a standing `Pet` when no
    /// rule is for `Pet`; it is ignored otherwise. Without `can_sit` nothing
    /// ever matches in the sitting posture. `regions` is the length of the
    /// presenter's list of regions, zero without one.
    pub fn new(
        rules: Vec<ReactionRule>,
        bound_pet: Option<ReactionPerformance>,
        can_sit: bool,
        regions: u8,
    ) -> Result<Self, HostError> {
        if regions > MAX_REGIONS {
            return Err(format!("Invalid region count {regions}").into());
        }
        if !(1..=MAX_REACTION_RULES as usize).contains(&rules.len()) {
            return Err(format!("Invalid reaction rule count {}", rules.len()).into());
        }
        for (index, rule) in rules.iter().enumerate() {
            if !rule.valid(ReactionRuleId(index as u32), regions) {
                return Err(format!("Invalid reaction rule {index}: {rule:?}").into());
            }
        }
        let bound_pet =
            bound_pet.filter(|_| rules.iter().all(|r| r.trigger != ReactionTrigger::Pet));
        if !bound_pet.is_none_or(|pet| pet.valid()) {
            return Err(format!("Invalid bound Pet performance {bound_pet:?}").into());
        }
        Ok(Self {
            rules,
            bound_pet,
            can_sit,
            regions,
        })
    }

    /// Whether the character ever takes `posture`.
    pub fn takes(&self, posture: ReactionPosture) -> bool {
        posture == ReactionPosture::Standing || self.can_sit
    }

    /// The bound performance, if it answers this request.
    fn pet_binding(
        &self,
        trigger: ReactionTrigger,
        ctx: &ReactionContext,
    ) -> Option<&ReactionPerformance> {
        self.bound_pet
            .as_ref()
            .filter(|pet| !ctx.slow_stroke || pet.slow())
            .filter(|_| trigger == ReactionTrigger::Pet && ctx.posture == ReactionPosture::Standing)
    }

    fn matching(&self, trigger: ReactionTrigger, ctx: &ReactionContext) -> Vec<usize> {
        if !self.takes(ctx.posture) {
            return Vec::new();
        }
        (self.rules.iter().enumerate())
            .filter(|(_, rule)| rule.admits(trigger, ctx))
            .map(|(index, _)| index)
            .collect()
    }

    /// The set [`ReactionTable::resolve`] draws from, for reports.
    pub fn candidates(&self, trigger: ReactionTrigger, ctx: ReactionContext) -> ReactionCandidates {
        match self.pet_binding(trigger, &ctx) {
            Some(_) => ReactionCandidates::PetBinding,
            None => ReactionCandidates::Rules(self.matching(trigger, &ctx)),
        }
    }

    /// Answer one request. Matching rules that cool down are left out first,
    /// then those that need a channel outside `ctx.channels`. `seed % total
    /// weight` picks among the rest, in table order.
    pub fn resolve(
        &self,
        trigger: ReactionTrigger,
        ctx: ReactionContext,
        seed: u64,
        is_on_cooldown: &dyn Fn(ReactionRuleId) -> bool,
    ) -> ReactionResolution {
        if let Some(pet) = self.pet_binding(trigger, &ctx) {
            return pet.resolved(None, Duration::ZERO);
        }
        let mut eligible = self.matching(trigger, &ctx);
        if eligible.is_empty() {
            return ReactionResolution::NoMatch;
        }
        eligible.retain(|&index| !is_on_cooldown(ReactionRuleId(index as u32)));
        if eligible.is_empty() {
            return ReactionResolution::OnCooldown;
        }
        eligible.retain(|&index| self.rules[index].fits(ctx.channels));
        if eligible.is_empty() {
            return ReactionResolution::Busy;
        }
        // At most 64 rules of weight 1 to 1000.
        let weights = eligible.iter().map(|&index| self.rules[index].weight);
        let index = eligible[draw::weighted(weights, seed).expect("weights are positive")];
        let rule = &self.rules[index];
        let rule_id = ReactionRuleId(index as u32);
        match rule.effect {
            ReactionEffect::Performance(performance) => {
                performance.resolved(Some(rule_id), rule.cooldown)
            }
            ReactionEffect::Overlays(overlays) => ReactionResolution::Overlays(ResolvedOverlays {
                rule_id,
                cooldown: rule.cooldown,
                overlays,
            }),
        }
    }

    /// Set the reaction flags of `capabilities` to what this table can answer.
    /// Ground is not considered.
    pub fn declare(&self, capabilities: &mut Capabilities) {
        use ReactionOrigin::{Click, Popup, Routine, Stroke};
        use ReactionPosture::{Sitting, Standing};
        use ReactionTrigger::{IdleCue, Pet, Poke};
        let any = |trigger, posture, origin| {
            self.takes(posture) && (self.rules.iter()).any(|r| r.matches(trigger, posture, origin))
        };
        let bound = self.bound_pet.is_some();
        capabilities.reactions = true;
        capabilities.idle_cue_standing = any(IdleCue, Standing, Routine);
        capabilities.idle_cue_sitting = any(IdleCue, Sitting, Routine);
        capabilities.seated_pet = any(Pet, Sitting, Popup);
        capabilities.standing_pet = bound || any(Pet, Standing, Popup);
        // Every performance that a stroke can select in this posture.
        let stroked = |posture| {
            let bound = self.bound_pet.filter(|_| posture == Standing);
            let rules = (self.rules.iter())
                .filter(move |rule| self.takes(posture) && rule.matches(Pet, posture, Stroke));
            rules
                .filter_map(|rule| match rule.effect {
                    ReactionEffect::Performance(performance) => Some(performance),
                    _ => None,
                })
                .chain(bound)
        };
        let slow = |posture| stroked(posture).any(|performance| performance.slow());
        capabilities.sustained_pet = (stroked(Standing).chain(stroked(Sitting)))
            .any(|performance| performance.sustain.is_some());
        capabilities.slow_stroke_standing = slow(Standing);
        capabilities.slow_stroke_sitting = slow(Sitting);
        let by_place = |trigger, origin| {
            [Standing, Sitting].into_iter().any(|posture| {
                self.takes(posture)
                    && (self.rules.iter())
                        .any(|r| r.region.is_some() && r.matches(trigger, posture, origin))
            })
        };
        capabilities.regions = self.regions;
        capabilities.poke_regions = by_place(Poke, Click);
        capabilities.pet_regions = by_place(Pet, Stroke);
        capabilities.stroke_pet = bound || any(Pet, Standing, Stroke) || any(Pet, Sitting, Stroke);
    }
}

#[cfg(test)]
#[path = "probe_tests/reaction_tests.rs"]
mod tests;

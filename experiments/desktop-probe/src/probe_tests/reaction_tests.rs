use super::*;
use crate::intentional::Facing;
use crate::overlay::{OverlayHandle, OverlayTiming};
use crate::region::{RegionHandle, TouchRegion};
use ReactionOrigin::{Click, Developer, Popup, Routine, Stroke};
use ReactionPosture::{Sitting, Standing};
use ReactionTrigger::{IdleCue, Pet, Poke};

fn play(handle: u32) -> ReactionPerformance {
    ReactionPerformance {
        handle: ReactionHandle(handle),
        duration: Duration::from_secs(1),
        channels: ChannelMask(1),
        transitions: PerformanceTransitions::default(),
        sustain: None,
    }
}

fn rule(trigger: ReactionTrigger, handle: u32, weight: u32) -> ReactionRule {
    ReactionRule {
        trigger,
        posture: None,
        ground: None,
        origin: None,
        weight,
        cooldown: Duration::from_millis(u64::from(handle)),
        effect: ReactionEffect::Performance(play(handle)),
        region: None,
    }
}

/// One full overlay on each of `channels`.
fn overlays(trigger: ReactionTrigger, channels: &[u8]) -> ReactionRule {
    let mut slots = [None; MAX_OVERLAY_CHANNELS];
    for (slot, &channel) in slots.iter_mut().zip(channels) {
        *slot = Some(ResolvedOverlay {
            handle: OverlayHandle(u32::from(channel)),
            channel,
            timing: OverlayTiming::Full {
                duration: Duration::from_millis(100),
            },
        });
    }
    ReactionRule {
        effect: ReactionEffect::Overlays(slots),
        ..rule(trigger, 0, 1)
    }
}

fn at(posture: ReactionPosture, origin: ReactionOrigin, channels: u8) -> ReactionContext {
    ReactionContext {
        posture,
        facing: Facing::Left,
        ground: false,
        origin,
        channels: ChannelMask(channels),
        slow_stroke: false,
        region: Default::default(),
    }
}

fn table(rules: &[ReactionRule]) -> ReactionTable {
    ReactionTable::new(rules.to_vec(), Some(play(9)), true, 0).unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Picked {
    Bound,
    Rule(u32),
    NoMatch,
    OnCooldown,
    Busy,
}
use Picked::{Bound, Busy, NoMatch, OnCooldown, Rule};

fn pick(
    table: &ReactionTable,
    trigger: ReactionTrigger,
    ctx: ReactionContext,
    seed: u64,
    cooling: &[u32],
) -> Picked {
    match table.resolve(trigger, ctx, seed, &|rule| cooling.contains(&rule.0)) {
        ReactionResolution::Resolved(resolved) => {
            resolved.rule_id.map_or(Bound, |rule| Rule(rule.0))
        }
        ReactionResolution::Overlays(resolved) => Rule(resolved.rule_id.0),
        ReactionResolution::NoMatch => NoMatch,
        ReactionResolution::OnCooldown => OnCooldown,
        ReactionResolution::Busy => Busy,
    }
}

#[test]
fn the_seed_picks_by_weight_in_table_order_among_matching_rules() {
    let seated = ReactionRule {
        posture: Some(Sitting),
        ..rule(Poke, 3, 5)
    };
    let table = table(&[
        rule(Poke, 1, 1),
        rule(Poke, 2, 3),
        seated,
        rule(IdleCue, 4, 7),
    ]);
    let picks = |posture, seeds: std::ops::Range<u64>| -> Vec<Picked> {
        seeds
            .map(|seed| pick(&table, Poke, at(posture, Click, 0), seed, &[]))
            .collect()
    };
    assert_eq!(picks(Standing, 0..5), [0, 1, 1, 1, 0].map(Rule));
    assert_eq!(
        picks(Sitting, 0..10),
        [0, 1, 1, 1, 2, 2, 2, 2, 2, 0].map(Rule)
    );
    // u64::MAX % 4 == 3.
    let last = pick(&table, Poke, at(Standing, Click, 0), u64::MAX, &[]);
    assert_eq!(last, Rule(1));
    assert_eq!(
        table.resolve(Poke, at(Standing, Click, 0), 1, &|_| false),
        ReactionResolution::Resolved(ResolvedReaction {
            handle: ReactionHandle(2),
            rule_id: Some(ReactionRuleId(1)),
            duration: Duration::from_secs(1),
            cooldown: Duration::from_millis(2),
            channels: ChannelMask(1),
            transitions: PerformanceTransitions::default(),
            sustain: None
        })
    );
}

#[test]
fn every_condition_is_optional_and_must_hold() {
    let grounded = ReactionRule {
        ground: Some(true),
        origin: Some(Popup),
        ..rule(Pet, 1, 1)
    };
    let table = table(&[grounded]);
    for (origin, ground, expected) in [
        (Popup, true, Rule(0)),
        (Popup, false, NoMatch),
        (Stroke, true, NoMatch),
    ] {
        for posture in [Standing, Sitting] {
            let ctx = ReactionContext {
                ground,
                ..at(posture, origin, 0)
            };
            assert_eq!(pick(&table, Pet, ctx, 0, &[]), expected);
        }
    }
}

#[test]
fn cooldowns_filter_first_then_channels_then_weights() {
    let table = table(&[
        rule(Poke, 1, 2),
        overlays(Poke, &[0]),
        overlays(Poke, &[1, 0]),
    ]);
    let picks = |channels, cooling: &[u32]| {
        [0, 1, 2, 3].map(|seed| pick(&table, Poke, at(Standing, Click, channels), seed, cooling))
    };
    assert_eq!(picks(3, &[]), [0, 0, 1, 2].map(Rule));
    assert_eq!(picks(1, &[]), [0, 0, 1, 0].map(Rule));
    assert_eq!(picks(2, &[]), [Rule(0); 4]);
    assert_eq!(picks(1, &[0]), [Rule(1); 4]);
    // Busy only if a channel alone held some rule back.
    assert_eq!(picks(2, &[0, 1]), [Busy; 4]);
    assert_eq!(picks(0, &[0, 1, 2]), [OnCooldown; 4]);
}

#[test]
fn the_bound_pet_answers_only_standing_and_only_without_pet_rules() {
    let bound = table(&[rule(Poke, 1, 1)]);
    for origin in Pet.origins() {
        let standing = at(Standing, *origin, 0);
        assert_eq!(
            bound.candidates(Pet, standing),
            ReactionCandidates::PetBinding
        );
        // It has no rule, so no cooldown can hold it back.
        assert_eq!(pick(&bound, Pet, standing, 5, &[0]), Bound);
        let seated = pick(&bound, Pet, at(Sitting, *origin, 0), 0, &[]);
        assert_eq!(seated, NoMatch);
    }
    // One rule replaces it even where that rule cannot answer.
    let authored = table(&[ReactionRule {
        posture: Some(Sitting),
        ..rule(Pet, 1, 1)
    }]);
    let standing = at(Standing, Popup, 0);
    assert_eq!(
        authored.candidates(Pet, standing),
        ReactionCandidates::Rules(vec![])
    );
    assert_eq!(pick(&authored, Pet, standing, 0, &[]), NoMatch);
    assert_eq!(pick(&authored, Pet, at(Sitting, Popup, 0), 0, &[]), Rule(0));
}

#[test]
fn declared_flags_say_what_each_context_can_select() {
    let flags = |rules: &[ReactionRule], pet: bool, can_sit| {
        let table = ReactionTable::new(rules.to_vec(), pet.then(|| play(9)), can_sit, 0).unwrap();
        let mut caps = Capabilities::IDLE;
        table.declare(&mut caps);
        assert!(caps.reactions);
        // Each flag agrees with a request that nothing holds back.
        let answers = |trigger, posture, origin| {
            [false, true].into_iter().any(|ground| {
                let ctx = ReactionContext {
                    ground,
                    ..at(posture, origin, u8::MAX)
                };
                pick(&table, trigger, ctx, 0, &[]) != NoMatch
            })
        };
        let flags = [
            caps.idle_cue_standing,
            caps.idle_cue_sitting,
            caps.standing_pet,
            caps.seated_pet,
            caps.stroke_pet,
        ];
        assert_eq!(
            flags,
            [
                answers(IdleCue, Standing, Routine),
                answers(IdleCue, Sitting, Routine),
                answers(Pet, Standing, Popup),
                answers(Pet, Sitting, Popup),
                answers(Pet, Standing, Stroke) || answers(Pet, Sitting, Stroke),
            ]
        );
        flags.map(u8::from)
    };
    let only = |origin, posture| ReactionRule {
        origin: Some(origin),
        posture,
        ground: Some(true),
        ..rule(Pet, 1, 1)
    };
    let poke = rule(Poke, 1, 1);
    assert_eq!(flags(&[poke], true, true), [0, 0, 1, 0, 1]);
    assert_eq!(flags(&[poke], false, true), [0; 5]);
    let any = [rule(IdleCue, 1, 1), rule(Pet, 1, 1)];
    assert_eq!(flags(&any, false, true), [1; 5]);
    assert_eq!(flags(&any, false, false), [1, 0, 1, 0, 1]);
    assert_eq!(flags(&[only(Developer, None)], true, true), [0; 5]);
    assert_eq!(
        flags(&[only(Popup, Some(Sitting))], true, true),
        [0, 0, 0, 1, 0]
    );
    assert_eq!(
        flags(&[only(Stroke, Some(Sitting))], true, true),
        [0, 0, 0, 0, 1]
    );
    assert_eq!(flags(&[only(Stroke, Some(Sitting))], true, false), [0; 5]);
}

#[test]
fn a_table_the_host_could_not_honor_is_refused() {
    let refused = |rule| ReactionTable::new(vec![rule], None, true, 0).is_err();
    let good = rule(Poke, 1, MAX_REACTION_WEIGHT);
    assert!(!refused(good) && !refused(overlays(Poke, &[7, 0])));
    let long = |duration| ReactionPerformance {
        duration,
        ..play(1)
    };
    let nano = Duration::from_nanos(1);
    let slow = PerformanceTransitions {
        entry_ms: Some(501),
        exit_ms: None,
    };
    for effect in [
        ReactionEffect::Performance(long(Duration::ZERO)),
        ReactionEffect::Performance(long(MAX_REACTION_DURATION + nano)),
        ReactionEffect::Performance(ReactionPerformance {
            transitions: slow,
            ..play(1)
        }),
        overlays(Poke, &[]).effect,
        overlays(Poke, &[3, 3]).effect,
        overlays(Poke, &[8]).effect,
    ] {
        assert!(refused(ReactionRule { effect, ..good }), "{effect:?}");
    }
    let weights = [0, MAX_REACTION_WEIGHT + 1];
    assert!(weights
        .into_iter()
        .all(|weight| refused(rule(Poke, 1, weight))));
    assert!(refused(ReactionRule {
        cooldown: MAX_REACTION_COOLDOWN + nano,
        ..good
    }));
    for trigger in [Pet, Poke, IdleCue] {
        for origin in [Stroke, Popup, Click, Developer, Routine] {
            let rule = ReactionRule {
                origin: Some(origin),
                ..rule(trigger, 1, 1)
            };
            assert_eq!(refused(rule), !trigger.origins().contains(&origin));
        }
    }
    let count = |count: u32| vec![good; count as usize];
    assert!(ReactionTable::new(count(MAX_REACTION_RULES), None, true, 0).is_ok());
    for bad in [0, MAX_REACTION_RULES + 1] {
        assert!(ReactionTable::new(count(bad), None, true, 0).is_err());
    }
    // An unplayable bound pet matters only while it can answer.
    let pet = Some(long(Duration::ZERO));
    assert!(ReactionTable::new(vec![good], pet, true, 0).is_err());
    assert!(ReactionTable::new(vec![rule(Pet, 1, 1)], pet, true, 0).is_ok());
}

fn places(named: u32, elsewhere: bool) -> Option<RegionSet> {
    Some(RegionSet { named, elsewhere })
}

#[test]
fn a_rule_by_place_answers_only_its_places_and_only_a_hand() {
    let table = ReactionTable::new(
        vec![
            ReactionRule {
                region: places(0b01, false),
                ..rule(Poke, 1, 1)
            },
            ReactionRule {
                region: places(0b10, true),
                ..rule(Poke, 2, 3)
            },
            // No place: it answers every click, with no priority below the others.
            rule(Poke, 3, 2),
            ReactionRule {
                region: places(0b11, true),
                ..rule(Pet, 4, 1)
            },
        ],
        None,
        true,
        2,
    )
    .unwrap();
    let ask = |trigger, origin, region| {
        let ctx = ReactionContext {
            region,
            ..at(Standing, origin, 0)
        };
        let picks: Vec<_> = (0..6)
            .map(|seed| pick(&table, trigger, ctx, seed, &[]))
            .collect();
        let candidates = table.candidates(trigger, ctx);
        (candidates, picks)
    };
    let region = |index| TouchRegion::Region(RegionHandle(index));
    let rules = |list: &[usize]| ReactionCandidates::Rules(list.to_vec());
    let of = |list: [u32; 6]| list.map(Rule).to_vec();
    // Weights 1 and 2, then 3 and 2, by the same seeds as ever.
    assert_eq!(
        ask(Poke, Click, region(0)),
        (rules(&[0, 2]), of([0, 2, 2, 0, 2, 2]))
    );
    let second = (rules(&[1, 2]), of([1, 1, 1, 2, 2, 1]));
    assert_eq!(ask(Poke, Click, region(1)), second);
    assert_eq!(ask(Poke, Click, TouchRegion::Elsewhere), second);
    // It cannot be told, or there is no hand: only the rule without a place.
    let plain = (rules(&[2]), of([2; 6]));
    assert_eq!(ask(Poke, Click, TouchRegion::Unavailable), plain);
    for place in [region(0), region(1), TouchRegion::Elsewhere] {
        assert_eq!(ask(Poke, Developer, place), plain);
        assert_eq!(ask(Pet, Popup, place).0, rules(&[]));
        assert_eq!(ask(Pet, Developer, place).0, rules(&[]));
        assert_eq!(ask(Pet, Stroke, place).0, rules(&[3]));
    }
    // A handle that no presenter may give matches nothing, also not by overflow.
    assert_eq!(ask(Poke, Click, region(32)).0, rules(&[2]));
}

#[test]
fn impossible_places_are_refused_and_the_flags_name_what_can_answer() {
    let new = |trigger, origin, region, regions| {
        let rule = ReactionRule {
            origin,
            region,
            ..rule(trigger, 1, 1)
        };
        ReactionTable::new(vec![rule], None, false, regions)
    };
    for (region, regions, good) in [
        (None, 0, true),
        (None, 32, true),
        (None, 33, false),
        (places(1, false), 1, true),
        (places(0, true), 1, true),
        (places(u32::MAX, true), 32, true),
        (places(1 << 31, false), 32, true),
        // Nothing named, not declared, or no list at all.
        (places(0, false), 1, false),
        (places(0b10, false), 1, false),
        (places(1 << 31, false), 31, false),
        (places(1, false), 0, false),
        (places(0, true), 0, false),
    ] {
        for origin in [None, Some(Click)] {
            let built = new(Poke, origin, region, regions);
            assert_eq!(built.is_ok(), good, "{region:?} of {regions}");
        }
    }
    let one = places(1, false);
    for (trigger, origin, good) in [
        (Poke, Some(Developer), false),
        (Pet, None, true),
        (Pet, Some(Stroke), true),
        (Pet, Some(Popup), false),
        (Pet, Some(Developer), false),
        (IdleCue, None, false),
        (IdleCue, Some(Routine), false),
    ] {
        assert_eq!(
            new(trigger, origin, one, 1).is_ok(),
            good,
            "{trigger:?} {origin:?}"
        );
    }

    let flags = |rules: Vec<ReactionRule>, can_sit, regions| {
        let mut caps = Capabilities::IDLE;
        let table = ReactionTable::new(rules, None, can_sit, regions).unwrap();
        table.declare(&mut caps);
        assert_eq!(caps.regions, regions);
        caps
    };
    let poke = |region, posture| ReactionRule {
        region,
        posture,
        ..rule(Poke, 1, 1)
    };
    // Regions alone, or rules without a place, change nothing.
    let caps = flags(vec![poke(None, None)], false, 4);
    assert!(!caps.by_place() && caps.validate().is_ok());
    let caps = flags(vec![poke(one, None)], false, 4);
    assert!(caps.poke_regions && !caps.pet_regions && caps.validate().is_ok());
    // She never sits, so it can never answer.
    assert!(!flags(vec![poke(one, Some(Sitting))], false, 4).by_place());
    assert!(flags(vec![poke(one, Some(Sitting))], true, 4).poke_regions);
    let pet = ReactionRule {
        region: one,
        ..rule(Pet, 1, 1)
    };
    let caps = flags(vec![pet], true, 4);
    // Her menu has no place, so such a rule offers no Pet there.
    assert!(caps.stroke_pet && caps.pet_regions && !caps.poke_regions);
    assert!(!caps.standing_pet && !caps.seated_pet);
    assert!(caps.validate().is_ok());
    // Petting by place without a stroke that could have one.
    let caps = Capabilities {
        stroke_pet: false,
        ..caps
    };
    assert!(caps.validate().is_err());

    let caps = |regions, poke_regions, reactions| Capabilities {
        regions,
        poke_regions,
        reactions,
        ..Capabilities::IDLE
    };
    assert!(caps(32, false, false).validate().is_ok());
    assert!(caps(33, false, false).validate().is_err());
    assert!(caps(0, true, true).validate().is_err());
    assert!(caps(1, true, false).validate().is_err());
}

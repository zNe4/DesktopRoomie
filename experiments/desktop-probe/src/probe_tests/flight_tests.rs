//! Estimator, curve and trajectory. No clock, window or runtime.
use super::*;

const ROOT: Size = Size::new(3840, 1080);
const BOUNDS: Bounds = Bounds::new(10, 1540, 48, 692);
const G: u32 = 1200;
const C: u32 = 3000;

fn fly(release: Point, displacement: [i32; 2], gravity: u32, bounds: Bounds) -> Option<Flight> {
    let throw = Throw {
        gravity,
        launch_strength: C,
    };
    Flight::launch(release, displacement, throw, bounds)
}

type Event = (u32, i32, i32);

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

/// The estimate of press, motions and release at one X time base.
fn estimate(events: &[Event], base: u32) -> Option<[i32; 2]> {
    let at = |&(t, x, y): &Event| (t.wrapping_add(base), Point::new(x, y));
    let (time, point) = at(&events[0]);
    let mut gesture = Gesture::press(time, point, ROOT);
    for event in &events[1..events.len() - 1] {
        let (time, point) = at(event);
        gesture.motion(time, point);
    }
    let (time, point) = at(events.last().unwrap());
    gesture.release(time, point)
}

/// `line` of the reference vectors: 1 px-exact horizontal motion.
fn line(speed: i32, stop: i32, end: i32, x0: i32, step: usize) -> Vec<Event> {
    let x = |t: i32| x0 + speed * t.min(end - stop) / 1000;
    let mut events = vec![(0, x0, 500)];
    events.extend((1..=end - stop).step_by(step).map(|t| {
        let t = t - 1 + step as i32;
        (t as u32, x(t), 500)
    }));
    events.retain(|&(t, ..)| t as i32 <= end - stop);
    events.push((end as u32, x(end), 500));
    events
}

#[test]
fn estimator_matches_the_twelve_frozen_reference_vectors_at_three_time_bases() {
    let fast = line(3000, 0, 300, 100, 1);
    let mut backward = fast[..fast.len() - 2].to_vec();
    backward.extend([(290, 1000, 500), *fast.last().unwrap()]);
    let mut tie = fast[..fast.len() - 1].to_vec();
    tie.push((300, 1003, 500));
    let clipped: Vec<_> = (line(3000, 0, 300, 2950, 1).into_iter())
        .map(|(t, x, y)| (t, x.min(3839), y))
        .collect();
    let mut turned: Vec<_> = (0..=300)
        .map(|t| (t as u32, 100 + 3 * t.min(520 - t), 500))
        .collect();
    turned.push((300, 760, 500));
    let vectors = [
        ("1201 px/s", line(1201, 0, 300, 100, 1), Some([96, 0])),
        ("1180 px/s", line(1180, 0, 300, 100, 1), None),
        ("8 ms events", line(3000, 0, 300, 100, 8), Some([252, 0])),
        ("stop 25 ms", line(3000, 25, 300, 100, 1), Some([165, 0])),
        ("stop 30 ms", line(3000, 30, 300, 100, 1), None),
        ("press only", vec![(0, 100, 500), (60, 400, 500)], None),
        (
            "two motions",
            vec![
                (0, 100, 500),
                (200, 200, 500),
                (230, 400, 500),
                (232, 420, 500),
            ],
            None,
        ),
        ("backward", backward, None),
        ("tie", tie, Some([243, 0])),
        ("right edge", clipped, None),
        ("short", line(3000, 0, 50, 100, 1), Some([150, 0])),
        ("half a turn", turned, None),
    ];
    for (name, events, expected) in vectors {
        for base in [0, u32::MAX - 249, 1 << 31] {
            assert_eq!(estimate(&events, base), expected, "{name} at {base}");
        }
    }
}

/// Differential run against `candidate.py` output, one JSON-free case a line:
/// `root_w root_h t x y ... = none | dx dy`.
#[test]
#[ignore = "needs DESKTOPROOMIE_ESTIMATOR_CASES from the reference script"]
fn estimator_matches_generated_reference_cases() {
    let path = std::env::var("DESKTOPROOMIE_ESTIMATOR_CASES").expect("case file");
    let mut launched = 0;
    let mut cases = 0;
    for case in std::fs::read_to_string(path).unwrap().lines() {
        let (input, expected) = case.split_once(" = ").unwrap();
        let v: Vec<i64> = input.split(' ').map(|v| v.parse().unwrap()).collect();
        let root = Size::new(v[0] as u32, v[1] as u32);
        let events: Vec<_> = (v[2..].chunks(3))
            .map(|e| (e[0] as u32, Point::new(e[1] as i32, e[2] as i32)))
            .collect();
        let mut gesture = Gesture::press(events[0].0, events[0].1, root);
        for &(time, at) in &events[1..events.len() - 1] {
            gesture.motion(time, at);
        }
        let &(time, at) = events.last().unwrap();
        let actual = gesture.release(time, at);
        let actual = actual.map_or("none".into(), |[x, y]| format!("{x} {y}"));
        assert_eq!(actual, expected, "{case}");
        launched += usize::from(expected != "none");
        cases += 1;
    }
    println!("{cases} cases agree, {launched} of them throws");
    assert!(launched > 0 && launched < cases);
}

#[test]
fn any_skipped_motion_makes_the_release_gentle_and_samples_stay_bounded() {
    let mut gesture = Gesture::press(0, Point::new(100, 500), ROOT);
    for t in 1..=5000 {
        gesture.motion(t, Point::new(100 + 2 * (t % 900) as i32, 500));
        assert!(gesture.samples.len() <= WINDOW as usize + 2);
    }
    let mut spoiled = gesture.clone();
    assert!(gesture.release(5001, Point::new(1102, 500)).is_some());
    spoiled.spoil();
    assert_eq!(spoiled.release(5001, Point::new(1102, 500)), None);
}

#[test]
fn curve_keeps_direction_and_order_and_never_reaches_its_limit() {
    let mut previous = 0.0;
    for length in 96..4000 {
        let [x, y] = launch_velocity([length * 3, -length * 4], C);
        let speed = x.hypot(y);
        assert!(speed > previous && speed < f64::from(C));
        let turn = (y.atan2(x) - (-4f64).atan2(3.0)).abs().to_degrees();
        assert!(turn < 1e-9);
        previous = speed;
    }
    // The design's table: raw 1200 px/s launches at 857.
    let [x, _] = launch_velocity([96, 0], C);
    assert_eq!(x.round(), 857.0);
}

fn random(state: &mut u64) -> f64 {
    // SplitMix64, uniform in [0, 1).
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut bits = *state;
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((bits ^ (bits >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn whole(state: &mut u64, low: i32, high: i32) -> i32 {
    low + (random(state) * f64::from(high - low + 1)) as i32
}

#[test]
fn path_contacts_place_and_duration_are_the_same_at_any_rate_and_stall() {
    let mut seed = 20261223;
    for _ in 0..1500 {
        let release = Point::new(
            whole(&mut seed, BOUNDS.min_x - 200, BOUNDS.max_x + 170),
            whole(&mut seed, BOUNDS.min_y - 130, BOUNDS.max_y + 240),
        );
        let displacement = [whole(&mut seed, -900, 900), whole(&mut seed, -900, 900)];
        let gravity = [600, 1200, 3600, 9600][whole(&mut seed, 0, 3) as usize];
        let Some(flight) = fly(release, displacement, gravity, BOUNDS) else {
            continue;
        };
        let end = flight.duration();
        let mut reference = flight;
        let landing = reference.at(end);
        assert!(landing.landed && landing.clear);
        assert_eq!(landing.target.y, BOUNDS.max_y);
        assert!(!flight.clone().at(end - Duration::from_nanos(2)).landed);
        let contacts: Vec<_> = reference.contacts().collect();
        assert!((1..=3).contains(&contacts.len()));
        assert_eq!(contacts.last().unwrap().0, Contact::Floor);
        for hz in [4, 15, 60, 144, 0] {
            let mut sampled = flight;
            let mut time = Duration::ZERO;
            let step = loop {
                time += match hz {
                    // Random waits, one of them a 400 ms stall.
                    0 => ms(whole(&mut seed, 1, 400) as u64),
                    hz => Duration::from_secs(1) / hz,
                };
                let step = sampled.at(time);
                let direct = flight.clone().at(time);
                assert_eq!(step, direct, "history must not matter");
                if step.clear {
                    assert!(BOUNDS.contains(step.target));
                }
                if step.landed {
                    break step;
                }
                assert!(time < end);
            };
            assert_eq!(step, landing);
            assert_eq!(sampled.contacts().collect::<Vec<_>>(), contacts);
        }
    }
}

#[test]
fn trajectory_agrees_with_small_step_integration() {
    let mut seed = 7;
    for _ in 0..12 {
        let start = Point::new(whole(&mut seed, 10, 1540), whole(&mut seed, 48, 692));
        let displacement = [whole(&mut seed, -500, 500), whole(&mut seed, -500, 500)];
        let mut path = Trajectory::new(start, launch_velocity(displacement, C), G, BOUNDS);
        let (mut x, mut y) = (f64::from(start.x), f64::from(start.y));
        let [mut vx, mut vy] = launch_velocity(displacement, C);
        let h = 2e-5;
        let mut t = 0.0;
        while y < f64::from(BOUNDS.max_y) || vy < 0.0 {
            y += vy * h + 0.5 * f64::from(G) * h * h;
            vy += f64::from(G) * h;
            x += vx * h;
            t += h;
            if x <= f64::from(BOUNDS.min_x) || x >= f64::from(BOUNDS.max_x) {
                x = x.clamp(BOUNDS.min_x.into(), BOUNDS.max_x.into());
                vx = 0.0;
            }
            if y <= f64::from(BOUNDS.min_y) {
                y = BOUNDS.min_y.into();
                vy = vy.max(0.0);
            }
        }
        let landing = path.at(f64::INFINITY);
        assert!((landing[0] - x).abs() < 0.2, "{landing:?} {x}");
        assert!((path.since - t).abs() < 2e-4, "{} {t}", path.since);
    }
}

#[test]
fn launch_velocity_and_a_contact_at_the_start_are_separate() {
    let b = BOUNDS;
    let xs = [b.min_x - 90, b.min_x, 700, b.max_x, b.max_x + 90];
    let ys = [b.min_y - 90, b.min_y, 300, b.max_y - 1];
    for x in xs {
        for y in ys {
            for displacement in [[200, -200], [-200, -200], [200, 200], [-200, 200]] {
                let flight = fly(Point::new(x, y), displacement, G, b).unwrap();
                let launch = launch_velocity(displacement, C);
                assert_eq!(flight.launch, launch);
                assert_eq!(flight.displacement, displacement);
                let start = b.clamp(Point::new(x, y));
                let wall = (start.x == b.min_x && launch[0] < 0.0)
                    || (start.x == b.max_x && launch[0] > 0.0);
                let ceiling = start.y == b.min_y && launch[1] < 0.0;
                assert_eq!(
                    flight.first_velocity(),
                    [
                        if wall { 0.0 } else { launch[0] },
                        if ceiling { 0.0 } else { launch[1] },
                    ]
                );
                let at_start = flight.contacts().filter(|(_, t)| *t == 0.0).count();
                assert_eq!(at_start, usize::from(wall) + usize::from(ceiling));
            }
        }
    }
}

#[test]
fn a_throw_that_never_leaves_its_pixel_is_no_flight() {
    let b = BOUNDS;
    let launch = |x, y, d| fly(Point::new(x, y), d, G, b);
    // Resting on the floor, or released below it: level and downward.
    for y in [b.max_y, b.max_y + 100] {
        for d in [[200, 0], [-200, 0], [0, 200], [200, 200]] {
            assert!(launch(700, y, d).is_none(), "{y} {d:?}");
        }
        // Any real hop still flies, however low.
        assert!(launch(700, y, [400, -7]).is_some());
    }
    // Into the corner: the upward part is less than half a pixel.
    let hop = |up: i32| launch(b.max_x, b.max_y, [1000, -up]);
    assert!(hop(12).is_none());
    assert!(hop(40).is_some());
    // Above the floor she always falls at least.
    assert!(launch(b.max_x, b.min_y, [200, -200]).is_some());
}

#[test]
fn the_no_movement_rule_agrees_with_fine_sampling() {
    let b = BOUNDS;
    let mut seed = 99;
    let mut still = 0;
    for case in 0..600 {
        let start = Point::new(
            [b.min_x, b.max_x, 700][case % 3],
            [b.max_y, b.max_y, b.max_y - 1, b.min_y][case % 4],
        );
        let displacement = [whole(&mut seed, -900, 900), whole(&mut seed, -45, 45)];
        let velocity = launch_velocity(displacement, C);
        let mut path = Trajectory::new(start, velocity, G, b);
        let moves = path.moves(start);
        let mut time = 0.0;
        let mut seen = pixel(path.at(f64::INFINITY)) != start;
        path = Trajectory::new(start, velocity, G, b);
        while !seen && !path.landed {
            time += 1e-5;
            seen = pixel(path.at(time)) != start;
        }
        assert_eq!(moves, seen, "{start:?} {displacement:?}");
        still += usize::from(!moves);
    }
    assert!(still > 50);
}

#[test]
fn the_release_offset_starts_exactly_there_and_ends_after_200_ms() {
    let b = BOUNDS;
    let release = Point::new(b.max_x + 160, b.min_y - 120);
    let mut flight = fly(release, [-300, -40], G, b).unwrap();
    let mut plain = fly(b.clamp(release), [-300, -40], G, b).unwrap();
    assert!(flight.starts_outside() && !plain.starts_outside());
    let start = flight.at(Duration::ZERO);
    assert_eq!(start.target, release);
    assert!(!start.clear);
    for t in 1..200 {
        let (with, without) = (flight.at(ms(t)), plain.at(ms(t)));
        assert!(!with.clear && without.clear);
        assert!(with.target.x >= without.target.x && with.target.y <= without.target.y);
    }
    assert_eq!(flight.at(ms(200)), plain.at(ms(200)));

    // Touching down before the offset has finished does not land her early.
    let low = Point::new(700, b.max_y + 150);
    let mut skim = fly(low, [400, -7], G, b).unwrap();
    assert!(skim.path.landed || skim.duration() == RETURN);
    assert!(!skim.at(ms(199)).landed);
    let end = skim.at(ms(200));
    assert!(end.landed && end.clear && end.target.y == b.max_y);
}

#[test]
fn extreme_gravity_and_bounds_stay_finite() {
    let wide = Bounds::new(-32768, 32767, -32768, 32767);
    for gravity in [1, u32::MAX] {
        for displacement in [[96, 0], [-32000, -32000], [0, -96], [32000, 1]] {
            let start = Point::new(0, 0);
            let mut flight = fly(start, displacement, gravity, wide).unwrap();
            let end = flight.duration();
            assert!(end < Duration::from_secs(10_000));
            let landing = flight.at(end);
            assert!(landing.landed && wide.contains(landing.target));
        }
    }
}

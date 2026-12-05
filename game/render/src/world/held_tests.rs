//! `XrHeld`: a headset draws its hands at each frame's own pose, whatever the
//! tick and display rates.
use super::*;
use exact_game::{Parent, Present, Visible, XrHand, XrHeld, XrInput, XrStage};
use glam::Mat4;

const TILT: f32 = 0.6;
/// A panel over the hand, and how it turns as it opens.
const OVER: Vec3 = Vec3::new(0., 0.12, 0.);

fn stage(w: &World) -> XrStage {
    XrStage {
        center: Vec3::new(3., 0., -2.),
        scale: 0.05,
        yaw: 0.2 + w.tick() as f32 * 0.002,
        position: Vec3::new(0.1, 0.8, -0.9),
        extent: 24.,
    }
}
struct Hands;
impl Game for Hands {
    const ID: &'static str = "xr-held";
    type Args = ();
    fn setup(w: &mut World, _: &()) {
        let space = w.spawn_named("space", Transform::default());
        for name in ["hand", "ray", "panel", "mark", "free"] {
            w.spawn_named(
                name,
                (Parent(space), Transform::default(), Mesh::cube(0.05)),
            );
        }
        let at = |w: &World, name: &str| Parent(w.named(name).unwrap());
        let (hand, panel) = (at(w, "hand"), at(w, "panel"));
        w.spawn_named(
            "part",
            (hand, Transform::at(0., 0.02, -0.03), Mesh::cube(0.01)),
        );
        w.spawn_named(
            "hidden",
            (hand, Transform::default(), Mesh::cube(0.01), Visible(false)),
        );
        w.spawn_named(
            "button",
            (panel, Transform::at(0.04, 0., 0.003), Mesh::cube(0.01)),
        );
    }
    fn tick(w: &mut World, input: &Input, _: &()) {
        let stage = stage(w);
        let right = *input.xr().hand(XrHand::Right);
        let open = 1. / (1. + w.tick() as f32 * 0.05);
        let (o, d) = right.aim.ray();
        // The mark lies on a wall two metres off, across +Z.
        let along = (-2. - o.z) / d.z;
        for (name, position, rotation) in [
            ("hand", right.grip.position, right.grip.rotation),
            ("free", right.grip.position, right.grip.rotation),
            ("ray", right.aim.position, right.aim.rotation),
            (
                "panel",
                right.grip.position + OVER,
                Quat::from_rotation_x(TILT * open),
            ),
            ("mark", o + d * along, Quat::IDENTITY),
        ] {
            let mut t = w.require_mut::<Transform>(w.named(name).unwrap());
            (t.position, t.rotation) = (position, rotation);
        }
        *w.require_mut::<Transform>(w.named("space").unwrap()) = Transform {
            position: stage.to_world(Vec3::ZERO),
            rotation: stage.rotation_to_world(Quat::IDENTITY),
            scale: Vec3::splat(1. / stage.metres_per_unit()),
        };
    }
    fn present(p: &mut Present<'_>, _: &()) {
        let right = XrHand::Right;
        let mark = XrHeld::Landing {
            aim: right,
            carried: None,
        };
        for (name, held) in [
            ("hand", XrHeld::Grip(right)),
            ("ray", XrHeld::Aim(right)),
            ("panel", XrHeld::Carried(right)),
            ("mark", mark),
        ] {
            p.insert(p.named(name).unwrap(), held);
        }
    }
}

/// A hand sweeping at about a metre a second and turning as it goes.
fn hands(ms: f64) -> XrInput {
    let t = ms as f32 / 1000.;
    let mut input = XrInput::default();
    let right = input.hand_mut(XrHand::Right);
    (right.active, right.tracked) = (true, true);
    right.grip.position = Vec3::new((t * 4.).sin() * 0.25, 1.1 + (t * 3.).cos() * 0.1, -0.3);
    right.grip.rotation = Quat::from_rotation_y((t * 5.).sin() * 0.4);
    right.aim = right.grip;
    right.aim.position.z -= 0.05;
    input
}

#[test]
fn hands_are_drawn_at_the_frames_own_pose_and_leave_the_world_alone() {
    for display in [72., 90.] {
        let mut sim = Sim::<Hands>::new(()).unwrap();
        sim.frame_period(1000. / display);
        let (mut feed, mut writes) = (Feed::default(), Recording::default());
        feed.feed_to(sim.world(), &mut writes).unwrap();
        sim.advance(0., Clock::Live);
        let (mut trailed, mut last_tilt) = (0f32, f32::MAX);
        for n in 1..=300 {
            let (shown, now) = (
                hands(f64::from(n) * 1000. / display),
                f64::from(n - 1) * 1000. / display,
            );
            // As the headset reports them: stamped with the last frame's
            // time, so this frame's is there before it draws.
            sim.input(exact_game::InputEvent::Xr {
                input: shown,
                at_ms: now,
                player: 0,
            });
            sim.advance_with(now + 1000. / display, Clock::Live, |w, left| {
                if left < 2 {
                    feed.feed_to(w, &mut writes).unwrap();
                }
            });
            if n < 10 {
                continue;
            }
            let (hash, save) = (sim.world().hash(), sim.save().unwrap());
            assert!(feed.xr_held());
            feed.xr_input(sim.frame_xr());
            let (world, alpha) = (sim.world(), sim.alpha());
            let frame = feed.frame(world, alpha, 1.);
            let at = |name: &str| {
                let e = world.named(name).unwrap();
                frame.attachments.iter().find(|a| a.entity == e)
            };
            // Where the frame's own stage places the reference space.
            let space = {
                let e = world.named("space").unwrap();
                let now = *world.require::<Transform>(e);
                let older = XrStage {
                    yaw: stage(world).yaw - 0.004,
                    ..stage(world)
                };
                let before = Transform {
                    position: older.to_world(Vec3::ZERO),
                    rotation: older.rotation_to_world(Quat::IDENTITY),
                    scale: now.scale,
                };
                // The tick ran at its own number, one before the world's.
                let of = |t: Transform| {
                    Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.position)
                };
                of(scene::interpolate([before, now], alpha))
            };
            let here = |name: &str| space.inverse() * at(name).unwrap().matrix;
            let right = shown.hand(XrHand::Right);
            let error = |a: Vec3, b: Vec3| assert!((a - b).length() < 2e-4, "{n}: {a} {b}");
            error(here("hand").w_axis.truncate(), right.grip.position);
            error(here("ray").w_axis.truncate(), right.aim.position);
            error(
                here("part").w_axis.truncate(),
                right.grip.point(Vec3::new(0., 0.02, -0.03)),
            );
            let forward = -here("ray").z_axis.truncate().normalize();
            assert!((forward - right.aim.forward()).length() < 1e-3);
            // A panel is carried, and goes on turning between its ticks.
            let panel = here("panel");
            error(panel.w_axis.truncate(), right.grip.position + OVER);
            let tilt = panel.z_axis.y / panel.z_axis.truncate().length();
            assert!(-tilt < last_tilt, "{n}: {tilt} {last_tilt}");
            last_tilt = -tilt;
            error(
                here("button").w_axis.truncate(),
                panel.transform_point3(Vec3::new(0.04, 0., 0.003)),
            );
            // The mark is on the frame's ray, and still on the wall.
            let mark = here("mark").w_axis.truncate();
            let (o, d) = right.aim.ray();
            error(mark, o + d * ((-2. - o.z) / d.z));
            assert!((mark.z + 2.).abs() < 2e-4);
            // What is not shown, or not held, is left to its ticks.
            assert!(at("hidden").is_none() && at("free").is_none() && at("space").is_none());
            let free = {
                let e = world.named("free").unwrap();
                space.inverse().transform_point3(
                    writes
                        .position(e, true)
                        .lerp(writes.position(e, false), alpha),
                )
            };
            trailed = trailed.max((free - right.grip.position).length());
            assert_eq!(sim.world().hash(), hash);
            assert_eq!(sim.save().unwrap(), save);
        }
        println!(
            "{display} Hz: an entity not held trails its hand by up to {:.1} mm",
            trailed * 1000.
        );
        assert!(trailed > 0.003, "{trailed}");
        // A frame with no headset draws them as ticked.
        assert!(feed
            .frame(sim.world(), sim.alpha(), 1.)
            .attachments
            .is_empty());
    }
}

#[test]
fn a_hand_moves_on_while_its_world_stands_still() {
    let mut sim = Sim::<Hands>::new(()).unwrap();
    let (mut feed, mut writes) = (Feed::default(), Recording::default());
    sim.xr(hands(0.));
    sim.run(100.);
    feed.feed_to(sim.world(), &mut writes).unwrap();
    let hand = sim.world().named("hand").unwrap();
    let mut seen = Vec::new();
    for ms in [0., 80.] {
        sim.xr(hands(ms));
        // Fed again in the same tick, as an asset's arrival does.
        feed.feed_to(sim.world(), &mut writes).unwrap();
        feed.xr_input(sim.frame_xr());
        let frame = feed.frame(sim.world(), 1., 1.);
        seen.push(
            frame
                .attachments
                .iter()
                .find(|a| a.entity == hand)
                .unwrap()
                .pose
                .position,
        );
    }
    let moved =
        hands(80.).hand(XrHand::Right).grip.position - hands(0.).hand(XrHand::Right).grip.position;
    let metres = (seen[1] - seen[0]).length() * 0.05;
    assert!((metres - moved.length()).abs() < 1e-4, "{metres} {moved}");
}

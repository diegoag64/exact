//! Entities drawn at a headset controller's pose in this frame, not the last
//! tick's (`exact_game::XrHeld`): each keeps its place relative to the
//! controller between ticks, and the frame's own controller places it.
use super::*;
use exact_game::{Affine3A, XrHeld, XrInput};

#[derive(Default)]
pub(crate) struct Held {
    roots: Vec<Root>,
    /// The headset's newest report (`Sim::frame_xr`), for one frame.
    pub newest: Option<XrInput>,
}
struct Root {
    entity: Entity,
    held: XrHeld,
    /// The reference space in the world: its parent.
    space: [Transform; 2],
    /// It and what is shown under it, relative to the hand.
    kids: Vec<History>,
}

impl Held {
    pub fn any(&self) -> bool {
        !self.roots.is_empty()
    }

    pub fn feed(
        &mut self,
        w: &World,
        poses: &PoseRows<'_>,
        next_tick: bool,
        chains: Option<&ParentChanges>,
    ) {
        let old = std::mem::take(&mut self.roots);
        let Some(input) = w.try_resource::<XrInput>().map(|x| *x) else {
            return;
        };
        for (entity, &held) in w.query::<&XrHeld>().iter() {
            if !poses.is_visible(entity) {
                continue;
            }
            let was = old.iter().find(|r| r.entity == entity && r.held == held);
            // The same tick fed again (a paused game's frame, an asset's
            // arrival): the hand may have moved on since the tick placed
            // these, so they keep the places the tick gave them.
            if let Some(was) = was.filter(|_| !next_tick) {
                self.roots.push(Root {
                    kids: was.kids.clone(),
                    ..*was
                });
                continue;
            }
            let space = (poses.parents.get(entity))
                .and_then(|p| poses.drawn(p.0))
                .unwrap_or(Affine3A::IDENTITY);
            let to_hand = (space * held.anchor(&input)).inverse();
            let mut kids = Vec::with_capacity(was.map_or(1, |w| w.kids.len()));
            let mut walk = vec![entity];
            while let Some(e) = walk.pop() {
                // Tools may edit a cycle into the parents.
                if kids.len() > w.len() {
                    break;
                }
                if e != entity && !poses.shown(e) {
                    continue;
                }
                walk.extend(w.children(e));
                let Some(drawn) = poses.drawn(e) else {
                    continue;
                };
                let now = decompose(to_hand * drawn);
                // What only now shows, or teleported, starts where it stands.
                let before = was
                    .and_then(|r| r.kids.iter().find(|k| k.entity == e))
                    .filter(|_| !poses.snap_in(e, chains))
                    .map_or(now, |k| k.curr);
                kids.push(History {
                    entity: e,
                    prev: before,
                    curr: now,
                });
            }
            let space = decompose(space);
            self.roots.push(Root {
                entity,
                held,
                space: [was.map_or(space, |r| r.space[1]), space],
                kids,
            });
        }
    }

    pub fn frame(&mut self, out: &mut Vec<DisplayedAttachment>, alpha: f32) {
        let Some(input) = self.newest.take() else {
            return;
        };
        for root in &self.roots {
            let Some(own) = root.kids.first().filter(|k| k.entity == root.entity) else {
                continue;
            };
            let space = matrix(interpolate(root.space, alpha));
            let mut hand = Mat4::from(root.held.anchor(&input));
            let own = hand * matrix(own.at(alpha));
            let slide = root.held.slide(
                &input,
                own.w_axis.truncate(),
                own.z_axis.truncate().normalize_or(Vec3::Z),
            );
            hand = Mat4::from_translation(slide) * hand;
            for kid in &root.kids {
                let matrix = space * hand * matrix(kid.at(alpha));
                if !matrix.is_finite() {
                    continue;
                }
                let (scale, rotation, position) = matrix.to_scale_rotation_translation();
                let drawn = DisplayedAttachment {
                    entity: kid.entity,
                    pose: Transform {
                        scale,
                        rotation,
                        position,
                    },
                    matrix,
                };
                match out.iter_mut().find(|a| a.entity == kid.entity) {
                    Some(a) => *a = drawn,
                    None => out.push(drawn),
                }
            }
        }
    }
}

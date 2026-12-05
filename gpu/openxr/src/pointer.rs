//! The panel an app's page stands on (`docs/quest.md`, "The page on a panel"):
//! where the canvas asked for it, and a controller as a finger on it.

use crate::pose::rotate;
use crate::script::{button, XrHand, XrInput};

/// How far a press may wander before it is a drag, as a share of the panel's
/// distance along the ray: pulling a trigger turns the hand a little.
const STEADY: f32 = 0.02;

/// How far a thumbstick let go of may lean, of all the way.
const REST: f32 = 0.2;

/// Where the canvas asked for the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The hand that carries it (0 left, 1 right), or none: it stands.
    pub hand: Option<usize>,
    /// Its middle in the reference space, metres, from the hand's grip where
    /// one carries it.
    pub at: [f32; 3],
    /// Its turn in the reference space, a unit quaternion; it faces its +Z.
    pub turn: [f32; 4],
    /// Metres.
    pub width: f32,
    /// Where on the page what it shows begins, and how much that is: shares of
    /// the page's width and height, from the top left.
    pub from: [f32; 2],
    pub part: [f32; 2],
}

impl Default for Place {
    /// The whole page, upright ahead of where the person started, a little over
    /// a seated eye's height.
    fn default() -> Self {
        Self {
            hand: None,
            at: [0.0, 1.5, -1.5],
            turn: [0.0, 0.0, 0.0, 1.0],
            width: 1.5,
            from: [0.0, 0.0],
            part: [1.0, 1.0],
        }
    }
}

impl Place {
    /// `{"page":true}` (the default place), `{"page":false}` (nowhere), or a
    /// place, its members in any order, `hand` and `from` optional:
    /// `{"page":{"hand":"left","at":[0,0.2,0],"turn":[0,0,0,1],"width":0.2,"from":[0.5,0],"part":[0.5,1]}}`.
    /// None for any other request.
    pub fn parse(request: &str) -> Option<Option<Place>> {
        match request.strip_prefix("{\"page\":")?.strip_suffix('}')? {
            "true" => return Some(Some(Place::default())),
            "false" => return Some(None),
            _ => {}
        }
        fn numbers<const N: usize>(request: &str, key: &str) -> Option<[f32; N]> {
            let key = format!("\"{key}\":");
            let rest = &request[request.find(&key)? + key.len()..];
            let rest = rest.strip_prefix('[').unwrap_or(rest);
            let mut each = rest
                .split([',', ']', '}'])
                .map(|n| n.trim().parse::<f32>().ok().filter(|n| n.is_finite()));
            let mut out = [0.0; N];
            for n in &mut out {
                *n = each.next()??;
            }
            Some(out)
        }
        let [width] = numbers(request, "width")?;
        // A Quest's runtime refuses a quaternion a hundred-thousandth off a
        // unit's length, which its digits here can be.
        let turn: [f32; 4] = numbers(request, "turn")?;
        let length = turn.iter().map(|n| n * n).sum::<f32>().sqrt();
        let part: [f32; 2] = numbers(request, "part")?;
        let from = numbers(request, "from").unwrap_or([0.0; 2]);
        let place = Place {
            hand: (0..2).find(|i| request.contains(["\"left\"", "\"right\""][*i])),
            at: numbers(request, "at")?,
            turn: turn.map(|n| n / length),
            width,
            from,
            part,
        };
        let on_page = |i: usize| from[i] >= 0.0 && part[i] > 0.0 && from[i] + part[i] < 1.0001;
        let sound = length > 0.0 && width > 0.0 && on_page(0) && on_page(1);
        sound.then_some(Some(place))
    }

    /// What it shows of a page `page` pixels in size: its left and top, its
    /// width and height.
    pub fn rect(&self, page: (i32, i32)) -> [i32; 4] {
        let [x, y, w, h] = [self.from[0], self.from[1], self.part[0], self.part[1]];
        let (wide, tall) = (page.0 as f32, page.1 as f32);
        [x * wide, y * tall, w * wide, h * tall].map(|n| n as i32)
    }

    /// The panel there this frame, for a page `page` pixels in size.
    pub fn face(&self, page: (i32, i32), input: &XrInput) -> Face {
        let from = self.hand.map_or([0.0; 3], |i| input.hands[i].grip.position);
        let tall = page.1 as f32 * self.part[1] / (page.0 as f32 * self.part[0]);
        Face {
            hand: self.hand,
            middle: [0, 1, 2].map(|i| from[i] + self.at[i]),
            turn: self.turn,
            size: [self.width, self.width * tall],
        }
    }
}

/// A panel in the reference space, seen from its +Z.
#[derive(Debug, Clone, Copy)]
pub struct Face {
    /// The hand that carries it, which cannot point at it.
    pub hand: Option<usize>,
    pub middle: [f32; 3],
    pub turn: [f32; 4],
    /// Its width and height, metres.
    pub size: [f32; 2],
}

/// Where a hand points, in the panel's width and height from its top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub at: [f32; 2],
    pub pressed: bool,
    /// How hard its thumbstick is pushed, right and down the page, each in
    /// `[-1, 1]`.
    pub push: [f32; 2],
}

/// A thumbstick's push, right and down: none near rest, and along the way it
/// leans most, so that a list going down does not drift sideways.
fn push([x, y]: [f32; 2]) -> [f32; 2] {
    let hard = |lean: f32| {
        ((lean.abs() - REST) / (1.0 - REST))
            .clamp(0.0, 1.0)
            .copysign(lean)
    };
    if x.abs() > y.abs() {
        [hard(x), 0.0]
    } else {
        [0.0, hard(-y)]
    }
}

/// A trigger or a thumbstick: whether it is held, and is the panel's.
#[derive(Clone, Copy)]
struct Control {
    held: bool,
    taken: bool,
}

impl Control {
    /// It belongs where its hand pointed as it was last taken up, until it is
    /// let go of. True where that is now.
    fn frame(&mut self, held: bool, on_panel: bool) -> bool {
        let began = held && !self.held;
        self.held = held;
        if began || !held {
            self.taken = on_panel;
        }
        began
    }
}

impl Face {
    /// Where hand `i`'s ray meets the panel's plane, on the panel or past its
    /// edge, and how far along the ray.
    fn meets(&self, i: usize, hand: &XrHand) -> Option<([f32; 2], f32)> {
        if !(hand.active && hand.tracked) || self.hand == Some(i) {
            return None;
        }
        let [x, y, z, w] = self.turn;
        let to_panel = |v| rotate([-x, -y, -z, w], v);
        let from = to_panel([0, 1, 2].map(|i| hand.aim.position[i] - self.middle[i]));
        let along = to_panel(hand.aim.forward());
        let far = -from[2] / along[2];
        (along[2] < 0.0 && far > 0.0).then(|| {
            let at = [from[0] + along[0] * far, from[1] + along[1] * far];
            (
                [0.5 + at[0] / self.size[0], 0.5 - at[1] / self.size[1]],
                far,
            )
        })
    }
}

/// The one finger two hands have: the hand that last pressed or pushed its
/// thumbstick, else the one that points at the panel.
pub struct Pointer {
    hand: usize,
    /// Where the press that is down began, until it is a drag.
    began: Option<[f32; 2]>,
    pressed: bool,
    triggers: [Control; 2],
    sticks: [Control; 2],
    last: [f32; 2],
}

impl Default for Pointer {
    /// What is held already stays the canvas's.
    fn default() -> Self {
        let held = Control {
            held: true,
            taken: false,
        };
        Self {
            hand: 1,
            began: None,
            pressed: false,
            triggers: [held; 2],
            sticks: [held; 2],
            last: [0.5; 2],
        }
    }
}

impl Pointer {
    /// One frame's point on `face`, and `input` without the triggers and
    /// thumbsticks that are the panel's: those of hands pointing at it, until
    /// let go of if taken up there. One taken up elsewhere stays the canvas's.
    pub fn frame(&mut self, face: &Face, input: &mut XrInput) -> Option<Point> {
        let met = [0, 1].map(|i| face.meets(i, &input.hands[i]));
        let on = met.map(|met| {
            let (at, _) = met?;
            at.iter().all(|c| (0.0..=1.0).contains(c)).then_some(at)
        });
        let mut released = false;
        let mut pushes = [[0.0; 2]; 2];
        for (i, hand) in input.hands.iter_mut().enumerate() {
            let down = hand.buttons & button::TRIGGER != 0;
            let began = self.triggers[i].frame(down, on[i].is_some());
            if let (true, false, Some(at)) = (began, self.pressed, on[i]) {
                (self.hand, self.pressed, self.began) = (i, true, Some(at));
            } else if !down && self.pressed && self.hand == i {
                (self.pressed, released) = (false, true);
            }
            if self.triggers[i].taken {
                hand.trigger = 0.0;
                hand.buttons &= !button::TRIGGER;
            }
            let pushed = push(hand.stick);
            let leans = pushed != [0.0; 2] || hand.buttons & button::STICK != 0;
            if self.sticks[i].frame(leans, on[i].is_some()) && on[i].is_some() && !self.pressed {
                self.hand = i;
            }
            if self.sticks[i].taken {
                pushes[i] = pushed;
                hand.stick = [0.0; 2];
                hand.buttons &= !button::STICK;
            }
        }
        if !(self.pressed || released) {
            if on[self.hand].is_none() && on[1 - self.hand].is_some() {
                self.hand = 1 - self.hand;
            }
            return on[self.hand].map(|at| Point {
                at,
                pressed: false,
                push: pushes[self.hand],
            });
        }
        // A press keeps to the panel's edge when the hand leaves it.
        let hand = &input.hands[self.hand];
        if !hand.active {
            self.pressed = false;
            return None;
        }
        let (at, far) = met[self.hand].map_or((self.last, 0.0), |(at, far)| {
            (at.map(|c| c.clamp(0.0, 1.0)), far)
        });
        let moved = |from: [f32; 2]| {
            let away = [0, 1].map(|i| (at[i] - from[i]) * face.size[i]);
            away[0].hypot(away[1]) > STEADY * far
        };
        self.began = self.began.filter(|from| !moved(*from));
        self.last = self.began.unwrap_or(at);
        Some(Point {
            at: self.last,
            pressed: self.pressed,
            push: [0.0; 2],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::XrPose;

    const FACE: Face = Face {
        hand: None,
        middle: [0.0, 1.3, -1.5],
        turn: [0.0, 0.0, 0.0, 1.0],
        size: [1.6, 0.9],
    };

    /// The right hand at the panel's height, pointing `x` metres right of its
    /// middle.
    fn right(x: f32, trigger: bool) -> XrInput {
        let mut input = XrInput::default();
        input.hands[1] = XrHand {
            active: true,
            tracked: true,
            aim: XrPose::looking([0.0, 1.3, 0.0], [x, 0.0, -1.5], [0.0, 1.0, 0.0]),
            trigger: f32::from(trigger),
            buttons: if trigger { button::TRIGGER } else { 0 },
            ..Default::default()
        };
        input
    }

    /// The point's x on the panel and its press, and whether the canvas hears
    /// the trigger.
    fn frame(pointer: &mut Pointer, x: f32, trigger: bool) -> (Option<(f32, bool)>, bool) {
        let mut input = right(x, trigger);
        let point = pointer.frame(&FACE, &mut input);
        (
            point.map(|p| ((p.at[0] * 100.0).round() / 100.0, p.pressed)),
            input.hands[1].buttons != 0 && input.hands[1].trigger > 0.0,
        )
    }

    #[test]
    fn a_trigger_on_the_panel_presses_there_and_not_in_the_canvas() {
        let mut pointer = Pointer::default();
        let f = &mut pointer;
        assert_eq!(frame(f, 0.4, false), (Some((0.75, false)), false));
        assert_eq!(frame(f, 0.4, true), (Some((0.75, true)), false));
        // A small turn of the hand moves nothing; a larger one drags, as far
        // as the panel's edge.
        assert_eq!(frame(f, 0.42, true), (Some((0.75, true)), false));
        assert_eq!(frame(f, 0.0, true), (Some((0.5, true)), false));
        assert_eq!(frame(f, 5.0, true), (Some((1.0, true)), false));
        assert_eq!(frame(f, 5.0, false), (Some((1.0, false)), false));
        assert_eq!(frame(f, 5.0, false), (None, false));
    }

    #[test]
    fn a_trigger_pressed_off_the_panel_stays_the_canvass() {
        let mut pointer = Pointer::default();
        let f = &mut pointer;
        assert_eq!(frame(f, 5.0, true), (None, true));
        assert_eq!(frame(f, 0.0, true), (Some((0.5, false)), true));
        assert_eq!(frame(f, 0.0, false), (Some((0.5, false)), false));
        assert_eq!(frame(f, 0.0, true), (Some((0.5, true)), false));
    }

    #[test]
    fn a_thumbstick_scrolls_where_its_hand_points_and_is_not_the_canvass() {
        let mut pointer = Pointer::default();
        // The right hand `x` right of the middle, its stick leaning so: how it
        // pushes the page, and the stick the canvas hears.
        let mut frame = |x: f32, lean: [f32; 2]| {
            let mut input = right(x, false);
            input.hands[1].stick = lean;
            let point = pointer.frame(&FACE, &mut input);
            (
                point.map(|p| p.push.map(|n| (n * 100.0).round() / 100.0)),
                input.hands[1].stick,
            )
        };
        const REST: [f32; 2] = [0.0; 2];
        // Held since before the panel was there.
        assert_eq!(frame(0.0, [0.0, -1.0]), (Some(REST), [0.0, -1.0]));
        assert_eq!(frame(0.0, [0.0, 0.1]), (Some(REST), REST));
        // Down the page, the harder the further it leans.
        assert_eq!(frame(0.0, [0.3, -1.0]), (Some([0.0, 1.0]), REST));
        assert_eq!(frame(0.0, [0.0, -0.6]), (Some([0.0, 0.5]), REST));
        // Off the panel it scrolls nothing, and is the canvas's once let go of.
        assert_eq!(frame(5.0, [0.0, -1.0]), (None, REST));
        assert_eq!(frame(5.0, REST), (None, REST));
        assert_eq!(frame(5.0, [1.0, 0.0]), (None, [1.0, 0.0]));
        assert_eq!(frame(0.0, [1.0, 0.0]), (Some(REST), [1.0, 0.0]));
    }

    #[test]
    fn a_page_goes_with_the_hand_that_carries_it() {
        let asked = r#"{"page":{"hand":"left","at":[0,0.2,0],"turn":[0,0.7071,0,0.7071],"width":0.2,"part":[0.5,1]}}"#;
        let place = Place::parse(asked).unwrap().unwrap();
        let mut input = right(0.0, false);
        input.hands[0].grip.position = [-0.3, 1.0, -0.4];
        // Half the page's width is as tall as it is wide; it faces +X.
        let face = place.face((1600, 800), &input);
        assert_eq!(face.middle, [-0.3, 1.2, -0.4]);
        assert_eq!(face.size, [0.2, 0.2]);
        let length: f32 = face.turn.iter().map(|n| n * n).sum();
        assert!((length - 1.0).abs() < 1e-6);
        // From its right, 5 cm over its middle.
        let aim = XrPose::looking([0.5, 1.25, -0.4], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        input.hands = input.hands.map(|hand| XrHand {
            active: true,
            tracked: true,
            aim,
            ..hand
        });
        let (at, far) = face.meets(1, &input.hands[1]).unwrap();
        assert!((at[0] - 0.5).abs() < 1e-4 && (at[1] - 0.25).abs() < 1e-4);
        assert!((far - 0.8).abs() < 1e-4);
        assert_eq!(face.meets(0, &input.hands[0]), None);

        assert_eq!(
            Place::parse(r#"{"page":true}"#),
            Some(Some(Place::default()))
        );
        assert_eq!(Place::parse(r#"{"page":false}"#), Some(None));
        assert_eq!(Place::parse(r#"{"page":{"at":[0,0]}}"#), None);
        // The page's right half; and no more than there is of it.
        let half = |from: &str| asked.replace("\"part\"", &format!("\"from\":{from},\"part\""));
        let right_half = Place::parse(&half("[0.5,0]")).unwrap().unwrap();
        assert_eq!((place.from, right_half.from), ([0.0; 2], [0.5, 0.0]));
        assert_eq!(Place::parse(&half("[0.6,0]")), None);
        assert_eq!(Place::parse(r#"{"xr":{"hand":"left"}}"#), None);
    }

    #[test]
    fn a_controller_lost_mid_press_points_nowhere() {
        let mut pointer = Pointer::default();
        assert_eq!(frame(&mut pointer, 0.0, false).0, Some((0.5, false)));
        assert_eq!(frame(&mut pointer, 0.0, true).0, Some((0.5, true)));
        assert_eq!(pointer.frame(&FACE, &mut XrInput::default()), None);
        assert_eq!(frame(&mut pointer, 0.0, false).0, Some((0.5, false)));
    }
}

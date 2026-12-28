//! Blends that keep moving: a crossfade between two runs, and blend spaces.

use crate::clip::{Clip, ClipError};
use crate::library::{ClipId, Library, SpaceId};
use crate::play::{self, fraction, travel, Crossed, Mode, Playing, Run, ONE};
use crate::sample::Sampled;
use crate::{seeded, Seeded};
use exact_game_core::math::Vec3;
use exact_game_core::{Curve, Data, Entity, World};

/// A crossfade, saved beside the [`Playing`] it fades to: the run it fades from, and
/// how far the fade is. Both runs advance through it. A finished fade stays, and
/// [`crate::advance`] no longer writes it.
#[derive(Clone, Copy, Debug, PartialEq, Data)]
#[data(name = "clips.Fading")]
pub struct Fading {
    pub from: Playing,
    pub elapsed: u32,
    pub ticks: u32,
    pub ease: Curve,
}

impl Fading {
    pub fn done(&self) -> bool {
        self.elapsed >= self.ticks
    }

    /// A step holds the run faded from until the fade is done, by its counts: the
    /// fraction of two counts past 2^24 can round to one before it is.
    pub(crate) fn weights_at(&self, phase: f32) -> [f32; 2] {
        let to = match self.done() {
            true => 1.0,
            false if self.ease == Curve::Step => 0.0,
            false => self
                .ease
                .ease(((self.elapsed as f32 + phase) / self.ticks as f32).min(1.0)),
        };
        [1.0 - to, to]
    }

    /// The weights of the run faded from and the run faded to, summing to one.
    pub fn weights(&self) -> [f32; 2] {
        self.weights_at(0.0)
    }

    /// The fade as presentation sees it between this tick and the next, `phase` of
    /// the way: both runs by their weights. `to` is the entity's `Playing`.
    pub fn sample<'l>(&self, library: &'l Library, to: &Playing, phase: f32) -> Sampled<'l> {
        let clip = library.clip(to.clip());
        let second = (clip, to.ahead(clip, phase));
        if self.done() {
            return Sampled::one(second.0, second.1, library.seed());
        }
        let [a, b] = self.weights_at(phase);
        let from = library.clip(self.from.clip());
        let first = (from, self.from.ahead(from, phase), a);
        Sampled::of(&[first, (second.0, second.1, b)], library.seed())
    }
}

/// Starts a crossfade on an entity from its [`Playing`] to `to`, over `ticks` ticks.
/// A fade already running is replaced, from the run it was fading to.
///
/// # Panics
/// When the entity has no `Playing`.
#[track_caller]
pub fn fade(w: &mut World, entity: Entity, to: Playing, ticks: u32, ease: Curve) {
    let from = w
        .get::<Playing>(entity)
        .map(|p| *p)
        .unwrap_or_else(|| crate::refusal::fade_missing(entity.index, entity.generation));
    let elapsed = 0;
    let fading = Fading {
        from,
        elapsed,
        ticks,
        ease,
    };
    w.insert(entity, fading);
    w.insert(entity, to);
}

/// A blend space's clips run as one, saved: the space, the parameter, how far through
/// a cycle the blend is, its rate in ticks a tick (16.16) of a cycle, and its mode. Zero
/// is its start; a fraction of exactly one is its end, where a loop stands on its seam
/// until it travels past.
///
/// A cycle is as long as its clips' lengths weighted, divided by the weights' sum, each
/// weight taken to the nearest 2^-32. Where it is through a cycle is exact: a fraction
/// in 2^-32 of one and a remainder of a 2^-32, kept as a numerator over the weighted
/// length it was counted in. A tick adds the rate's share of a cycle, and every clip,
/// the winning clip (the heaviest; the first of the heaviest) too, moves to where that
/// fraction of its own length is. Its markers and its stepping values are the
/// winner's, so a blend of one clip, or of one clip twice, crosses what a [`Playing`]
/// of that clip crosses.
#[derive(Clone, Copy, Debug, PartialEq, Data)]
#[data(name = "clips.Blending")]
pub struct Blending {
    pub space: SpaceId,
    pub param: [f32; 2],
    fraction: u64,
    /// The remainder past `fraction`, in `1/over` of a 2^-32.
    rest: u64,
    over: u64,
    rate: i32,
    mode: Mode,
    back: bool,
    crossed: bool,
}

/// A whole cycle of a blend's fraction.
const CYCLE: u64 = 1 << 32;

/// Up to three clips and their weights: never negative, and summing to one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weights {
    pub clips: [ClipId; 3],
    pub weights: [f32; 3],
}

impl Weights {
    /// The place of the winning clip: the heaviest, and the first of the heaviest.
    pub fn winner(&self) -> usize {
        (1..3).fold(0, |h, i| {
            if self.weights[i] > self.weights[h] {
                i
            } else {
                h
            }
        })
    }

    /// The places of the clips that weigh anything.
    pub(crate) fn each(&self) -> impl Iterator<Item = usize> + '_ {
        (0..3).filter(|i| self.weights[*i] > 0.0)
    }
}

/// A blend's weights and its clips; the weights in 2^-32, summed, and the clips'
/// lengths weighted by them, `den`. Its clock's [`Travel`] counts in `1/den` of a 2^-32 of a
/// cycle, in which a tick's step is whole.
pub(crate) struct Mix<'l> {
    pub(crate) weights: Weights,
    pub(crate) clips: [&'l Clip; 3],
    sum: u64,
    pub(crate) den: u64,
}

/// How far a blend's clock has run: whole 2^-32 of a cycle, and `rest` of the `den`
/// parts of one more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Travel {
    whole: u64,
    rest: u64,
}

impl Travel {
    fn new(whole: u64, rest: u64) -> Travel {
        Travel { whole, rest }
    }

    /// `parts` of a 2^-32 of a cycle, each `1/den` of one.
    pub(crate) fn of(parts: u128, den: u64) -> Travel {
        if let Ok(parts) = u64::try_from(parts) {
            return Travel::new(parts / den, parts % den);
        }
        let whole = (parts / u128::from(den)) as u64;
        let rest = parts - u128::from(whole) * u128::from(den);
        Travel::new(whole, rest as u64)
    }

    /// Its parts, as [`Travel::of`] takes them.
    pub(crate) fn parts(self, den: u64) -> u128 {
        u128::from(self.whole) * u128::from(den) + u128::from(self.rest)
    }

    pub(crate) fn plus(self, other: Travel, den: u64) -> Travel {
        let (whole, rest) = (self.whole + other.whole, self.rest + other.rest);
        match rest >= den {
            true => Travel::new(whole + 1, rest - den),
            false => Travel::new(whole, rest),
        }
    }

    /// What is left of `whole` after it.
    fn before(self, whole: u64, den: u64) -> Travel {
        match self.rest {
            0 => Travel::new(whole - self.whole, 0),
            rest => Travel::new(whole - 1 - self.whole, den - rest),
        }
    }

    /// Travel past zero folded into `1..=lap`, in the clock's parts.
    fn lap(self, lap: u64) -> Travel {
        match self.rest {
            0 => Travel::new((self.whole - 1) % lap + 1, 0),
            rest => Travel::new(self.whole % lap, rest),
        }
    }

    /// Where a clip of `end` is after this much of a cycle: `end` times it, rounded
    /// down. `rest` adds less than `end` to the product by `whole`, so it is divided
    /// only where that could carry into the result.
    pub(crate) fn place(self, end: u64, den: u64) -> u64 {
        let near = u128::from(self.whole) * u128::from(end);
        let carry = match near as u64 % CYCLE + end > CYCLE {
            true => u128::from(self.rest) * u128::from(end) / u128::from(den),
            false => 0,
        };
        ((near + carry) >> 32) as u64
    }
}

/// Travel unfolded into laps (a loop) or legs (a ping-pong), folded back to where it
/// is along its direction of travel, whether it is coming back, and whether a once
/// run reached its end: as [`crate::play`]'s runs do.
fn fold(s: Travel, den: u64, mode: Mode) -> (Travel, bool, bool) {
    let end = Travel::new(CYCLE, 0);
    match mode {
        Mode::Once => (s.min(end), false, s >= end),
        Mode::Loop => (s.lap(CYCLE), false, false),
        Mode::PingPong => match s.lap(2 * CYCLE) {
            r if r <= end => (r, false, false),
            r => (r.before(2 * CYCLE, den), true, false),
        },
    }
}

impl Blending {
    /// A blend from its start, at one tick a tick, looping.
    pub fn new(space: SpaceId, param: [f32; 2]) -> Blending {
        Blending {
            space,
            param,
            fraction: 0,
            rest: 0,
            over: 0,
            rate: ONE,
            mode: Mode::Loop,
            back: false,
            crossed: false,
        }
    }

    /// How far through a cycle it is, in 2^-32 of one: at most one.
    pub fn fraction(&self) -> u64 {
        self.fraction
    }

    pub fn rate(&self) -> i32 {
        self.rate
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Moves the blend to a fraction of its cycle, at most one (2^32), crossing no
    /// marker on the way; the next tick starts there and crosses what is there.
    pub fn seek(&mut self, fraction: u64) {
        (self.fraction, self.rest, self.crossed) = (fraction, 0, false);
    }

    /// Sets the rate from the next tick on, as [`Playing::set_rate`] does.
    pub fn set_rate(&mut self, rate: i32) {
        self.rate = rate;
    }

    /// Sets what the blend does at its ends from the next tick on, as
    /// [`Playing::set_mode`] does.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.back &= mode == Mode::PingPong;
    }

    pub(crate) fn mix<'l>(&self, library: &'l Library) -> Result<Mix<'l>, ClipError> {
        let weights = library.weights(self.space, self.param)?;
        let clips = [
            library.clip(weights.clips[0]),
            library.clip(weights.clips[1]),
            library.clip(weights.clips[2]),
        ];
        // A weight of at most one to the nearest 2^-32, halves up: both steps are exact
        // in `f64`, and the cast takes the integer below.
        let part = |w: f32| (f64::from(w) * CYCLE as f64 + 0.5) as u64;
        let parts = [
            part(weights.weights[0]),
            part(weights.weights[1]),
            part(weights.weights[2]),
        ];
        let den = parts[0] * u64::from(clips[0].length())
            + parts[1] * u64::from(clips[1].length())
            + parts[2] * u64::from(clips[2].length());
        Ok(Mix {
            weights,
            clips,
            sum: parts[0] + parts[1] + parts[2],
            den,
        })
    }

    /// Where it is through its cycle, its remainder taken from the weighted length it
    /// was counted in to `mix`'s.
    fn at(&self, mix: &Mix) -> Travel {
        let past = self.fraction > CYCLE || (self.fraction == CYCLE && self.rest > 0);
        if past {
            crate::refusal::blend_fraction(self.fraction, CYCLE);
        }
        if self.over == mix.den && self.rest < mix.den {
            return Travel::new(self.fraction, self.rest);
        }
        let rest = u128::from(self.rest) * u128::from(mix.den) / u128::from(self.over.max(1));
        Travel::new(self.fraction, 0).plus(Travel::of(rest, mix.den), mix.den)
    }

    /// The clock's travel over `part` (of 2^16) of a tick, unfolded along its rate (into
    /// laps or legs): from where it is to where the rate's share of a cycle takes it.
    pub(crate) fn span(&self, mix: &Mix, part: u64, seeded: Seeded) -> (Travel, Travel) {
        let (den, ahead) = (mix.den, self.rate >= 0);
        let (pos, back) = (self.at(mix), self.back && self.mode == Mode::PingPong);
        let x = if ahead { pos } else { pos.before(CYCLE, den) };
        let s0 = if back { x.before(2 * CYCLE, den) } else { x };
        if self.mode == Mode::Once && self.crossed && x == Travel::new(CYCLE, 0) {
            return (s0, s0);
        }
        let sum = match seeded!(seeded, Unsummed) {
            true => CYCLE,
            false => mix.sum,
        };
        let step = u128::from(self.rate.unsigned_abs()) * u128::from(sum) * u128::from(part);
        (s0, s0.plus(Travel::of(step, den), den))
    }

    /// A clip's run at the clock's unfolded travel `s`.
    pub(crate) fn run_of(&self, mix: &Mix, clip: &Clip, s: Travel, seeded: Seeded) -> Run {
        let (end, ahead) = (clip.end(), self.rate >= 0);
        let at = s.place(end, mix.den);
        let (x, back) = match at > end {
            true => (2 * end - at, true),
            false => (at, false),
        };
        let pos = match seeded!(seeded, StartOnSeam) && s == Travel::new(0, 0) && ahead {
            true => end,
            false if ahead => x,
            false => end - x,
        };
        Run {
            pos,
            back,
            crossed: self.crossed,
        }
    }

    /// Moves the blend one tick, as [`crate::advance`] does: appends the index of each
    /// marker its winner crossed, in travel order, and returns its clips' root
    /// channels' change, weighted.
    ///
    /// # Panics
    /// When its parameter is not finite.
    pub fn step(&mut self, library: &Library, crossed: &mut Vec<u32>) -> Vec3 {
        let space = library.space(self.space);
        if !self.param.iter().all(|x| x.is_finite()) {
            crate::refusal::blend_param(space.name().to_owned(), self.param[0], self.param[1]);
        }
        let mix = self.mix(library).unwrap_or_else(|_| {
            crate::refusal::blend_param(space.name().to_owned(), self.param[0], self.param[1])
        });
        let moved = self.step_by(&mix, &mut |m| crossed.push(m), library.seed());
        moved.map_or(Vec3::ZERO, |m| m.0)
    }

    /// One tick: the winner's markers to `crossed`, and the root channels' change,
    /// weighted, with the name of a clip that has a root. `None` when it stands still.
    fn step_by<'l>(
        &mut self,
        mix: &Mix<'l>,
        crossed: &mut dyn FnMut(u32),
        seeded: Seeded,
    ) -> Option<(Vec3, Option<&'l str>)> {
        let (s0, s1) = self.span(mix, 1 << 16, seeded);
        if s1 == s0 {
            return None;
        }
        let (ahead, mode) = (self.rate >= 0, self.mode);
        let winner = mix.weights.winner();
        let (mut moved, mut rooted) = (Vec3::ZERO, None);
        for i in mix.weights.each() {
            let (clip, weight) = (mix.clips[i], mix.weights.weights[i]);
            let mut run = self.run_of(mix, clip, s0, seeded);
            let t = s1.place(clip.end(), mix.den) - s0.place(clip.end(), mix.den);
            let same = clip.id() == mix.clips[winner].id();
            let wins = i == winner || (seeded!(seeded, EveryWinner) && same);
            let crossed = if wins { Some(&mut *crossed) } else { None };
            moved += travel(clip, &mut run, t as u128, (ahead, mode), crossed, seeded) * weight;
            rooted = rooted.or(clip.root().map(|_| clip.name()));
        }
        let (x, back, crossed) = fold(s1, mix.den, mode);
        let pos = if ahead { x } else { x.before(CYCLE, mix.den) };
        let rest = if seeded!(seeded, DropsRest) {
            0
        } else {
            pos.rest
        };
        (self.fraction, self.rest, self.over) = (pos.whole, rest, mix.den);
        (self.back, self.crossed) = (back, crossed);
        Some((moved, rooted))
    }

    /// The blend as presentation sees it between this tick and the next.
    ///
    /// # Panics
    /// When its parameter is not finite.
    pub fn sample<'l>(&self, library: &'l Library, phase: f32) -> Sampled<'l> {
        let space = library.space(self.space);
        if !self.param.iter().all(|x| x.is_finite()) {
            crate::refusal::blend_param(space.name().to_owned(), self.param[0], self.param[1]);
        }
        let mix = self.mix(library).unwrap_or_else(|_| {
            crate::refusal::blend_param(space.name().to_owned(), self.param[0], self.param[1])
        });
        let seeded = library.seed();
        let (s0, s1) = self.span(&mix, fraction(phase), seeded);
        let (mut entries, mut n) = ([(mix.clips[0], 0, 0.0); 3], 0);
        for i in mix.weights.each() {
            let clip = mix.clips[i];
            let t = s1.place(clip.end(), mix.den) - s0.place(clip.end(), mix.den);
            let mut pos = self.run_of(&mix, clip, s0, seeded);
            pos = pos.after(clip.end(), self.mode, self.rate >= 0, t as u128);
            if seeded!(seeded, BlendByTime) {
                let folded = fold(s1.max(Travel::new(0, 1)), mix.den, self.mode).0;
                let f = folded.whole as f64 / CYCLE as f64;
                let time = f * mix.den as f64 / mix.sum as f64 * 65536.0;
                pos.pos = time as u64 % clip.end();
            }
            entries[n] = (clip, pos.pos, mix.weights.weights[i]);
            n += 1;
        }
        Sampled::of(&entries[..n], seeded)
    }
}

/// Moves every [`Blending`] one tick, appending its winner's markers.
pub(crate) fn advance(w: &World, library: &Library, out: &mut Vec<Crossed>) {
    let seeded = library.seed();
    w.query::<&mut Blending>()
        .for_each_entity(|e, mut blending| {
            let space = library.space(blending.space);
            if !blending.param.iter().all(|x| x.is_finite()) {
                crate::refusal::advance_blend_param(
                    e.index,
                    e.generation,
                    space.name().to_owned(),
                    blending.param[0],
                    blending.param[1],
                );
            }
            let mix = blending.mix(library).unwrap_or_else(|_| {
                crate::refusal::advance_blend_param(
                    e.index,
                    e.generation,
                    space.name().to_owned(),
                    blending.param[0],
                    blending.param[1],
                )
            });
            let clip = mix.weights.clips[mix.weights.winner()];
            let mut next = *blending;
            let crossed = &mut |marker| {
                out.push(Crossed {
                    entity: e,
                    clip,
                    marker,
                })
            };
            if let Some((moved, rooted)) = next.step_by(&mix, crossed, seeded) {
                *blending = next;
                play::walk(w, e, rooted, moved);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks `place` against the division it stands for, over travels and clip ends
    /// that carry and that do not.
    fn check(place: fn(Travel, u64, u64) -> u64) -> Result<(), String> {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |below: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % below
        };
        for i in 0..20_000 {
            let end = (next(1 << (i % 16 + 1)) + 1) << 16;
            let den = next(1 << 50) + 1;
            let travel = Travel::new(next(1 << (i % 40 + 1)), next(den));
            let whole = travel.parts(den) * u128::from(end) / u128::from(den);
            let (found, want) = (place(travel, end, den), (whole >> 32) as u64);
            if found != want {
                return Err(format!("{travel:?} of {den} in {end}: {found}, not {want}"));
            }
        }
        Ok(())
    }

    #[test]
    fn a_clip_is_placed_by_the_exact_share_of_its_cycle() {
        check(Travel::place).unwrap();
    }

    #[test]
    fn seeded_a_dropped_remainder_is_refused() {
        let dropped =
            |s: Travel, end: u64, _| ((u128::from(s.whole) * u128::from(end)) >> 32) as u64;
        assert!(check(dropped).is_err());
    }
}

//! Play `transition` and `animation` on the window's frame clock. A step moves the widget
//! that layout has placed, so it draws again and takes the pointer there without a layout.
use super::*;
use exact_motion::transform::{invert, Affine, TransformList, IDENTITY};
use exact_motion::{
    engine::TransformTrack, Animations, Change, Engine, Property as Slot, Transitions, Value,
};
use gtk4::graphene::Point;
use std::fmt::Write;
use std::rc::Weak;

/// The values a box is styled with, and how it comes to them.
#[derive(Clone, PartialEq)]
pub(super) struct Motion {
    translate: Value,
    scale: Value,
    rotate: Value,
    /// `None` where neither the box nor its keyframes have a `transform`.
    list: Option<TransformList>,
    /// From the center: pixels across and down, then percentages of the box.
    origin: [f32; 4],
    transitions: Transitions,
    animations: Animations,
    exit: Animations,
}

impl Motion {
    pub fn scale(&self) -> [f64; 2] {
        [self.scale.x, self.scale.y]
    }

    pub fn transitions(&self) -> &Transitions {
        &self.transitions
    }

    pub fn read(
        style: exact_core_engine::MotionStyle,
        plan: &exact_plan::Plan,
    ) -> Result<Box<Self>, String> {
        let [x, y, across, down] = style.translate.map(f64::from);
        let [wide, high] = style.scale.map(f64::from);
        let transitions = style.transition.map(|text| Transitions::parse(&text));
        let list = |text: Option<String>| {
            let Some(text) = text else {
                return Ok(Animations::NONE);
            };
            exact_core_plan::named_animations(plan, &text)
                .ok_or_else(|| format!("Linux cannot read the animation {text:?}"))
        };
        let (animations, exit) = (list(style.animation)?, list(style.exit)?);
        let listed = style.list.map(|text| {
            TransformList::parse(&text)
                .ok_or_else(|| format!("Linux cannot read the transform {text:?}"))
        });
        let mut played = animations.0.iter().chain(&exit.0);
        let moved = played.any(|a| a.keyframes.transforms().next().is_some());
        Ok(Box::new(Self {
            list: listed.transpose()?.or(moved.then(TransformList::default)),
            origin: style.origin,
            translate: Value::four(x, y, across, down),
            scale: Value::new(wide, high),
            rotate: Value::scalar(style.degrees.into()),
            transitions: transitions
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or(Transitions::NONE),
            animations,
            exit,
        }))
    }
}

/// Only a presenter with the motion runner links the player.
pub(super) trait Play {
    /// Take the box's new values, and draw it where it is on the way there.
    fn place(&self, c: &Control, widget: &Widget);
    /// Take the dialog's new opacity, and draw its card on the way there.
    fn fade(&self, dialog: &worker::Modal, card: &Widget);
    /// Whether the box plays an exit now that its element is gone.
    fn exits(&self, target: Target) -> bool;
    /// Play it. `root` is the box, or what a list has around it. It takes no input and stays over
    /// its siblings, with all `parts` in it.
    fn leave(&self, target: Target, root: Widget, parts: Vec<Native>);
    /// Every box of the frame is placed.
    fn commit(&self);
}

struct Moved {
    widget: Widget,
    size: (i32, i32),
    animations: Animations,
    paint: exact_scene::Paint,
    shown: [Value; 5],
    list: Option<TransformTrack>,
    /// The matrix of the list that is drawn.
    matrix: Affine,
    origin: [f32; 4],
    /// The opacity and the scale at rest that the style sheet draws, because they change under
    /// the pointer.
    styled: [Option<Value>; 2],
    cover: native::Background,
    /// GTK last placed the widget away from its layout.
    posed: Cell<bool>,
    kept: bool,
    exit: Animations,
    leaving: Option<Leaving>,
}

struct Leaving {
    #[allow(dead_code, reason = "a provider view goes blank with its record")]
    parts: Vec<Native>,
    root: Widget,
    /// Where the layout had the root.
    place: gsk::Transform,
}

/// What a box looks like at rest, apart from what its `Motion` holds.
struct Look {
    size: (i32, i32),
    paint: exact_scene::Paint,
    opacity: Value,
    styled: [Option<Value>; 2],
    dark: bool,
}

impl Look {
    fn opacity(value: f32) -> Value {
        Value::scalar(value.clamp(0., 1.).into())
    }
}

fn key(target: Target) -> u64 {
    u64::from(target.generation) << 32 | u64::from(target.node)
}

const SLOTS: [Slot; 5] = [
    Slot::Opacity,
    Slot::Translate,
    Slot::Scale,
    Slot::Rotate,
    Slot::BackgroundColor,
];

impl Moved {
    fn within(&self, boxes: &[Widget]) -> bool {
        boxes
            .iter()
            .any(|b| self.widget == *b || self.widget.is_ancestor(b))
    }

    fn show(&mut self, slot: Slot, value: Value) {
        self.shown[SLOTS.iter().position(|s| *s == slot).unwrap()] = value;
        match slot {
            Slot::Opacity => {
                let shown = if self.styled[0] == Some(value) {
                    1.
                } else {
                    value.x
                };
                self.widget.set_opacity(shown.clamp(0., 1.));
                self.recover();
            }
            Slot::BackgroundColor => self.recover(),
            Slot::Scale => {
                self.reveal();
                self.recover();
            }
            _ => {}
        }
    }

    /// GTK still picks a box that its transform leaves no area.
    fn reveal(&self) {
        let scale = self.scale();
        let seen = scale.x != 0. && scale.y != 0. && invert(self.matrix).is_some();
        self.widget.set_child_visible(seen);
    }

    /// Take the list that plays now. Returns whether it changed.
    fn turn(&mut self, engine: &Engine, key: u64) -> bool {
        let Some(track) = &self.list else {
            return false;
        };
        let matrix = track.sample(engine, key).matrix();
        if matrix == self.matrix {
            return false;
        }
        self.matrix = matrix;
        self.reveal();
        true
    }

    /// Draw over the widget's style sheet what is on the way to it.
    fn recover(&mut self) {
        let [opacity, _, scale, _, colour] = self.shown;
        let fill = u32::from_be_bytes(colour.to_rgba8());
        let mut cover = String::new();
        if fill != self.paint.background_light {
            write!(cover, "background: #{fill:08x};").unwrap();
            // A box at rest without a fill has no corners of its own.
            native::push_radii(&mut cover, &self.paint);
        }
        let [faded, scaled] = self.styled;
        if faded.is_some_and(|rest| rest != opacity) {
            cover.push_str("opacity: 1;");
        }
        if scaled.is_some_and(|rest| rest != scale) {
            cover.push_str("transform: none;");
        }
        if !cover.is_empty() {
            cover.push_str("transition: none;");
        }
        self.cover.cover(&self.widget, cover);
    }

    /// The scale that the style sheet does not draw.
    fn scale(&self) -> Value {
        if self.styled[1] == Some(self.shown[2]) {
            Value::new(1., 1.)
        } else {
            self.shown[2]
        }
    }

    fn rests(&self) -> bool {
        [self.shown[1], self.scale(), self.shown[3]]
            == [Value::ZERO, Value::new(1., 1.), Value::ZERO]
            && self.matrix == IDENTITY
    }

    /// GTK draws and picks with the transform of the last allocation.
    #[allow(deprecated)]
    fn pose(&self) {
        let rests = self.rests() && self.leaving.is_none();
        if rests && !self.posed.get() {
            return;
        }
        self.posed.set(!rests);
        let w = &self.widget;
        let Some(parent) = w.parent().and_downcast::<Fixed>() else {
            return;
        };
        let [_, by, _, turn, _] = self.shown;
        let scale = self.scale();
        let (wide, high) = (self.size.0 as f32, self.size.1 as f32);
        let part =
            |pixels: f64, percent: f64, side: f32| pixels as f32 + percent as f32 / 100. * side;
        let [x, y, across, down] = self.origin.map(f64::from);
        let origin = [part(x, across + 50., wide), part(y, down + 50., high)];
        let mut placed = parent.child_transform(w).unwrap_or_default();
        if let Some(Leaving { root, place, .. }) = &self.leaving {
            if root == w {
                placed = place.clone();
            } else {
                let (width, height) = (root.allocated_width(), root.allocated_height());
                root.allocate(width, height, -1, Some(place.clone()));
            }
        }
        let mut transform = placed
            .translate(&Point::new(
                part(by.x, by.z, wide) + origin[0],
                part(by.y, by.w, high) + origin[1],
            ))
            .rotate(turn.x as f32)
            .scale(scale.x as f32, scale.y as f32);
        let [a, b, c, d, x, y] = self.matrix;
        let area = a * d - b * c;
        // `reveal` hides a box without an area.
        if self.matrix != IDENTITY && area != 0. {
            let (angle, wide) = (b.atan2(a), a.hypot(b));
            // GTK draws these sharp, and a bare matrix through a texture.
            transform = transform
                .translate(&Point::new(x, y))
                .rotate(angle.to_degrees())
                .skew(((a * c + b * d) / area).atan().to_degrees(), 0.)
                .scale(wide, area / wide);
        }
        let transform = transform.translate(&Point::new(-origin[0], -origin[1]));
        let (width, height) = (w.allocated_width(), w.allocated_height());
        w.allocate(width, height, w.allocated_baseline(), Some(transform));
        parent.queue_draw();
    }
}

struct State {
    engine: Engine,
    boxes: HashMap<u64, Moved>,
    still: bool,
}

impl State {
    fn animate(&mut self, key: u64) {
        let mut list = self.boxes[&key].animations.clone();
        if self.still {
            crate::end_at_once(&mut list);
        }
        // `exact check` admits only the lists that the engine reads.
        let _ = self.engine.set_animations(key, &list);
    }

    fn show(&mut self, key: u64) {
        let Some(moved) = self.boxes.get_mut(&key) else {
            return;
        };
        for slot in SLOTS {
            if let Some(value) = self.engine.sampled_value(key, slot) {
                moved.show(slot, value);
            }
        }
        moved.turn(&self.engine, key);
    }

    /// When the list of a box can change next.
    fn next_turn(&self) -> Option<f64> {
        let boxes = self.boxes.iter();
        let next = boxes.filter_map(|(key, m)| m.list.as_ref()?.next_change(&self.engine, *key));
        next.reduce(f64::min)
    }

    /// Take out the boxes whose exit is over, and what is inside them.
    fn release(&mut self, over: impl Fn(&Engine, u64, &Moved) -> bool) -> Vec<Moved> {
        let State { engine, boxes, .. } = self;
        let gone: Vec<_> = boxes
            .iter()
            .filter(|(key, m)| over(engine, **key, m))
            .filter_map(|(_, m)| Some(m.leaving.as_ref()?.root.clone()))
            .collect();
        if gone.is_empty() {
            return Vec::new();
        }
        let out = boxes.extract_if(|_, moved| moved.within(&gone));
        out.map(|(key, moved)| {
            engine.remove(key);
            moved
        })
        .collect()
    }
}

/// The player is not borrowed here: a widget that goes can call back.
fn discard(gone: Vec<Moved>) {
    for left in gone.iter().filter_map(|m| m.leaving.as_ref()) {
        if let Some(parent) = left.root.parent().and_downcast::<Fixed>() {
            parent.remove(&left.root);
        }
    }
}

pub(super) struct Player {
    window: glib::WeakRef<Window>,
    state: RefCell<State>,
    tick: Cell<Option<gtk4::TickCallbackId>>,
    wake: Cell<Option<glib::SourceId>>,
    /// A test steps the clock itself.
    #[cfg(test)]
    pub(super) held: Cell<bool>,
    settings: Cell<Option<(gtk4::Settings, glib::SignalHandlerId)>>,
}

pub(super) fn install(window: &Window) -> Box<dyn Play> {
    Box::new(player(window))
}

pub(super) fn player(window: &Window) -> Rc<Player> {
    let settings = window.settings();
    let mut engine = Engine::new();
    engine
        .set_start_on_frame(true, 0.)
        .expect("zero is a finite time");
    let still = !settings.is_gtk_enable_animations();
    engine.set_still(still);
    let player = Rc::new(Player {
        window: window.downgrade(),
        state: RefCell::new(State {
            engine,
            boxes: HashMap::new(),
            still,
        }),
        tick: Cell::default(),
        wake: Cell::default(),
        #[cfg(test)]
        held: Cell::default(),
        settings: Cell::default(),
    });
    let on = |act: fn(&Rc<Player>)| {
        let weak = Rc::downgrade(&player);
        move || {
            if let Some(player) = Weak::upgrade(&weak) {
                act(&player);
            }
        }
    };
    let setting = on(Player::settle);
    let (shown, hidden) = (on(Player::run), on(Player::stop));
    window.connect_map(move |_| shown());
    window.connect_unmap(move |_| hidden());
    let changed = settings.connect_gtk_enable_animations_notify(move |_| setting());
    player.settings.set(Some((settings, changed)));
    // The window has a clock once it is realized, and GTK gives it its own handlers first.
    let watch = {
        let weak = Rc::downgrade(&player);
        move |window: &Window| {
            let Some(clock) = window.frame_clock() else {
                return;
            };
            let pose = weak.clone();
            clock.connect_local("layout", true, move |_| {
                pose.upgrade()?.pose();
                None
            });
        }
    };
    if window.is_realized() {
        watch(window);
    } else {
        window.connect_realize(watch);
    }
    player
}

impl Player {
    fn pose(&self) {
        self.state.borrow().boxes.values().for_each(Moved::pose);
    }

    /// Draw what moves at `now`, in seconds. Returns when it changes next.
    pub(super) fn step(&self, now: f64) -> Option<f64> {
        let mut borrowed = self.state.borrow_mut();
        let state = &mut *borrowed;
        let now = now.max(state.engine.now());
        state.engine.present_frame(now).ok()?;
        state.engine.advance(now).ok()?;
        let mut moved = false;
        for value in state.engine.frame() {
            if let Some(shown) = state.boxes.get_mut(&value.node) {
                shown.show(value.property, value.value);
                moved |= shown.posed.get() || !shown.rests();
            }
        }
        for (key, shown) in &mut state.boxes {
            if let Some(track) = &mut shown.list {
                track.present(&state.engine);
                moved |= shown.turn(&state.engine, *key);
            }
        }
        if moved {
            self.request_pose();
        }
        let end = |engine: &Engine, key, m: &Moved| engine.exit_end(key, m.exit.0.len());
        let gone = state.release(|engine, key, m| end(engine, key, m).is_some_and(|at| at <= now));
        let leaving = state.boxes.iter().filter(|(_, m)| m.leaving.is_some());
        let ends = leaving.filter_map(|(key, m)| end(&state.engine, *key, m));
        let changes = state
            .engine
            .next_change()
            .into_iter()
            .chain(state.next_turn());
        let next = ends.chain(changes).reduce(f64::min);
        drop(borrowed);
        discard(gone);
        next
    }

    #[cfg(test)]
    pub(super) fn ticks(&self) -> bool {
        let tick = self.tick.take();
        let ticks = tick.is_some();
        self.tick.set(tick);
        ticks
    }

    #[cfg(test)]
    pub(super) fn idle(&self) -> bool {
        let wake = self.wake.take();
        let sleeps = wake.is_some();
        self.wake.set(wake);
        !sleeps && !self.ticks()
    }

    fn request_pose(&self) {
        if let Some(clock) = self.window.upgrade().and_then(|w| w.frame_clock()) {
            clock.request_phase(gdk::FrameClockPhase::LAYOUT);
        }
    }

    fn stop(self: &Rc<Self>) {
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
        if let Some(wake) = self.wake.take() {
            wake.remove();
        }
    }

    fn run(self: &Rc<Self>) {
        self.stop();
        #[cfg(test)]
        if self.held.get() {
            return;
        }
        let window = self.window.upgrade().filter(|w| w.is_mapped());
        // The engine rests while keyframes without a property play. Their box still has to go.
        let busy = {
            let state = self.state.borrow();
            !state.engine.quiescent()
                || state.boxes.values().any(|m| m.leaving.is_some())
                || state.next_turn().is_some()
        };
        let Some(window) = window.filter(|_| busy) else {
            return;
        };
        let weak = Rc::downgrade(self);
        let tick = window.add_tick_callback(move |_, clock| {
            let Some(player) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time() as f64 / 1e6;
            match player.step(now) {
                Some(next) if next <= now => return glib::ControlFlow::Continue,
                Some(next) => player.sleep(next - now),
                None => {}
            }
            player.tick.take();
            glib::ControlFlow::Break
        });
        self.tick.set(Some(tick));
    }

    /// A delay and the hold between two steps need no frames.
    fn sleep(self: &Rc<Self>, seconds: f64) {
        let weak = Rc::downgrade(self);
        let wait = std::time::Duration::from_secs_f64(seconds.min(3600.));
        let wake = glib::timeout_add_local_once(wait, move || {
            if let Some(player) = weak.upgrade() {
                player.wake.take();
                player.run();
            }
        });
        self.wake.set(Some(wake));
    }

    /// The person turned animations off or on.
    fn settle(self: &Rc<Self>) {
        let mut state = self.state.borrow_mut();
        let Some(window) = self.window.upgrade() else {
            return;
        };
        state.still = !window.settings().is_gtk_enable_animations();
        let still = state.still;
        state.engine.set_still(still);
        let gone = state.release(|_, _, _| still);
        let live = state.boxes.iter().filter(|(_, m)| m.leaving.is_none());
        let keys: Vec<_> = live.map(|(key, _)| *key).collect();
        for key in keys {
            for slot in SLOTS {
                if let Some(target) = state.engine.target(key, slot).filter(|_| still) {
                    let _ = state.engine.snap(key, slot, target);
                }
            }
            let track = state.boxes.get_mut(&key).and_then(|m| m.list.as_mut());
            if let Some(track) = track.filter(|_| still) {
                track.snap();
            }
            state.animate(key);
            state.show(key);
        }
        drop(state);
        discard(gone);
        self.commit_poses();
    }

    fn commit_poses(self: &Rc<Self>) {
        self.request_pose();
        self.run();
    }

    fn take(&self, target: Target, motion: &Motion, widget: &Widget, look: Look) {
        let Look {
            size,
            paint,
            opacity,
            styled,
            dark,
        } = look;
        let key = key(target);
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let mut before = state.boxes.remove(&key).filter(|m| m.widget == *widget);
        let track = before.as_mut().and_then(|m| m.list.take());
        state.boxes.insert(
            key,
            Moved {
                widget: widget.clone(),
                size,
                animations: motion.animations.clone(),
                exit: motion.exit.clone(),
                leaving: None,
                paint,
                styled,
                posed: Cell::new(before.as_ref().is_some_and(|m| m.posed.get())),
                list: track,
                matrix: IDENTITY,
                origin: motion.origin,
                cover: before.map(|m| m.cover).unwrap_or_default(),
                shown: [
                    Value::scalar(1.),
                    Value::ZERO,
                    Value::new(1., 1.),
                    Value::ZERO,
                    Value::ZERO,
                ],
                kept: true,
            },
        );
        let _ = state
            .engine
            .set_transitions(key, motion.transitions.clone());
        let sides = (f64::from(size.0), f64::from(size.1));
        state.engine.set_translate_box(key, Some(sides));
        let [r, g, b, a] = paint.background_light.to_be_bytes();
        for (property, value) in SLOTS.into_iter().zip([
            opacity,
            motion.translate,
            motion.scale,
            motion.rotate,
            Value::rgba8(r, g, b, a),
        ]) {
            let _ = state.engine.observe(Change {
                node: key,
                property,
                value,
                velocity: None,
            });
        }
        let moved = state.boxes.get_mut(&key).unwrap();
        match (&motion.list, &mut moved.list) {
            (None, list) => *list = None,
            (Some(to), list) => list
                .get_or_insert_with(|| TransformTrack::new(to.clone()))
                .observe(&mut state.engine, key, to.clone()),
        }
        // An animation takes its `light-dark()` colors when it starts.
        state.engine.set_node_dark(key, Some(dark), false);
        state.animate(key);
        state.show(key);
    }
}

impl Play for Rc<Player> {
    fn place(&self, c: &Control, widget: &Widget) {
        let Some(motion) = &c.motion else { return };
        let opacity = Look::opacity(c.meta.opacity);
        let look = Look {
            size: (c.rect.w, c.rect.h),
            paint: c.background.unwrap_or_default(),
            opacity,
            styled: c.hover.as_ref().map_or([None; 2], |h| {
                [
                    h.fades().then_some(opacity),
                    h.scales().then_some(motion.scale),
                ]
            }),
            dark: c.palette.dark,
        };
        self.take(c.target, motion, widget, look);
    }

    fn fade(&self, dialog: &worker::Modal, card: &Widget) {
        let Some(motion) = &dialog.motion else { return };
        let look = Look {
            size: (0, 0),
            paint: Default::default(),
            opacity: Look::opacity(dialog.opacity),
            styled: [None; 2],
            dark: dialog.dark,
        };
        self.take(dialog.target, motion, card, look);
    }

    fn exits(&self, target: Target) -> bool {
        let state = self.state.borrow();
        let exit = state.boxes.get(&key(target)).map(|m| &m.exit);
        exit.is_some_and(|e| !state.still && !e.0.is_empty() && e.validate_ending().is_ok())
    }

    fn leave(&self, target: Target, root: Widget, parts: Vec<Native>) {
        let mut state = self.state.borrow_mut();
        let State { engine, boxes, .. } = &mut *state;
        let Some(moved) = boxes.get_mut(&key(target)) else {
            return;
        };
        let Some(parent) = root.parent().and_downcast::<Fixed>() else {
            return;
        };
        let _ = engine.play_exit(key(target), &moved.exit);
        // GTK measures a container up to the far corner of each child, so it counts for nothing
        // out there. `restack` puts the siblings that stay before it, so it is drawn over them.
        let place = parent.child_transform(&root).unwrap_or_default();
        parent.move_(&root, -1e6, -1e6);
        root.set_can_target(false);
        root.set_can_focus(false);
        root.update_state(&[gtk4::accessible::State::Hidden(true)]);
        moved.leaving = Some(Leaving { parts, root, place });
    }

    fn commit(&self) {
        let mut state = self.state.borrow_mut();
        let State { engine, boxes, .. } = &mut *state;
        let leaving = boxes.values().filter_map(|m| m.leaving.as_ref());
        let leaving: Vec<_> = leaving.map(|l| l.root.clone()).collect();
        let gone = boxes.extract_if(|key, moved| {
            // The container of a box can go before the exit in it is over.
            let kept = std::mem::take(&mut moved.kept)
                || moved.widget.root().is_some() && moved.within(&leaving);
            if !kept {
                engine.remove(*key);
                moved.cover.cover(&moved.widget, String::new());
                moved.widget.set_child_visible(true);
                if let Some(parent) = moved.widget.parent().filter(|_| moved.posed.get()) {
                    parent.queue_allocate();
                }
            }
            !kept
        });
        let gone: Vec<_> = gone.collect();
        // `place` has drawn these values.
        engine.frame();
        drop(state);
        drop(gone);
        self.commit_poses();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some((settings, changed)) = self.settings.take() {
            settings.disconnect(changed);
        }
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
        if let Some(wake) = self.wake.take() {
            wake.remove();
        }
    }
}

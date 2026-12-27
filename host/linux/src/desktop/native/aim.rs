//! Bind a command to the mounted control before GTK allocates its frame.
use super::*;
use crate::host::Aimed;
use exact_engine_api::MouseRelease;

pub(in crate::desktop) fn bind(
    requests: Vec<(u32, Aimed)>,
    controls: &[Control],
    _modal: bool,
    _input: &Sender<Action>,
) -> Vec<(Target, Aimed)> {
    requests
        .into_iter()
        .filter_map(|(node, action)| {
            let c = controls.iter().find(|c| c.target.node == node);
            #[cfg(feature = "commands")]
            if let Aimed::Edit(command) = &action {
                let open = |c: &&Control| {
                    c.kind == Kind::Field && c.modal == _modal && c.enabled && !c.hidden
                };
                if c.filter(open).is_none() {
                    Answer::to(command, _input);
                    return None;
                }
            }
            Some((c?.target, action))
        })
        .collect()
}

pub(in crate::desktop) enum Request {
    Scroll(Widget, bool),
    #[cfg(feature = "commands")]
    Edit(Box<Write>),
}

pub(in crate::desktop) fn mount(
    widgets: &HashMap<Target, Native>,
    _editors: &Rc<Editors>,
    aims: Vec<(Target, Aimed)>,
    _ack: u64,
    _input: &Sender<Action>,
) -> Vec<Request> {
    aims.into_iter()
        .filter_map(|(target, action)| {
            #[cfg(feature = "commands")]
            let answer = match &action {
                Aimed::Edit(command) => Answer::to(command, _input),
                _ => None,
            };
            let native = widgets.get(&target)?;
            Some(match action {
                Aimed::Focus | Aimed::Reveal => {
                    Request::Scroll(native.widget.clone(), matches!(action, Aimed::Focus))
                }
                #[cfg(feature = "commands")]
                Aimed::Edit(command) => Request::Edit(Box::new(Write {
                    command,
                    widget: native.widget.clone(),
                    edit: Rc::downgrade(native.edit.as_ref()?),
                    applying: native.applying.clone(),
                    editors: _editors.clone(),
                    ack: _ack,
                    answer,
                    selected: None,
                })),
            })
        })
        .collect()
}

pub(in crate::desktop) fn run(batch: Vec<Request>) {
    #[cfg(feature = "commands")]
    let mut batch = batch;
    // Test the whole batch against its input watermark before the first
    // replacement advances the serial for the next one.
    #[cfg(feature = "commands")]
    batch.retain(|request| match request {
        Request::Edit(write) => write
            .edit
            .upgrade()
            .is_some_and(|e| e.sent.get() <= write.ack),
        _ => true,
    });
    #[cfg(feature = "commands")]
    let mut writes = Vec::new();
    for request in batch {
        match request {
            Request::Scroll(widget, focus) => scroll::reveal(&widget, focus),
            #[cfg(feature = "commands")]
            Request::Edit(mut write) => {
                write.apply();
                writes.push(write);
            }
        }
    }
    #[cfg(feature = "commands")]
    for mut write in writes {
        write.confirm();
    }
}

#[cfg(feature = "commands")]
use field::{Answer, Write};

#[cfg(feature = "commands")]
mod field {
    use super::*;
    use exact_core_engine::{EditorCommand, ReplacementSelection, TextReplacement};

    pub(in crate::desktop) struct Write {
        pub(super) command: EditorCommand,
        pub(super) widget: Widget,
        pub(super) edit: std::rc::Weak<FieldEdit>,
        pub(super) applying: Rc<Cell<bool>>,
        pub(super) editors: Rc<Editors>,
        pub(super) ack: u64,
        pub(super) answer: Option<Answer>,
        /// The text and the range that the command left in the field.
        pub(super) selected: Option<(glib::GString, [i32; 2])>,
    }

    /// Says once what became of a `setSelectionRange` with `then=` (LLP 1258.001 D3.3). A
    /// command that is dropped on its way answers `unavailable`.
    pub(super) struct Answer {
        ticket: u32,
        outcome: String,
        input: Sender<Action>,
    }

    impl Answer {
        pub(super) fn to(command: &EditorCommand, input: &Sender<Action>) -> Option<Self> {
            let &EditorCommand::Range { ticket, .. } = command else {
                return None;
            };
            (ticket != 0).then(|| Self {
                ticket,
                outcome: "unavailable".into(),
                input: input.clone(),
            })
        }
    }

    impl Drop for Answer {
        fn drop(&mut self) {
            let outcome = std::mem::take(&mut self.outcome);
            let _ = self.input.send(Action::Selected(self.ticket, outcome));
        }
    }

    enum Field {
        Line(gtk4::Text),
        Body(TextView),
    }

    impl Field {
        fn from(widget: &Widget) -> Option<Self> {
            if let Some(entry) = widget.downcast_ref::<Entry>() {
                Some(Self::Line(entry.delegate()?.downcast().ok()?))
            } else {
                editor(widget).map(Self::Body)
            }
        }

        fn usable(&self) -> bool {
            match self {
                Self::Line(text) => text.is_editable() && text.is_sensitive() && text.is_mapped(),
                Self::Body(view) => view.is_editable() && view.is_sensitive() && view.is_mapped(),
            }
        }

        fn focus(&self) -> bool {
            match self {
                Self::Line(text) => text.is_focus() || text.grab_focus_without_selecting(),
                Self::Body(view) => view.is_focus() || view.grab_focus(),
            }
        }

        /// On Wayland only the active window can own the primary selection. A text view drops
        /// its range when the compositor refuses it, so it does not ask before then.
        fn defer_primary(&self, window: &Window, edit: &Rc<FieldEdit>) {
            let Self::Body(view) = self else { return };
            if window.is_active() || view.display().backend().is_x11() || edit.apart.replace(true) {
                return;
            }
            let (buffer, primary) = (view.buffer(), view.primary_clipboard());
            buffer.remove_selection_clipboard(&primary);
            let watched: Rc<RefCell<Option<_>>> = Rc::default();
            let (weak, handlers) = (Rc::downgrade(edit), watched.clone());
            let restore = Rc::new(move || {
                let Some((window, active, view, unrealize)) = handlers.take() else {
                    return;
                };
                Window::disconnect(&window, active);
                TextView::disconnect(&view, unrealize);
                buffer.add_selection_clipboard(&primary);
                if let Some(edit) = weak.upgrade() {
                    edit.apart.set(false);
                }
            });
            let again = restore.clone();
            // An unrealized view releases the clipboard, so it must have it again.
            watched.replace(Some((
                window.clone(),
                window.connect_is_active_notify(move |_| restore()),
                view.clone(),
                view.connect_unrealize(move |_| again()),
            )));
        }

        fn source(&self) -> glib::GString {
            match self {
                Self::Line(text) => text.text(),
                Self::Body(view) => {
                    let b = view.buffer();
                    let (a, z) = b.bounds();
                    b.text(&a, &z, true)
                }
            }
        }

        fn selection(&self) -> [i32; 2] {
            match self {
                Self::Line(text) => [text.selection_bound(), text.position()],
                Self::Body(view) => {
                    let b = view.buffer();
                    [
                        b.iter_at_mark(&b.selection_bound()).offset(),
                        b.cursor_position(),
                    ]
                }
            }
        }

        fn select(&self, [anchor, cursor]: [i32; 2]) {
            match self {
                Self::Line(text) => text.select_region(anchor, cursor),
                Self::Body(view) => {
                    let b = view.buffer();
                    b.select_range(&b.iter_at_offset(cursor), &b.iter_at_offset(anchor));
                    view.scroll_mark_onscreen(&b.get_insert());
                }
            }
        }

        fn replace(&self, [a, z]: [i32; 2], value: &str) {
            match self {
                Self::Line(text) => {
                    if history::commit(text, [a, z], value) {
                        return;
                    }
                    // Keep PRIMARY on X11 by moving a live selection onto the
                    // inserted text before removing the original characters.
                    let max = text.max_length();
                    let fits = text.buffer().bytes() + value.len() <= u16::MAX as usize
                        && (max == 0
                            || i32::from(text.buffer().length()) + value.chars().count() as i32
                                <= max);
                    if fits && !value.is_empty() && text.selection_bounds().is_some() {
                        let mut end = z;
                        text.insert_text(value, &mut end);
                        text.select_region(z, end);
                        text.delete_text(a, z);
                    } else {
                        text.delete_text(a, z);
                        if !value.is_empty() {
                            let mut at = a;
                            text.insert_text(value, &mut at);
                        }
                    }
                }
                Self::Body(view) => {
                    let b = view.buffer();
                    b.begin_user_action();
                    let mut end = b.iter_at_offset(z);
                    b.insert(&mut end, value);
                    if !value.is_empty() && b.has_selection() {
                        b.select_range(&end, &b.iter_at_offset(z));
                    }
                    b.delete(&mut b.iter_at_offset(a), &mut b.iter_at_offset(z));
                    b.end_user_action();
                }
            }
        }
    }

    impl Write {
        fn composing(&self, edit: &FieldEdit) -> bool {
            let window = self.widget.root().and_downcast::<Window>();
            edit.marked.get()
                || edit.settling.get()
                || window.is_some_and(|w| self.editors.composing(&w))
        }

        /// Read the field again after the batch, in which a later command can have changed it.
        pub(super) fn confirm(&mut self) {
            let Some(mut answer) = self.answer.take() else {
                return;
            };
            let (Some(edit), Some(field)) = (self.edit.upgrade(), Field::from(&self.widget)) else {
                return;
            };
            if !field.usable() {
                return;
            }
            // Marked text in another field keeps the focus there, and its end is not heard here.
            if edit.marked.get() || edit.settling.get() {
                answer.outcome = "composing".into();
            } else if let Some((text, ends)) = self.selected.take() {
                if field.source() == text && field.selection() == ends {
                    let units = |at: i32| -> usize {
                        text.chars().take(at as usize).map(char::len_utf16).sum()
                    };
                    let [a, z] = ends.map(units);
                    answer.outcome = format!("selected {} {}", a.min(z), a.max(z));
                }
            }
        }

        pub(super) fn apply(&mut self) {
            let Some(edit) = self.edit.upgrade() else {
                return;
            };
            let Some(window) = self.widget.root().and_downcast::<Window>() else {
                return;
            };
            let Some(field) = Field::from(&self.widget) else {
                return;
            };
            let before = edit.sent.get();
            let valid = || field.usable() && !self.composing(&edit) && edit.sent.get() == before;
            if !valid() {
                return;
            }
            let source = field.source();
            let Some(change) = Change::read(&self.command, &source, field.selection(), &field)
            else {
                return;
            };
            if !field.focus()
                || !valid()
                || field.source() != source
                || !self
                    .editors
                    .focused(&window)
                    .is_some_and(|f| Rc::ptr_eq(&edit, &f))
            {
                return;
            }
            field.defer_primary(&window, &edit);
            if let Some(replace) = change.replace {
                self.applying.set(true);
                field.replace(replace.range, replace.value);
                self.applying.set(false);
                let current = field.source();
                let matched = replace.matches(&source, &current);
                if current != source {
                    edit.publish(current.into());
                }
                // Native filters can change the result. Never retry an edit
                // or select offsets computed for a different string.
                if !matched {
                    return;
                }
            }
            field.select(change.selection);
            if self.answer.is_some() {
                self.selected = Some((field.source(), change.selection));
            }
            if let Field::Line(text) = &field {
                history::selection(text, &edit);
            }
            scroll::reveal(&self.widget, false);
        }
    }

    // Offsets outside the text clamp to its end. A UTF-16 offset between
    // a surrogate pair has no GTK character boundary.
    fn offset(source: &str, mut units: u32) -> Option<i32> {
        let mut count = 0;
        for c in source.chars() {
            if units == 0 {
                break;
            }
            units = units.checked_sub(c.len_utf16() as u32)?;
            count += 1;
        }
        Some(count)
    }

    struct Replacement<'a> {
        range: [i32; 2],
        bytes: std::ops::Range<usize>,
        value: &'a str,
    }

    impl Replacement<'_> {
        fn matches(&self, source: &str, actual: &str) -> bool {
            actual
                .strip_prefix(&source[..self.bytes.start])
                .and_then(|s| s.strip_suffix(&source[self.bytes.end..]))
                == Some(self.value)
        }
    }

    struct Change<'a> {
        replace: Option<Replacement<'a>>,
        selection: [i32; 2],
    }

    impl<'a> Change<'a> {
        fn read(
            command: &'a EditorCommand,
            source: &str,
            selection: [i32; 2],
            field: &Field,
        ) -> Option<Self> {
            let range = |[a, z]: [u32; 2]| Some([offset(source, a)?, offset(source, z)?]);
            let mut replace = None;
            let selection = match command {
                EditorCommand::Select => [0, source.chars().count() as i32],
                EditorCommand::Range {
                    offsets, backward, ..
                } => {
                    let [a, z] = range(*offsets)?;
                    if *backward {
                        [z, a]
                    } else {
                        [a, z]
                    }
                }
                EditorCommand::Replace(edit) => {
                    let TextReplacement {
                        text,
                        range: explicit,
                        selection: mode,
                    } = edit.as_ref();
                    let [anchor, cursor] = selection;
                    let (lo, hi) = (anchor.min(cursor), anchor.max(cursor));
                    let [a, z] = match explicit {
                        Some(pair) => range(*pair)?,
                        None => [lo, hi],
                    };
                    if text.contains('\0') {
                        return None;
                    }
                    let start = source
                        .char_indices()
                        .nth(a as usize)
                        .map_or(source.len(), |(i, _)| i);
                    let end = source
                        .char_indices()
                        .nth(z as usize)
                        .map_or(source.len(), |(i, _)| i);
                    let after = a.checked_add(i32::try_from(text.chars().count()).ok()?)?;
                    let bytes = source.len() - (end - start) + text.len();
                    if bytes > i32::MAX as usize {
                        return None;
                    }
                    if let Field::Line(line) = field {
                        let max = line.max_length();
                        if text.contains(['\r', '\n'])
                            || bytes > u16::MAX as usize
                            || (max > 0
                                && source.chars().count() as i32 - (z - a) + (after - a) > max)
                        {
                            return None;
                        }
                    }
                    if source[start..end] != **text {
                        replace = Some(Replacement {
                            range: [a, z],
                            bytes: start..end,
                            value: text,
                        });
                    }
                    match mode {
                        ReplacementSelection::Select => [a, after],
                        ReplacementSelection::Start => [a, a],
                        ReplacementSelection::End => [after, after],
                        ReplacementSelection::Preserve => {
                            let shift = |v, inside| {
                                if v > z {
                                    v - z + after
                                } else if v > a {
                                    inside
                                } else {
                                    v
                                }
                            };
                            let next = [shift(lo, a), shift(hi, after)];
                            if anchor > cursor {
                                [next[1], next[0]]
                            } else {
                                next
                            }
                        }
                    }
                }
            };
            Some(Self { replace, selection })
        }
    }
}

/// GTK counts taps and clicks on one button as one sequence. Holds its count at the last tap.
#[derive(Default)]
pub(super) struct Tapped(i32);

impl Tapped {
    pub fn count(&mut self, n: i32, touch: bool) -> u32 {
        if touch {
            self.0 = n;
            return 1;
        }
        if n <= self.0 {
            self.0 = 0;
        }
        (n - self.0).max(1) as u32
    }
}

pub(in super::super) fn click(button: &Button) -> Option<gtk4::GestureClick> {
    button
        .observe_controllers()
        .iter::<glib::Object>()
        .find_map(|controller| controller.ok()?.downcast().ok())
}

// Read the button's own gesture while it emits clicked. A keyboard or
// accessibility activation has no current release, even after a cancelled drag.
pub(super) fn button_release(button: &Button) -> Result<impl Fn() -> Option<MouseRelease>, String> {
    use gdk::EventType;
    let gesture = click(button).ok_or("button has no click gesture")?;
    let count = Rc::new(Cell::new(1));
    let presses = count.clone();
    let tapped = RefCell::<Tapped>::default();
    gesture.connect_pressed(move |gesture, n, _, _| {
        let touch = gesture
            .current_event()
            .is_some_and(|e| e.event_type() == EventType::TouchBegin);
        presses.set(tapped.borrow_mut().count(n, touch));
    });
    let gesture = gesture.downgrade();
    Ok(move || {
        let gesture = gesture.upgrade()?;
        let event = gesture.current_event()?;
        if !matches!(
            event.event_type(),
            EventType::ButtonRelease | EventType::TouchEnd
        ) {
            return None;
        }
        place(&gesture.widget()?, &event, count.get())
    })
}

/// The root overlay, which sits below the title and menu bars, outside page scrolling.
pub(super) fn viewport(window: &Window) -> Option<Widget> {
    let root = window.child()?;
    if root.is::<gtk4::Box>() {
        root.last_child()
    } else {
        Some(root)
    }
}

/// The box of a widget, from the corner of the viewport.
pub(in super::super) fn bounds(widget: &Widget) -> Option<gtk4::graphene::Rect> {
    let window = widget.native().and_downcast::<Window>()?;
    widget.compute_bounds(&viewport(&window)?)
}

/// Where an event of the pointer is in the page and in the widget.
pub(in super::super) fn place(
    widget: &Widget,
    event: &gdk::Event,
    detail: u32,
) -> Option<MouseRelease> {
    use gdk::ModifierType as M;
    let (x, y) = event.position()?;
    let window = widget.native().and_downcast::<Window>()?;
    let (dx, dy) = window.surface_transform();
    let point = gtk4::graphene::Point::new((x - dx) as f32, (y - dy) as f32);
    let client = window.compute_point(&viewport(&window)?, &point)?;
    let local = window.compute_point(widget, &point)?;
    let bounds = widget.compute_bounds(widget)?;
    let mask = event.modifier_state();
    let held = crate::Held {
        shift: mask.contains(M::SHIFT_MASK),
        control: mask.contains(M::CONTROL_MASK),
        alt: mask.contains(M::ALT_MASK),
        meta: mask.intersects(M::SUPER_MASK | M::META_MASK),
    };
    let border = [local.x() - bounds.x(), local.y() - bounds.y()];
    let mut release = held.release([client.x(), client.y()], Some(border), detail);
    release.modifiers |= pointer(event) << 4 | locks(event);
    Some(release)
}

fn pointer(event: &gdk::Event) -> u8 {
    use exact_engine_api::PointerType::{Mouse, Pen, Touch};
    use gdk::EventType::{TouchBegin, TouchEnd};
    let tool = event.device_tool().map(|tool| tool.tool_type());
    (match (event.event_type(), tool) {
        (TouchBegin | TouchEnd, _) => Touch,
        (_, None | Some(gdk::DeviceToolType::Mouse)) => Mouse,
        _ => Pen,
    }) as u8
}

/// The lock keys that are on, as an event record has them.
pub(in super::super) fn locks(event: &gdk::Event) -> u8 {
    use exact_core_plan::{CAPS_LOCK, NUM_LOCK};
    let keyboard = event.seat().and_then(|seat| seat.keyboard());
    keyboard.map_or(0, |keys| {
        let caps = if keys.is_caps_locked() { CAPS_LOCK } else { 0 };
        caps | if keys.is_num_locked() { NUM_LOCK } else { 0 }
    })
}

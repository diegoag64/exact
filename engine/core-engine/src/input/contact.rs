//! The pointer events of a range that the host draws with a native control.
use super::*;
use exact_engine_api::{Contact, ContactEdge};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The handler of this end of a press, and its record. A press that the system or the app
    /// ended is a `pointerup` where nothing hears `pointercancel`.
    pub(super) fn contact_event(
        &self,
        node: u32,
        contact: &Contact,
    ) -> Option<(SlotId, EventKind, Value)> {
        let (session, id) = self.mounted_node(node)?;
        let (Kind::Range, _) = self.view.sites.site(session.core(), id)? else {
            return None;
        };
        let reader = session.reader();
        let down = contact.edge == ContactEdge::Down;
        if down && (self.view.slot_disabled(&reader, id) || self.slot_inert(&reader, id)) {
            return None;
        }
        let kinds: &[EventKind] = match contact.edge {
            ContactEdge::Down => &[EventKind::Pointerdown],
            ContactEdge::Up => &[EventKind::Pointerup],
            ContactEdge::Cancel => &[EventKind::Pointercancel, EventKind::Pointerup],
        };
        let kind = *kinds.iter().find(|k| session.handler(id, **k).is_some())?;
        let record = pointer_record(
            ["mouse", "touch", "pen"][contact.pointer as usize],
            Self::release_offset(&self.view, session, node, contact.at),
            contact.at.client.map(f64::from),
            0.,
            f64::from(u8::from(down)),
            contact.pressure.into(),
            contact.at.modifiers,
            [
                self.plan.names_primary().then_some(Value::Bool(true)),
                self.plan.names_character().then_some(Value::NONE),
            ],
        );
        Some((id, kind, record))
    }

    /// Tell a range of the shown scene about a press.
    pub fn contact(&mut self, node: u32, contact: &Contact) -> Result<bool, String> {
        let Some((id, kind, record)) = self.contact_event(node, contact) else {
            return Ok(false);
        };
        let sample = self.sample_turn_clock();
        let session = self.session.as_mut().expect("mounted target");
        let changed = session
            .dispatch_at_args(id, kind, &[record], sample)
            .map_err(|e| format!("pointer dispatch failed: {e:?}"))?;
        #[cfg(not(exact_native))]
        self.after_companion_event(&changed);
        #[cfg(exact_native)]
        {
            let windows = self.project_changes(&changed, false);
            self.apply_changes(windows);
        }
        Ok(true)
    }
}

//! The press and its terminal send commit together. Only the runner can
//! settle the mutation. The view projects that outcome at the captured keys
//! in the originating list, even when a button has since been recycled.
use crate::{err, expr, prop_row, LowerError, Lowerer, IMPLIED};
use contract_syntax::{Attr, BinOp, Expr, MutationMode, Node, Span, Stmt};
use contract_types::{Scope, Ty};
use exact_kernel_style::PropId;
use exact_plan::{
    asm::Asm, ActionsId, ArmsId, BindingsRow, Code, MutationsId, Opcode, SlotsId, Stdlib, TypesId,
    Value,
};
use std::collections::BTreeMap;

pub(super) const PENDING: &str = "@listPending";

#[derive(Default)]
pub(super) struct ListActions {
    /// Two copies of a component share their spans, so an element's copy is part of its key.
    pub captures: BTreeMap<(Span, u32), ActionsId>,
    pub buttons: BTreeMap<(Span, u32), SlotsId>,
    /// The copy of the element that is being lowered.
    pub instance: u32,
    pub row: Option<(ArmsId, Expr)>,
    pub actions: BTreeMap<ActionsId, Invocation>,
}

#[derive(Clone, Copy)]
pub(super) struct Invocation {
    target: SlotsId,
    ty: TypesId,
    mutation: Option<MutationsId>,
}

impl Invocation {
    pub fn start(self, asm: &mut Asm) {
        asm.load_param(0)
            .field(0)
            .call(Stdlib::First)
            .simple(Opcode::Unwrap)
            .load_param(1);
        if self.mutation.is_none() {
            // Both Apple hosts clamp requests before the start to the closed
            // position. Alternate -0.25 and 0 so another synchronous press
            // moves the row again without an intervening pending frame. In a
            // right-to-left row -0.25 lies past the start, too little to see.
            asm.number(-0.25)
                .load_slot(self.target)
                .field(2)
                .simple(Opcode::Sub);
        }
        asm.record(self.ty).store_slot(self.target);
    }
}

impl Lowerer<'_> {
    pub(super) fn declare_list_action(
        &mut self,
        index: usize,
        writes: &mut Vec<SlotsId>,
    ) -> Result<Invocation, LowerError> {
        let action = &self.root.actions[index];
        let effects = action.effects();
        let mut sends = effects.iter().filter(|e| e.send);
        let send = sends.next();
        let invalid = send.is_some_and(|send| {
            sends.next().is_some()
                || !matches!(action.body.last(), Some(Stmt::Send { .. }))
                || self.root.mutations[self.mutation_names[send.target]].mode
                    != MutationMode::Newest
                || effects.iter().any(|e| !e.send && e.target == send.target)
                || self.root.actions.iter().enumerate().any(|(i, a)| {
                    i != index && a.effects().iter().any(|other| other.target == send.target)
                })
        });
        if invalid || self.has_local_effect(&action.body) {
            return err("lower-handler-type", format!("`{}` takes a `ListActionEvent`. Write one terminal `send` directly at the end of this action. Give it its own mutation. Omit `queue`, `parallel`, local effects and other writes to that mutation, or use a synchronous confirmation action.", action.name), action.span);
        }
        let mutation = send.map(|e| self.mutations[self.mutation_names[e.target]]);
        let sync = mutation.is_none();
        // A synchronous turn has no outstanding work. Its last target can be
        // shared across all confirmations, including two on the same row.
        if sync {
            if let Some(previous) = self
                .list_actions
                .actions
                .values()
                .find(|a| a.mutation.is_none())
            {
                writes.push(previous.target);
                return Ok(*previous);
            }
        }
        let record = if sync { "@list/confirmation" } else { "@list" };
        let ty = if let Some(&ty) = self.ty_ids.get(record) {
            ty
        } else {
            let key = self.ty_id(&Ty::String)?;
            let number = self.ty_id(&Ty::Number)?;
            let mut fields = vec![("key", key), ("list", number)];
            if sync {
                fields.push(("offset", number));
            }
            let ty = self.b.record(record, &fields);
            self.ty_ids.insert(record.into(), ty);
            ty
        };
        let mut init = Asm::new();
        init.str(self.b.str("")).number(-1.);
        if sync {
            init.number(0.);
        }
        init.record(ty);
        let empty = self.b.code(init);
        let name = if sync {
            "@list".into()
        } else {
            format!("@list/{}", action.name)
        };
        let target = self.b.slot(&name, ty, empty);
        if let Some(sites) = &mut self.sites {
            sites.list_action.get_or_insert(action.span);
            sites.slots.push(crate::Declared {
                name,
                ..sites.actions[index].clone()
            });
        }
        writes.push(target);
        Ok(Invocation {
            target,
            ty,
            mutation,
        })
    }

    pub(super) fn list_event(
        &mut self,
        tag: &str,
        ai: usize,
        span: Span,
        scope: &Scope,
        mut locals: u16,
    ) -> Result<Vec<Code>, LowerError> {
        if let Some(&slot) = self
            .list_actions
            .buttons
            .get(&(span, self.list_actions.instance))
        {
            let mut event = Asm::new();
            event.load_slot(slot).field(0);
            // Row presses carry a nonnegative arm. A menu carries the complement
            // of its snapshot slot until dispatch validates the mounted list.
            return Ok(vec![
                self.b.code(event),
                self.b.constant(&Value::Number(-1. - f64::from(slot.0))),
            ]);
        }
        let Some((list, key)) = self.list_actions.row.clone().filter(|_| {
            tag == "button" && self.list_actions.actions.contains_key(&self.actions[ai])
        }) else {
            return err("lower-handler-type", "Use a `ListActionEvent` on a button in a keyed list row, or in the `role=\"menu\"` that a `list` with `bind` names in `contextPopover`. Elsewhere, pass the key explicitly to an action taking a string.", span);
        };
        let mut asm = Asm::new();
        let ty = expr::compile(self, &mut asm, &key, scope, &mut locals)?;
        if !ty.is_string() {
            return err("lower-handler-type", "A `ListActionEvent` needs string keys. Use a string key or pass the row key to a button action explicitly.", span);
        }
        asm.list(1).record(self.ty_ids["ListActionEvent"]);
        Ok(vec![
            self.b.code(asm),
            self.b.constant(&Value::Number(list.0.into())),
        ])
    }

    fn invocation<'a>(&self, attrs: &'a [Attr]) -> Option<(&'a Attr, Invocation)> {
        let press = attrs.iter().rfind(|a| a.name == "press")?;
        let (_, _, i, _) = self.handler_target(press).ok()?;
        Some((press, *self.list_actions.actions.get(&self.actions[i])?))
    }

    fn targeted(
        &mut self,
        asm: &mut Asm,
        invocation: Invocation,
        list: f64,
        key: &Expr,
        scope: &Scope,
        mut locals: u16,
    ) -> Result<(), LowerError> {
        let other = asm.label();
        let end = asm.label();
        asm.load_slot(invocation.target)
            .field(1)
            .number(list)
            .simple(Opcode::Eq)
            .jump_if_false(other);
        asm.load_slot(invocation.target).field(0);
        expr::compile(self, asm, key, scope, &mut locals)?;
        asm.simple(Opcode::Eq).jump(end);
        asm.place(other).bool(false).place(end);
        Ok(())
    }

    // Fold the same predicate into both input acceptance and :disabled.
    pub(super) fn list_disabled(&self, attrs: &[Attr]) -> Option<Vec<Attr>> {
        let (press, invocation) = self.invocation(attrs)?;
        let button = (press.span, self.list_actions.instance);
        if self.list_actions.row.is_none() && !self.list_actions.buttons.contains_key(&button) {
            return None;
        }
        let mutation = invocation.mutation?;
        let span = press.span;
        // A second send would retire the first request, even on another row.
        // A row variable can shadow the mutation name, so keep its resolved ID.
        let pending = Expr::Call(
            PENDING.into(),
            vec![Expr::Number(mutation.0.into(), span)],
            span,
        );
        let mut rows = attrs.to_vec();
        if let Some(a) = rows.iter_mut().rfind(|a| a.name == "disabled") {
            a.value = Expr::Binary(
                BinOp::Or,
                Box::new(pending),
                Box::new(a.value.clone()),
                span,
            );
        } else {
            rows.push(Attr {
                name: "disabled".into(),
                value: pending,
                written: IMPLIED,
                span,
            });
        }
        Some(rows)
    }

    pub(super) fn list_binding(
        &mut self,
        attrs: &[Attr],
        children: &[Node],
        scope: &Scope,
        locals: u16,
    ) -> Result<Option<BindingsRow>, LowerError> {
        let Some((list, key)) = self.list_actions.row.clone() else {
            return Ok(None);
        };
        let Some(content) = attrs.iter().rfind(|a| a.name == "swipeContent") else {
            return Ok(None);
        };
        if crate::swipe_rows::closes_on_press(attrs) {
            return Ok(None);
        }
        let is_content = crate::swipe_rows::content_matcher(&content.value);
        let mut actions = BTreeMap::new();
        let mut stack: Vec<_> = children.iter().collect();
        while let Some(node) = stack.pop() {
            match node {
                Node::Each { .. } => continue,
                Node::Element { tag, attrs, .. } => {
                    if tag == "scroll" || tag == "list" || is_content(attrs) {
                        continue;
                    }
                    if tag == "button" {
                        if let Some((_, action)) = self.invocation(attrs) {
                            // Check a synchronous confirmation last so a settled
                            // write cannot hide its next close request.
                            actions.insert((action.mutation.is_none(), action.target.0), action);
                        }
                    }
                }
                _ => {}
            }
            stack.extend(node.children());
        }
        if actions.is_empty() {
            return Ok(None);
        }
        if let Some(a) = attrs.iter().rfind(|a| a.name == "scrollLeft") {
            return err("lower-handler-type", "Omit `scrollLeft` on a swipe row with a `ListActionEvent`. Its action closes the row when it finishes.", a.span);
        }
        let generated = attrs
            .iter()
            .any(|a| a.name == "swipeTrailing" && !a.written);
        let mut asm = Asm::new();
        let pending = asm.label();
        let end = asm.label();
        // The generated row tells UIKit to leave Delete revealed on release.
        if generated && actions.values().any(|a| a.mutation.is_some()) {
            asm.number(0.).simple(Opcode::Some);
        } else {
            asm.simple(Opcode::None);
        }
        // Keep the settled request on the stack until every matching action
        // has been checked. A pending write always takes precedence.
        for action in actions.values().copied() {
            let next = asm.label();
            self.targeted(&mut asm, action, list.0.into(), &key, scope, locals)?;
            asm.jump_if_false(next);
            if let Some(m) = action.mutation {
                self.mutation_read(&mut asm, m, Opcode::PendingMutation)
                    .simple(Opcode::Not)
                    .jump_if_false(pending);
                asm.simple(Opcode::Pop).number(0.);
            } else {
                asm.simple(Opcode::Pop).load_slot(action.target).field(2);
            }
            asm.simple(Opcode::Some).place(next);
        }
        asm.jump(end)
            .place(pending)
            .simple(Opcode::Pop)
            .simple(Opcode::None)
            .place(end);
        Ok(Some(prop_row(
            PropId::ScrollLeft,
            self.b.code(asm),
            IMPLIED,
        )))
    }
}

impl Lowerer<'_> {
    // Resolve the popover before lowering either sibling. The menu can precede its list.
    pub(super) fn list_menus(&mut self, view: &[Node], scope: &Scope) -> Result<(), LowerError> {
        if self.list_actions.actions.is_empty() {
            return Ok(());
        }
        let mut nodes: Vec<_> = view.iter().collect();
        let mut menus = BTreeMap::new();
        let mut lists = Vec::new();
        while let Some(node) = nodes.pop() {
            nodes.extend(node.children());
            let Node::Element {
                tag,
                attrs,
                children,
                span,
                instance,
                ..
            } = node
            else {
                continue;
            };
            let literal = |name| crate::menus::literal(attrs, name);
            if tag == "list" && attrs.iter().any(|a| a.name == "bind") {
                if let Some(menu) = literal("contextPopover") {
                    lists.push((menu, attrs, children, (*span, *instance)));
                }
            } else if literal("role") == Some("menu") {
                if let Some(id) = literal("id") {
                    menus.insert(id, children);
                }
            }
        }
        for (name, attrs, children, site) in lists {
            let span = site.0;
            let Some(menu) = menus.get(name) else {
                continue;
            };
            let mut buttons = Vec::new();
            let mut items: Vec<_> = menu.iter().collect();
            while let Some(node) = items.pop() {
                if let Node::Element {
                    tag,
                    attrs,
                    instance,
                    ..
                } = node
                {
                    if tag == "button" {
                        let press = self.invocation(attrs);
                        buttons.extend(press.map(|(press, _)| (press.span, *instance)));
                        continue;
                    }
                    if tag == "list" {
                        continue;
                    }
                }
                items.extend(node.children());
            }
            if buttons.is_empty() {
                continue;
            }
            if !self
                .row_key(children, scope)
                .is_some_and(|key| key.is_string())
            {
                return err("lower-handler-type","A `ListActionEvent` in a menu needs string keys. Use a string key and bind the list to its string selection.",span);
            }
            let [Node::Each { body, .. }] = children.as_slice() else {
                continue;
            };
            let [Node::Element {
                attrs: row,
                span: row_span,
                instance: row_instance,
                ..
            }] = body.as_slice()
            else {
                continue;
            };
            if attrs.iter().chain(row).any(|a| a.name == "contextmenu")
                || row.iter().any(|a| a.name == "contextPopover")
            {
                return err("lower-handler-type","A `ListActionEvent` in the menu of a list takes its keys when the menu opens. Remove `contextmenu`, and write `contextPopover` on the list alone.",span);
            }
            let event = self.ty_ids["ListActionEvent"];
            let number = self.ty_id(&Ty::Number)?;
            let title = format!("@listMenu/{name}");
            let ty = self.b.record(
                &title,
                &[("event", event), ("slot", number), ("generation", number)],
            );
            let mut empty = Asm::new();
            empty
                .list(0)
                .record(event)
                .number(-1.)
                .number(-1.)
                .record(ty);
            let init = self.b.code(empty);
            let slot = self.b.slot(&title, ty, init);
            let mut capture = Asm::new();
            capture.load_param(0).store_slot(slot);
            let code = self.b.code(capture);
            let action = self.b.action(&title, &[("@listMenu", ty)], &[slot], code);
            if let Some(sites) = &mut self.sites {
                let site = || crate::Declared {
                    name: title.clone(),
                    span,
                    instance: 0,
                    component: None,
                };
                sites.slots.push(site());
                sites.actions.push(site());
                sites.list_menu.get_or_insert(span);
            }
            for site in [site, (*row_span, *row_instance)] {
                self.list_actions.captures.insert(site, action);
            }
            for button in buttons {
                if self.list_actions.buttons.insert(button, slot).is_some() {
                    return err(
                        "lower-handler-type",
                        "Two lists name this menu in `contextPopover`. Give each list with `bind` its own menu for a `ListActionEvent`.",
                        span,
                    );
                }
            }
        }
        Ok(())
    }
}

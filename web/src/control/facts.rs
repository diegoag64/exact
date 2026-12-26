//! The five facts of a page's structure that select parts of its control writer
//! (LLP 1172.011.000 §7), and what each selects. The admitted writer, its recorder and the
//! reference writer read the one rule here.
use super::{pick, textarea, ColdControls, Hooks, RowHooks};
use crate::{plan::Plan, projection::props};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::EventKind::{Change, Input};

/// Whether a node is mounted once and for the page's life: no region arm (`if`, `match`, `for`,
/// a keyed region, a component instance under one) and no list window is among its ancestors.
/// What a region's subject reads is not asked.
pub(crate) fn unconditional(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    node.arm.is_none() && !crate::list_window::contains_node(plan, node)
}

/// Whether a control's row, as the emitter lowered it, gives `controlListen` a reader. A lowered
/// `input` on a text field keeps its press as the field's reader; on any other control the row
/// carries `click` and installs none.
pub(super) fn listened(lowered: &Plan, node: &exact_plan::NodesRow) -> bool {
    node.handlers.iter().any(|id| {
        matches!(lowered.handler(id).event, Change | Input)
            || node.node_type == NodeType::TextInput as u8
                && lowered.facts.route_inputs.contains(&(id.0 as usize))
    })
}

/// How a script finds that an `inert` part holds a control. An open modal dialog escapes the
/// `inert` of its ancestors, but not its own
/// (https://html.spec.whatwg.org/multipage/interaction.html#modal-dialogs-and-inert-subtrees).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Inert {
    /// No dialog of the page stands in a part that the app made inert.
    #[default]
    Ancestors,
    /// One can. The selector finds a covered route page, which also blocks the dialogs in it.
    Modal(Option<&'static str>),
}

impl Inert {
    pub(crate) fn for_plan(plan: &Plan) -> Self {
        let authored = crate::plan::has_prop(plan.bindings.iter(), PropId::Inert);
        if authored && holds_dialog(plan) {
            Self::Modal(crate::focus::pages(plan).map(|pages| pages.covered))
        } else {
            Self::Ancestors
        }
    }

    /// The expression that is true where `inert` blocks `node`.
    pub(crate) fn blocks(self, node: &str) -> String {
        let nearest = format!("{node}.closest('[inert],dialog:modal')?.matches('[inert]')");
        match self {
            Self::Ancestors => self.closest(node, "[inert]"),
            Self::Modal(None) => nearest,
            Self::Modal(Some(covered)) => format!("({nearest}||{node}.closest('{covered}'))"),
        }
    }

    /// `node.closest(selector)` as a condition, for a list of selectors that names `[inert]`.
    pub(crate) fn closest(self, node: &str, selector: &str) -> String {
        if self == Self::Ancestors {
            return format!("{node}.closest('{selector}')");
        }
        let others = selector.replace("[inert],", "").replace(",[inert]", "");
        format!("({node}.closest('{others}')||{})", self.blocks(node))
    }

    /// The expression that is true where control `n` cannot act.
    pub(crate) fn closes(self, disabled: bool) -> String {
        match (self, disabled) {
            (Self::Ancestors, true) => "n.matches(':disabled,[inert],[inert] *')".into(),
            (Self::Ancestors, false) => "n.matches('[inert],[inert] *')".into(),
            (_, true) => format!("(n.matches(':disabled')||{})", self.blocks("n")),
            (_, false) => self.blocks("n"),
        }
    }
}

/// Whether a dialog can stand in a part that the app makes inert.
fn holds_dialog(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        crate::projection::nodes::plan_element(plan, &node).is_ok_and(|(tag, _)| tag == "dialog")
            && (crate::mode::ancestry(plan, crate::mode::parent(plan, &node))
                .any(|id| props::has_prop(plan, id.0 as usize, PropId::Inert))
                || moves(plan, node.arm))
    })
}

/// Whether a component chooses the place of what `arm` holds: the arm is in the component's shared
/// body or in the children that a use gives it.
fn moves(plan: &Plan, arm: Option<exact_plan::ArmsId>) -> bool {
    plan.arm_path(arm).last().is_some_and(|(root, _)| {
        plan.fill_call(root).is_some() || plan.component_defs.iter().any(|def| def.arm == root)
    })
}

/// `if(a||b)then` over the tests a page's facts keep, or nothing where they keep none.
pub(super) fn tested(tests: &[(bool, &str)], joiner: &str, then: &str) -> String {
    let kept: Vec<_> = tests.iter().filter(|t| t.0).map(|t| t.1).collect();
    if kept.is_empty() {
        return String::new();
    }
    format!("if({}){then}", kept.join(joiner))
}

impl ColdControls {
    /// Keeps what a document outside admission needs. Only a large one keeps
    /// presses and choices.
    pub(crate) fn leave(&mut self, large: bool) {
        *self = Self {
            pressed: self.pressed,
            queued: large && self.pressed,
            picked: self.picked,
            picks: self.picked.filter(|_| large),
            press_point: large && self.press_point,
            routed: self.routed,
            discrete: self.discrete,
            login: self.login,
            mounted_reader: self.mounted_reader,
            mounted: self.mounted,
            inert: self.inert,
            persisted_text: self.persisted_text,
            starts: self.starts,
            ..Default::default()
        };
    }

    /// Takes the facts of an admitted document's structure that cut its recorder and drain
    /// (LLP 1172.011.000 §7) from the hooks' reading of the plan.
    pub(crate) fn cut(&mut self, plan: &Plan, facts: &Hooks) {
        self.single = !facts.many;
        self.calendar = facts.calendar;
        self.text_inputs = plan.nodes.iter().all(|node| {
            node.node_type != NodeType::Control as u8
                || crate::projection::nodes::plan_element(plan, &node)
                    .is_ok_and(|(tag, _)| tag != "input")
        });
        self.no_textarea = !plan.nodes.iter().any(|node| textarea(plan, &node));
    }
}

impl Hooks {
    pub(crate) fn select_inputs(&self, plan: &Plan, rows: &mut RowHooks) {
        use crate::projection::nodes::plan_element;
        if rows.window_rows
            && rows.control_dispatch.is_none()
            && !plan.nodes.iter().any(|node| {
                plan_element(plan, &node).is_ok_and(|(tag, _)| {
                    matches!(tag.as_str(), "input" | "select" | "textarea" | "option")
                })
            })
        {
            rows.attrs.clear();
        }
        let filtered = plan.facts.cold_region.is_some() && !self.ordinary;
        let included = |node: &exact_plan::NodesRow| {
            !filtered || crate::regions::included(plan, node.parent, node.arm)
        };
        rows.row_input = plan.view_nodes().any(|(_, node)| {
            node.node_type == NodeType::TextInput as u8 && included(&node) && !textarea(plan, &node)
        });
        if filtered
            && !rows.row_input
            && !plan.view_nodes().any(|(_, node)| {
                included(&node) && plan_element(plan, &node).is_ok_and(|(tag, _)| tag == "input")
            })
        {
            rows.click = "";
        }
    }

    /// A removed row retires the managed controls inside it: only where one can leave the page.
    pub(super) fn retires(&self) -> bool {
        self.selected && self.removable
    }

    /// The expression that is true where control `n` cannot act, by what the page can do to one:
    /// disable it, make an ancestor inert, both or neither.
    pub(super) fn closed(&self) -> Option<String> {
        match (self.disabled, self.inert) {
            (disabled, true) => Some(self.blocking.closes(disabled)),
            (true, false) => Some("n.matches(':disabled')".into()),
            (false, false) => None,
        }
    }

    /// A closed control's event is dropped and the control repaired, where one can be closed.
    pub(super) fn blocked(&self) -> String {
        self.closed().map_or_else(String::new, |closed| {
            format!("if({closed})return controlRepair(n),'Dropped';")
        })
    }

    /// The closed control's door. A writer that delivers to text fields alone drops a retired
    /// or detached field's event where a field can leave the page, and a closed one's where
    /// one can close. Any other writer's door also carries every other node's press, and is whole.
    pub(super) fn door(&self, text_only: bool) -> String {
        if !text_only {
            return format!("if(n._retired)return 'Dropped';if(!n._control)return run(e);if(!r.isConnected||!r.contains(n))return 'Dropped';if(n.matches(':disabled')||{})return controlEnd(n),'Dropped';", self.blocking.blocks("n"));
        }
        let gone = pick(
            self.removable,
            "if(n._retired||!n.isConnected||!r.contains(n))return 'Dropped';",
        );
        format!("{gone}{}", self.blocked())
    }

    /// The guard on the repair that follows a delivery: a field that cannot leave the page
    /// needs none. `pending` keeps an awaited offer.
    pub(super) fn present_repair(&self, text_only: bool, pending: &str) -> String {
        if text_only && !self.removable {
            String::new()
        } else {
            format!("if(r.contains(n){pending})")
        }
    }

    /// Every managed control's row installs a reader, so none is repaired without a delivery.
    pub(super) fn all_read(&self) -> bool {
        !self.unread && !self.unread_row
    }

    /// How a history return orders its deliveries: with more than one control the focused one
    /// is last. The parts are the declarations, the queueing of one reading, and the close.
    pub(super) fn return_order(&self) -> [&'static str; 3] {
        if self.many {
            [
                "const active=document.activeElement,pending=[];let last;",
                "{const item=[n,p];if(n===active)last=item;else pending.push(item);}",
                "if(last)pending.push(last);",
            ]
        } else {
            ["const pending=[];", "pending.push([n,p]);", ""]
        }
    }
}

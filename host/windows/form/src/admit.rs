//! A field owns its value while mounted. Check every branch before launch.
use exact_core_plan::{
    native_tables::literal_string,
    vocab::{NodeType, PropId, StyleId},
    Links, StyleColumn,
};
use exact_plan::{BindingKind, EventKind, NodesRow, Plan};
use std::collections::BTreeSet;

pub(super) const LINKS: Links = Links {
    data: None,
    fetches: None,
    regions: if APPS {
        exact_core_link::dynamic(StyleColumn::Neutral).regions
    } else {
        None
    },
    routes: if APPS {
        Some(exact_core_plan::ROUTES)
    } else {
        None
    },
    ..exact_core_link::dynamic(StyleColumn::Neutral)
};

pub(super) use exact_windows::field::admit::check_input;
use exact_windows::field::admit::{check_writers, field_slot};

pub enum AppPlan {
    Display(exact_windows::Program),
    Form(Box<FormPlan>),
}

impl AppPlan {
    pub fn decode(bytes: &[u8], url: &str) -> Result<Self, String> {
        let mut plan = decode_plan(bytes)?;
        // Inspect inactive branches too. A rejected form cannot fall
        // through to a display with no editor.
        let editor = |n: NodesRow| n.node_type == NodeType::TextInput as u8;
        let fields = plan.nodes.iter().any(editor);
        if fields || has_menu(&plan) {
            match FormPlan::admit(plan, Entry::App(url)) {
                Ok(form) => return Ok(Self::Form(Box::new(form))),
                Err(error) if fields => return Err(error),
                Err(_) => plan = decode_plan(bytes)?,
            }
        }
        exact_windows::Program::admit(plan, url).map(Self::Display)
    }
}

fn decode_plan(bytes: &[u8]) -> Result<Plan, String> {
    Plan::decode_admitted::<{ LINKS.admitted_tables_mask() }>(bytes)
        .map_err(|e| format!("rebuild with contract build --target windows: {e:?}"))
}

const APPS: bool = cfg!(feature = "apps");
const GROUPS: [&str; 6] = ["file", "app", "edit", "view", "help", "about"];

pub(super) fn has_menu(plan: &Plan) -> bool {
    APPS && plan.regions.is_empty()
        && exact_core_plan::native_tables::node_has(plan, NodeType::Control, PropId::MenuPlacement)
}

pub(super) fn shortcut(s: &str) -> Option<u8> {
    let (modifier, key) = s.split_once('+')?;
    let [k] = key.as_bytes() else { return None };
    (matches!(modifier, "Mod" | "Ctrl" | "Control") && k.is_ascii_alphabetic())
        .then(|| k.to_ascii_uppercase())
}

enum Entry<'a> {
    Profile,
    Fixed,
    App(&'a str),
}

pub struct FormPlan {
    pub(super) url: Option<String>,
    pub(super) plan: Plan,
    pub(super) fields: usize,
    pub(super) buttons: usize,
    pub(super) computed_inputs: Vec<String>,
}

impl FormPlan {
    pub fn profile() -> Result<Self, String> {
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/profile.plan"));
        Self::admit(decode_plan(bytes)?, Entry::Profile)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        Self::admit(decode_plan(bytes)?, Entry::Fixed)
    }

    pub fn routed(&self) -> bool {
        self.url.is_some()
    }

    #[cfg(feature = "documents")]
    pub fn uses_markdown(&self) -> bool {
        exact_core_plan::native_tables::node_has(&self.plan, NodeType::TextInput, PropId::Markup)
    }

    fn admit(plan: Plan, entry: Entry<'_>) -> Result<Self, String> {
        if !plan.component_uses.is_empty() || !plan.surfaces.is_empty() {
            return Err("use a form without embedded components".into());
        }
        if !plan.regions.is_empty() {
            if !APPS || !matches!(entry, Entry::App(_)) {
                return Err("use a fixed form or enable apps for conditional regions".into());
            }
            if plan
                .regions
                .iter()
                .any(|r| r.kind != exact_plan::RegionKind::When)
            {
                return Err("form regions support only if and else".into());
            }
        }
        let embedded = matches!(entry, Entry::Profile);
        let url = match entry {
            Entry::App(url) if APPS && plan.router.is_some() => Some(url.into()),
            _ if plan.router.is_some() || !plan.routes.is_empty() => {
                return Err("open a routed form with the apps feature".into());
            }
            Entry::App(url) if url != "/" => {
                return Err("a Windows form without routes opens only at /".into())
            }
            _ => None,
        };
        if !plan.sources.is_empty()
            || !plan.resources.is_empty()
            || !plan.fetches.is_empty()
            || !plan.modules.is_empty()
            || !plan.timers.is_empty()
            || !plan.sequences.is_empty()
            || plan.slots.iter().any(|s| s.persist)
            || exact_core_plan::any_command(&plan, |_, _| true)
        {
            return Err("use local state without services, commands, timers or persistence".into());
        }
        let markdown = cfg!(feature = "markdown");
        let mut slots = BTreeSet::new();
        let mut actions = BTreeSet::new();
        let mut fields = 0;
        let mut menu_only = true;
        let mut buttons = 0;
        let mut captions = BTreeSet::new();
        let mut inputs = Vec::new();
        for node in plan.nodes.iter() {
            menu_only &= node.node_type != NodeType::ScrollView as u8;
            fields += usize::from(node.node_type == NodeType::TextInput as u8);
            if let Some(parent) = node
                .parent
                .filter(|&p| plan.node(p).node_type == NodeType::Control as u8)
            {
                if !captions.insert(parent) || !plain_caption(&plan, node) {
                    return Err("give each button one constant text caption".into());
                }
            } else if node.node_type == NodeType::Control as u8 && !embedded {
                let (action, placed) = button_action(&plan, node)?;
                actions.insert(action);
                menu_only &= placed;
                buttons += 1;
            } else if let Some(slot) =
                field_slot(&plan, node, embedded, markdown, &mut actions, &mut inputs)?
            {
                if !slots.insert(slot) {
                    return Err("use a distinct state slot for each field".into());
                }
            }
        }
        if fields == 0 && (buttons == 0 || !menu_only) {
            return Err("include an input or textarea in the form".into());
        }
        if captions.len() != buttons {
            return Err("give each button one constant text caption".into());
        }
        // An earlier action can write the slot of a later field.
        check_writers(&plan, actions, &slots)?;
        LINKS.admit_selected::<false>(&plan)?.require_supported()?;
        Ok(Self {
            url,
            plan,
            fields,
            buttons,
            computed_inputs: inputs,
        })
    }
}

fn plain_caption(plan: &Plan, node: NodesRow) -> bool {
    if node.node_type != NodeType::Text as u8 || !node.handlers.is_empty() || node.bindings.len != 1
    {
        return false;
    }
    let b = plan.binding(node.bindings.iter().next().unwrap());
    b.kind == BindingKind::Prop
        && b.id == PropId::Text as u16
        && literal_string(plan, b.expr)
            .is_some_and(|s| !s.trim().is_empty() && !s.contains(['\0', '\n', '\r']))
}

fn button_action(plan: &Plan, node: NodesRow) -> Result<(exact_plan::ActionsId, bool), String> {
    let mut button = false;
    let mut placement = None;
    let mut key = None;
    for id in node.bindings.iter() {
        let b = plan.binding(id);
        let literal = literal_string(plan, b.expr);
        if b.kind == BindingKind::Style {
            let is = |style: StyleId| b.id == style as u16;
            if (is(StyleId::Appearance) && literal == Some("auto"))
                || (is(StyleId::Display) && literal == Some("flex"))
                || (is(StyleId::BoxSizing) && literal == Some("border-box"))
                || ((is(StyleId::Width) || is(StyleId::Height))
                    && exact_plan::is_literal(plan, plan.code(b.expr)))
            {
                continue;
            }
            return Err("use a native button with constant dimensions and default styling".into());
        }
        match PropId::from_wire(b.id) {
            Some(PropId::Type) if literal == Some("button") => button = true,
            Some(PropId::AccessibilityRole) if literal == Some("button") => (),
            Some(PropId::MenuPlacement | PropId::AccessibilityKeyShortcuts) if !APPS => {
                return Err("enable apps for fixed form menus".into());
            }
            Some(PropId::MenuPlacement) if plan.regions.is_empty() => placement = Some(literal),
            Some(PropId::AccessibilityKeyShortcuts) => key = Some(literal.and_then(shortcut)),
            Some(PropId::Id | PropId::TestId) if literal.is_some() => (),
            _ => return Err("use a plain button with its caption as the accessible name".into()),
        }
    }
    if (placement.is_some() || key.is_some())
        && (!GROUPS.contains(&placement.flatten().unwrap_or_default()) || key == Some(None))
    {
        return Err("use a standard Windows menu button with an optional Mod+letter".into());
    }
    if !button || node.handlers.len != 1 {
        return Err("use a button with one press action".into());
    }
    let handler = plan.handler(node.handlers.iter().next().unwrap());
    if handler.event != EventKind::Press
        || !handler.args.is_empty()
        || plan.action(handler.action).params.len != 0
    {
        return Err("use a button press action without arguments".into());
    }
    Ok((handler.action, placement.is_some()))
}

//! What a host that moves or fades boxes itself reads from one mounted node.
use exact_core_plan::{
    lists, node_bindings, paint::PaintInputs, presentation, vocab::NodeType, vocab::StyleId,
    BindingKey, Session,
};
use exact_plan::{NodesId, NodesRow, Plan};

/// The transform a box is styled with, and the text of its `transition`, `animation` and
/// `-exact-exit-animation`.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionStyle {
    pub scale: [f32; 2],
    /// Pixels across and down, then percentages of the box.
    pub translate: [f32; 4],
    pub degrees: f32,
    /// The text of its `transform` list, `"none"` while the declaration has no value, and
    /// `None` when the node declares none.
    pub list: Option<String>,
    /// From the center to the `transform-origin`: pixels across and down, then percentages.
    pub origin: [f32; 4],
    /// `None` when the node declares none.
    pub transition: Option<String>,
    pub animation: Option<String>,
    pub exit: Option<String>,
}

/// Whether an app declares any of them on a box. Its nodes are read only then.
pub(super) fn declared(plan: &Plan, uses: &exact_core_plan::Counts) -> bool {
    let named = |key: &String| {
        let style = key.strip_prefix("style.").unwrap_or_default();
        let known = [
            "transition",
            "animation",
            "exit_animation",
            "rotate",
            "rotate_axis",
        ];
        known.contains(&style) || style.starts_with("scale") || style.starts_with("translate")
    };
    uses.keys().any(named) || uses.contains_key("style.transform") && lists_a_box(plan)
}

/// A shape in an `svg` draws its own `transform`.
fn lists_a_box(plan: &Plan) -> bool {
    let shape = |node: &NodesRow| {
        let kind = NodeType::from_wire(node.node_type);
        kind.is_some_and(|k| k == NodeType::SvgGroup || k.is_svg_shape())
    };
    let mut boxes = plan.nodes.iter().filter(|node| !shape(node));
    boxes.any(|node| node_bindings(plan, &node).any(|b| b.is_style(StyleId::Transform)))
}

/// Whether a declaration can give its nodes another opacity later.
pub(super) fn opacity_varies(plan: &Plan, declaration: u32) -> bool {
    declaration != lists::VIEW
        && node_bindings(plan, &plan.node(NodesId(declaration))).any(|b| {
            b.is_style(StyleId::Opacity) && exact_core_plan::literal_value(plan, &b).is_none()
        })
}

/// `None` for a node that has no transform and declares no motion.
pub(super) fn read<const DATA: bool, const SELECT: u32>(
    session: &Session<DATA, SELECT>,
    slot: exact_core::SlotId,
    (plan, declaration): (&Plan, u32),
    paint: Option<&PaintInputs<'_>>,
) -> Option<Box<MotionStyle>> {
    if declaration == lists::VIEW {
        return None;
    }
    let declaration = plan.node(NodesId(declaration));
    let text = |style| {
        let binding = node_bindings(plan, &declaration)
            .filter(|b| b.is_style(style))
            .last()?;
        let value = exact_core_plan::literal_value(plan, &binding)
            .or_else(|| session.mounted_style(slot, style))?;
        let text = presentation::transition_text(&value).unwrap_or("none");
        Some(text.to_owned())
    };
    let [x, y] = paint.and_then(|p| p.translate).unwrap_or_default();
    let [across, down] = paint.and_then(|p| p.translate_percent).unwrap_or_default();
    let turn = paint.and_then(|p| p.rotation).map(|r| r.transform());
    let origin = paint.and_then(|p| p.scale_origin).unwrap_or_default();
    let ([ox, oy], [ow, oh]) = (origin.length, origin.percent);
    // No product draws the list.
    #[cfg(exact_core_product)]
    let list = None;
    #[cfg(not(exact_core_product))]
    let list = paint
        .and_then(|p| p.transform_list)
        .or_else(|| {
            let mut own = node_bindings(plan, &declaration);
            own.any(|b| b.is_style(StyleId::Transform))
                .then_some("none")
        })
        .map(Into::into);
    let style = MotionStyle {
        scale: paint.and_then(|p| p.scale).unwrap_or([1.; 2]),
        translate: [x, y, across, down],
        degrees: turn.and_then(presentation::planar_degrees).unwrap_or(0.),
        list,
        origin: [ox, oy, ow, oh],
        transition: text(StyleId::Transition),
        animation: text(StyleId::Animation),
        exit: text(StyleId::ExitAnimation),
    };
    let moves = style.scale != [1.; 2] || style.translate != [0.; 4] || style.degrees != 0.;
    let played = [
        &style.list,
        &style.transition,
        &style.animation,
        &style.exit,
    ];
    (moves || played.iter().any(|text| text.is_some())).then(|| Box::new(style))
}

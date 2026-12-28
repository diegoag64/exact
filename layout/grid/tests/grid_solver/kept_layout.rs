//! A grid that is measured where it was laid out is answered by that layout.
use super::*;

/// Asks its only child for a layout and then for a measure, each in the space of its turn.
struct Asks(usize);

std::thread_local! {
    static ANSWERS: std::cell::RefCell<Vec<FragmentId>> = const { std::cell::RefCell::new(vec![]) };
    static MEASURED_IN: std::cell::RefCell<ConstraintSpace> = std::cell::RefCell::default();
}

/// 100 wide, in a container 80 high.
fn laid_out_in() -> ConstraintSpace {
    ConstraintSpace {
        available: [Available::Definite(px(100)), Available::MaxContent],
        percent_basis: [Some(px(100)), Some(px(80))],
        ..Default::default()
    }
}

impl SolverFrame for Asks {
    fn step(&mut self, ctx: &mut StepContext<'_>, _: &mut Budget) -> FrameStep {
        if let Some(Ok(FrameAnswer::Layout(id))) = ctx.child {
            ctx.arena.retain(id);
            ANSWERS.with_borrow_mut(|all| all.push(id));
        }
        self.0 += 1;
        let kind = match self.0 {
            1 => QuestionKind::Layout(laid_out_in()),
            2 => QuestionKind::Measure(MEASURED_IN.with_borrow(Clone::clone)),
            _ => {
                return FrameStep::Finish(FrameAnswer::Layout(ctx.arena.insert(Fragment {
                    node: ctx.node,
                    key: ctx.key.unwrap(),
                    ..Default::default()
                })))
            }
        };
        FrameStep::Ask(Question {
            node: ctx.tree.children(ctx.node)[0],
            solver: Solver::Grid,
            kind,
        })
    }
}

/// The height of a grid in its layout and in a measure in `space`, and whether both are one answer.
fn heights(space: ConstraintSpace) -> ([i32; 2], bool) {
    let mut half = source(vec![], vec![]);
    half.size[1] = LengthValue::Percent(0.5);
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, BoxStyle::default());
    tree.insert(Some(root), half);
    let mut registry = SolverRegistry::new(|node, kind| {
        Ok(match node.index {
            0 => Box::new(Asks(0)),
            _ => Box::new(Leaf(kind.clone())),
        })
    });
    register_grid(&mut registry);
    ANSWERS.take();
    MEASURED_IN.set(space);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.start(root, laid_out_in(), Solver::Block).unwrap();
    while !matches!(job.step(&mut Budget::new(1000)), Poll::Done(_)) {}
    let answers = ANSWERS.take();
    let [laid_out, measured] = answers[..] else {
        panic!("{answers:?}")
    };
    let height = |id| job.arena().get(id).size.height.raw() / 64;
    ([height(laid_out), height(measured)], laid_out == measured)
}

#[test]
fn a_layout_answers_a_measure_in_the_same_space_only() {
    let same = laid_out_in();
    assert_eq!(heights(same.clone()), ([40, 40], true));
    // Another height to take percentages of, and nothing else.
    let mut other = same.clone();
    other.percent_basis[1] = Some(px(60));
    assert_eq!(heights(other), ([40, 30], false));
    let mut fixed = same;
    fixed.fixed[1] = Some((px(50), Definite(true)));
    assert_eq!(heights(fixed), ([40, 50], false));
}

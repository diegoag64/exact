use super::*;

#[test]
fn a_row_released_in_place_finishes_its_scale() {
    let mut engine = Engine::new();
    let mut rt = GestureRuntime::new();
    let reorder = rt.reorder_mut();
    let (list, handles) = make_list(
        10,
        "a",
        None,
        120.,
        300.,
        180.,
        180.,
        0.,
        3,
        0..3,
        60.,
        100,
        200,
        &["x", "y", "z"],
    );
    reorder.sync_lists(vec![list], handles, &mut engine, 0.);
    // Back over its slot and still, so only the scale is left to settle.
    for (phase, y, time) in [
        (PointerPhase::Down, 330., 0.),
        (PointerPhase::Move, 345., 0.05),
        (PointerPhase::Move, 330., 0.2),
        (PointerPhase::Move, 330., 0.4),
        (PointerPhase::Up, 330., 0.4),
    ] {
        reorder.step_pointer_root(1, phase, 140., y, time, &[200], 8., &mut engine);
    }
    reorder.advance(0.416, &mut engine);
    let landing = reorder.lifted_visual(&engine).expect("a scaled copy");
    assert!(
        landing.dy == 0. && landing.scale > 1. && landing.scale < 1.03,
        "{landing:?}"
    );
    let scale = last_lifted_frame(reorder, &mut engine).scale;
    assert!(
        (scale - 1.).abs() < 0.002,
        "the copy vanished at scale {scale}"
    );
}

#[test]
fn copying_the_last_row_beside_itself_needs_no_move_confirmation() {
    let mut engine = Engine::new();
    let mut reorder = ReorderSession::new();
    let (list, handles) = make_list(
        10,
        "rows",
        None,
        0.,
        0.,
        320.,
        220.,
        0.,
        2,
        0..2,
        74.,
        100,
        200,
        &["a", "b"],
    );
    reorder.sync_lists(vec![list], handles, &mut engine, 0.);
    reorder.step_pointer_root(
        1,
        PointerPhase::Down,
        20.,
        111.,
        0.,
        &[201],
        8.,
        &mut engine,
    );
    reorder.step_pointer_root(1, PointerPhase::Move, 20., 90., 0.05, &[], 8., &mut engine);
    let (_, events) = reorder.step_pointer_with_copy(
        1,
        PointerPhase::Up,
        20.,
        90.,
        0.1,
        &[],
        8.,
        &mut engine,
        true,
    );
    let drops = commits(&events);
    assert_eq!(drops.len(), 1);
    assert_eq!(
        drops[0].format_payload(),
        r#"["b",null,"rows","rows","copy"]"#
    );
    assert_eq!(reorder.phase(), ReorderPhase::Idle);
    assert!(!reorder.is_row_hidden(101, &engine));
}

//! What a check says of a reading. The session and a browser page both supply readings.
use contract_syntax::{LayoutOperand, StateComparison, Step};

pub(crate) fn name(step: &Step, read: Result<String, String>) -> Option<String> {
    let Step::ExpectName { target, value, .. } = step else {
        unreachable!("only a name check reads a name")
    };
    match read {
        Ok(name) if name == *value => None,
        Ok(name) => Some(format!(
            "expected name {target:?} to be {value:?}, got {name:?}"
        )),
        Err(why) => Some(why),
    }
}

pub(crate) fn focused(target: &str, read: Result<bool, String>) -> Option<String> {
    match read {
        Ok(true) => None,
        Ok(false) => Some(format!("expected {target:?} to be focused")),
        Err(why) => Some(why),
    }
}

/// `actual` is `None` when no node has the test ID.
pub(crate) fn disabled(step: &Step, actual: Option<bool>) -> Option<String> {
    let Step::ExpectDisabled {
        target, disabled, ..
    } = step
    else {
        unreachable!("only `expect disabled` and `expect enabled` read this")
    };
    match actual {
        None => Some(format!("no node has test ID {target:?}")),
        Some(actual) if actual == *disabled => None,
        Some(_) => {
            let expected = if *disabled { "disabled" } else { "enabled" };
            Some(format!("expected {expected} {target:?}"))
        }
    }
}

/// The boxes and dimensions that a layout check compares.
pub(crate) fn measures(step: &Step) -> Vec<(String, String)> {
    let Step::ExpectLayout {
        target,
        dimension,
        value,
        ..
    } = step
    else {
        unreachable!("only a layout check measures boxes")
    };
    let mut measures = vec![(target.clone(), dimension.clone())];
    if let LayoutOperand::BoxMeasure {
        target, dimension, ..
    } = value
    {
        measures.push((target.clone(), dimension.clone()));
    }
    measures
}

/// `read` holds one value for each of `measures`.
pub(crate) fn layout(
    step: &Step,
    read: Result<Vec<f64>, String>,
) -> Result<Option<String>, String> {
    let Step::ExpectLayout {
        target,
        dimension,
        comparison,
        value,
        tolerance,
        ..
    } = step
    else {
        unreachable!("only a layout check compares measurements")
    };
    let observed = match read {
        Ok(values) => values,
        Err(reason) => return Ok(Some(reason)),
    };
    let (actual, expected) = match (observed.as_slice(), value) {
        ([actual], LayoutOperand::Points(wanted)) => (*actual, *wanted),
        ([actual, other], LayoutOperand::BoxMeasure { offset, .. }) => {
            // Compare the measured gap to the offset so a small offset is not
            // lost when added to a large viewport coordinate.
            (*actual - *other, offset.unwrap_or(0.))
        }
        _ => return Err("the layout measurement is incomplete".into()),
    };
    let within = tolerance.unwrap_or(0.);
    let (holds, sign) = match comparison {
        StateComparison::Equal => (
            expected >= actual - within && expected <= actual + within,
            "==",
        ),
        StateComparison::AtLeast => (actual + within >= expected, ">="),
        StateComparison::AtMost => (actual - within <= expected, "<="),
        StateComparison::In => return Err("layout requires a numeric comparison".into()),
    };
    if holds {
        return Ok(None);
    }
    let left = match value {
        LayoutOperand::Points(_) => format!("{target:?} {dimension}"),
        LayoutOperand::BoxMeasure {
            target: other,
            dimension: measure,
            ..
        } => format!("the gap from {other:?} {measure} to {target:?} {dimension}"),
    };
    Ok(Some(format!(
        "expected {left} {sign} {expected} within {within} points, measured {actual}"
    )))
}

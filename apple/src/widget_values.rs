//! The values that the app saves for its placed widgets (LLP 1126.000 D8).
use crate::{CoreEngine, Session};
use exact_plan::{Plan, TypesId, Value};
use std::ffi::c_void;
use std::fmt::Write as _;

const ENTRIES: usize = 100;
const BYTES: usize = 256 * 1024;

/// The type and the value of a `derive`, `state` or `resource` of the root component.
fn named<'a>(engine: &'a CoreEngine, name: &str) -> Option<(TypesId, &'a Value)> {
    let plan = engine.plan();
    let derive = plan.derives.iter().filter(|row| row.owner.is_none());
    let slot = plan.slots.iter().filter(|row| row.owner.is_none());
    let types = derive.map(|row| (row.name, row.ty));
    let types = types.chain(slot.map(|row| (row.name, row.ty)));
    let mut types = types.chain(plan.resources.iter().map(|row| (row.name, row.ty)));
    let (_, ty) = types.find(|(row, _)| plan.str(*row) == name)?;
    let value = engine.derive_by_name(name);
    let value = value.or_else(|| engine.slot_by_name(name));
    Some((ty, value.or_else(|| engine.resource_by_name(name))?))
}

/// A line for each entry, in the order of their dates: the date and the props as saved text.
fn lines(plan: &Plan, ty: TypesId, value: &Value) -> Option<String> {
    let entry = plan.type_(plan.type_(ty).elem?);
    let mut fields = entry.fields.iter().map(|id| plan.field(id));
    let props = fields.position(|field| plan.str(field.name) == "props")?;
    let ty = plan.field(entry.fields.iter().nth(props)?).ty;
    let Value::List(rows) = value else {
        return None;
    };
    let mut entries = Vec::new();
    for row in rows.iter() {
        let Value::Record(values) = row else {
            return None;
        };
        let (Value::Number(date), props) = (&values[1 - props], &values[props]) else {
            return None;
        };
        let line = exact_plan_observe::save(plan, ty, props)?;
        entries.push((*date, line));
    }
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut text = String::new();
    for (date, line) in &entries {
        let _ = writeln!(text, "{date} {line}");
    }
    (entries.len() <= ENTRIES && text.len() <= BYTES).then_some(text)
}

/// Put the saved text of a value in `text`, which lives until the session's next output. `names`
/// holds the value and the resources that it reads, separated by NUL. Answers 0 while a resource
/// has no answer, and -1 for a value that is too large.
///
/// # Safety
/// The session is live and exclusive. `names` is readable for `len`; `text` and `size` are writable.
#[no_mangle]
pub unsafe extern "C" fn exact_session_widget_values(
    raw: *mut c_void,
    names: *const u8,
    len: usize,
    text: *mut *const u8,
    size: *mut usize,
) -> i32 {
    let session = &mut *raw.cast::<Session>();
    let (Ok(names), Ok(loaded)) = (crate::read(names, len), session.engine()) else {
        return 0;
    };
    let mut names = names.split('\0');
    let name = names.next().unwrap_or_default();
    let engine = &loaded.engine;
    let answered = names.all(|name| engine.resource_is_current(name));
    let Some((ty, value)) = answered.then(|| named(engine, name)).flatten() else {
        return 0;
    };
    let Some(lines) = lines(engine.plan(), ty, value) else {
        return -1;
    };
    let bytes = session.output(lines);
    (*text, *size) = (bytes.as_ptr(), bytes.len());
    1
}

#[cfg(test)]
#[path = "widget_values_tests.rs"]
mod tests;

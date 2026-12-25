//! Browser access to a development publication's held root values and app calls.
use crate::sanitize::escape_inline_script;
use crate::{app_data::esm::encode_arg, plan::Plan, resource::quote};
use std::{borrow::Cow, collections::BTreeMap};

/// `entry` is the page's record of the send, `{live}` for a read, `{imported:true}` for a call
/// that `app.ts` makes, or empty.
pub(crate) fn source_call<'a>(
    plan: &Plan,
    name: &str,
    args: &str,
    call: &'a str,
    entry: &str,
) -> Cow<'a, str> {
    if plan.facts.test_hooks {
        format!("$testCall({name},{args},()=>{call},{entry})").into()
    } else {
        call.into()
    }
}

/// A call of the operation `op` of the module `ext`.
pub(crate) fn operation_call(
    plan: &Plan,
    ext: &str,
    args: &str,
    call: String,
    entry: &str,
) -> String {
    if plan.facts.test_hooks {
        format!("$testOperation({ext},op,{args},()=>{call},{entry})")
    } else {
        call
    }
}

/// The source of each module operation. A page's request names the module and the
/// operation instead.
fn operations(plan: &Plan) -> String {
    let names: BTreeMap<_, _> = (plan.modules.iter())
        .map(|row| {
            let source = plan.sources[row.source.0 as usize].name;
            let operation = [plan.str(row.extension), plan.str(row.declared)].join(" ");
            (operation, plan.str(source))
        })
        .collect();
    let entries = names.iter().map(|(operation, source)| {
        escape_inline_script(&format!("{}:{}", quote(operation), quote(source)))
    });
    entries.collect::<Vec<_>>().join(",")
}

pub(crate) fn runtime(plan: &Plan, reached: &[u32], root_only: bool) -> Result<String, String> {
    let mut values = Vec::new();
    let mut expose = |name, ty, expr: String| -> Result<(), String> {
        let key = quote(plan.str(name));
        let value = encode_arg(plan, ty, "v", 0)?;
        let getter = if value == "v" {
            expr
        } else {
            format!("(v=>v==null?v:{value})({expr})")
        };
        values.push(format!("[{key}]:()=>{getter}"));
        Ok(())
    };
    for (i, id) in reached.iter().enumerate() {
        let s = &plan.slots[*id as usize];
        if s.owner.is_none() {
            expose(s.name, s.ty, format!("s{i}"))?;
        }
    }
    // A test read must never start a derive or alter its dependency cache.
    let derives = plan.facts.derive_functions.borrow();
    for (id, d) in plan.derives.iter().enumerate() {
        if d.owner.is_none() && !d.unsettled && derives.contains_key(&(id as u32)) {
            let key = if root_only {
                id.to_string()
            } else {
                format!("'{id}|'")
            };
            expose(d.name, d.ty, format!("deriveCache.get({key})?.value"))?;
        }
    }
    for (i, r) in plan.resources.iter().enumerate() {
        expose(r.name, r.ty, format!("resources[{i}]?.value"))?;
    }
    Ok(include_str!("test-hooks.js")
        .replace("/*operations*/", &operations(plan))
        .replace("/*values*/", &values.join(",")))
}

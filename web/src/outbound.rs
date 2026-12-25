//! `share`, and the script that hands a link, a text or a file to the browser.
use crate::plan::Plan;
use crate::routes::select_template;
use exact_plan::Opcode;

/// Whether an action can run `share` with `files=` on the web.
pub(crate) fn shares_files(plan: &Plan) -> bool {
    let mut shares = false;
    crate::active::visit(plan, crate::commands::command_roots(plan), |ops, _| {
        // For each value on the stack, whether it is an argument that the call leaves out.
        let join = |omitted: &mut Vec<bool>, other: Vec<bool>| {
            (omitted.len() == other.len()).then_some(())?;
            omitted.iter_mut().zip(other).for_each(|(a, b)| *a &= b);
            Some(())
        };
        crate::routes::forward(ops.iter().copied().map(Some), join, |omitted, op| {
            let (taken, left) = plan.stack_effect(op)?;
            let first = omitted.len().checked_sub(taken)?;
            if op.op == Opcode::Command
                && plan.str(exact_plan::StrId(op.args[0] as u32)) == "share"
                && omitted.get(first + 3) == Some(&false)
            {
                let at = ops.partition_point(|other| other.pc < op.pc);
                shares |= !exact_plan_analysis::page::skips_command(plan, ops, at, "web");
            }
            omitted.truncate(first);
            omitted.extend(left.then_some(op.op == Opcode::None));
            Some(())
        });
    });
    shares
}

pub(crate) fn share(plan: &Plan, args: &[String]) -> Result<String, String> {
    match args {
        // The Web Share API has no HTML. Its receivers get the text.
        [title, text, url, files] | [title, text, url, files, _] if files == "null" => Ok(format!(
            "browserCommands.push([outbound,['share',{title},{text},{url}]]);"
        )),
        [_, _, _, files, ..]
            if serde_json::from_str::<Vec<String>>(files)
                .is_ok_and(|files| files.iter().any(|file| file.starts_with('#'))) =>
        {
            Err(
                "The web cannot share a picture of an element. Share one only where the \
                 `canSharePictures` field of `exactPage()` is true. It is false on the web."
                    .into(),
            )
        }
        [title, text, url, files, ..] if plan.facts.modules.shares_files => Ok(format!(
            "browserCommands.push([outbound,['share',{title},{text},{url},{files}]]);"
        )),
        _ => Err(
            "Web share gets its files from the app. Add `\"modules\": [\"app-sources\"]` to \
                 app.json and export `shareFiles(paths)` from app.ts, which returns a `File` for \
                 each path."
                .into(),
        ),
    }
}

pub(crate) fn script(plan: &Plan) -> String {
    let modules = &plan.facts.modules;
    // The login choices stand inside the file choice, so they go first.
    let script = select_template(
        include_str!("outbound.js"),
        "login",
        modules.account_sources,
    );
    select_template(&script, "files", modules.shares_files)
}

#[cfg(test)]
#[path = "outbound_tests.rs"]
mod tests;

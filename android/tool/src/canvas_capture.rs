//! What `captureScreenshot` can save in an Android app (LLP 1020.002 D7).
use crate::hybrid_verify::app_config;
use exact_core_plan::{literal_text, vocab::NodeType, vocab::PropId};
use exact_grants::{Grant, GrantSet, PathPrefix};
use exact_plan::{EventKind, NodesRow, Plan, StrId};
use std::path::Path;

const COMMAND: &str = "command.captureScreenshot";

/// Why an app cannot save the picture, by the key that `exact check` points at in the source.
#[derive(Debug)]
pub struct CaptureRefusal {
    pub key: &'static str,
    pub message: String,
}

/// The folders where the app can save a canvas. Shared by the check and the APK. `None` for an
/// app that captures nothing.
pub fn canvas_capture(plan: &Plan, app: &Path) -> Result<Option<Vec<String>>, CaptureRefusal> {
    if !exact_core_plan::uses_canvas_capture(plan) {
        return Ok(None);
    }
    let refuse = |key, message: String| Err(CaptureRefusal { key, message });
    let nodes = |ty: NodeType| plan.nodes.iter().filter(move |n| n.node_type == ty as u8);
    let Some(calls) = literal_calls(plan, "captureScreenshot") else {
        return refuse(COMMAND, "Cannot read the arguments of `captureScreenshot` in this plan. Rebuild the app from source.".into());
    };
    let named = |node: &NodesRow| {
        let id = literal_text(plan, node, PropId::Id);
        id.is_some() && calls.iter().any(|[named, _]| *named == id)
    };
    if nodes(NodeType::Canvas).next().is_none() || nodes(NodeType::WebView).any(|n| named(&n)) {
        let message = "Android saves a picture of a `canvas`, not of an `iframe`. Give `captureScreenshot` the id of a `canvas`.";
        return refuse(COMMAND, message.into());
    }
    let hears = |node: &NodesRow| {
        let mut handlers = node.handlers.iter().map(|id| plan.handler(id));
        handlers.any(|h| h.event == EventKind::Capture)
    };
    if nodes(NodeType::Canvas).any(|n| n.surface.is_some() && (named(&n) || hears(&n))) {
        let message = "Android saves only the elements inside a `canvas`. Remove `surface` from the canvas that `captureScreenshot` names, and draw with `image`, `svg` and `text` inside it.";
        return refuse("handlers.event.capture", message.into());
    }
    let folders = match app_config(app).and_then(|config| folders(&config, "fs.write")) {
        Ok(folders) => folders,
        Err(message) => return refuse(COMMAND, message),
    };
    if folders.is_empty() {
        let message = "`captureScreenshot` needs a grant for the folder where it saves the picture. Add \"fs.write app:/tmp\" to `grants` in app.json.";
        return refuse(COMMAND, message.into());
    }
    let mut paths = calls.iter().filter_map(|[_, path]| *path);
    if let Some((path, grant)) = paths.find_map(|p| ungranted(p, &folders, "fs.write")) {
        let message = format!(
            "No grant in app.json lets `captureScreenshot` write {path}. Add {grant} to `grants`."
        );
        return refuse(COMMAND, message);
    }
    Ok(Some(staged(&folders)))
}

/// The folders as the host compares them with a path.
pub(crate) fn staged(folders: &[PathPrefix]) -> Vec<String> {
    let folders = folders.iter().map(|folder| folder.components().join("/"));
    folders.collect()
}

/// A path that no folder covers, with the quoted grant that covers it.
pub(crate) fn ungranted<'a>(
    path: &'a str,
    folders: &[PathPrefix],
    verb: &str,
) -> Option<(&'a str, serde_json::Value)> {
    if folders.iter().any(|folder| folder.covers(path)) {
        return None;
    }
    let folder = path.rsplit_once('/').map_or(path, |(folder, _)| folder);
    let folder = PathPrefix::new(folder).map_or(folder.into(), |f| f.to_string());
    Some((path, format!("{verb} {folder}").into()))
}

/// The folders of the app that its grants of `fs.read` or `fs.write` cover.
pub(crate) fn folders(config: &serde_json::Value, verb: &str) -> Result<Vec<PathPrefix>, String> {
    let grants = config["grants"].as_array().into_iter().flatten();
    let lines = grants
        .filter_map(|grant| grant.as_str())
        .filter(|grant| grant.starts_with(verb));
    let lines: Vec<_> = lines.collect();
    let set = GrantSet::parse(&lines.join("\n"))?;
    let folder = |grant: &Grant| {
        let (Grant::FsRead(path) | Grant::FsWrite(path)) = grant else {
            return None;
        };
        let (namespace, parts) = path.components().split_first()?;
        let app_root = parts
            .first()
            .is_none_or(|root| matches!(root.as_str(), "data" | "cache" | "tmp"));
        (namespace == "app:" && app_root).then(|| path.clone())
    };
    Ok(set.iter().filter_map(folder).collect())
}

/// The first two arguments of each call of a command, where the source writes them as literals.
///
/// Command statements start with an empty stack. The two bottom operands are these arguments,
/// even when a later one reads host geometry.
pub(crate) fn literal_calls<'a>(
    plan: &'a Plan,
    command: &str,
) -> Option<Vec<[Option<&'a str>; 2]>> {
    use exact_plan::{bytecode::instructions_of, Opcode as Op, Stdlib, TypesId};
    use std::collections::BTreeMap;

    #[derive(Clone, Copy, Default)]
    struct Stack<'a> {
        depth: usize,
        literals: [Option<&'a str>; 2],
    }

    impl Stack<'_> {
        fn join(&mut self, other: Self) {
            for (value, incoming) in self.literals.iter_mut().zip(other.literals) {
                if *value != incoming {
                    *value = None;
                }
            }
        }
    }

    let mut calls = Vec::new();
    for action in plan.actions.iter() {
        let mut stack = Stack::default();
        let mut jumps = BTreeMap::<usize, Stack>::new();
        let mut skip_to = 0;
        let mut falls_through = true;
        for step in instructions_of(plan.code_at(action.body)) {
            let step = step.ok()?;
            if step.pc < skip_to {
                continue;
            }
            if let Some(mut incoming) = jumps.remove(&step.pc) {
                if falls_through {
                    incoming.join(stack);
                }
                stack = incoming;
                falls_through = true;
            } else if !falls_through {
                continue;
            }
            let arg = step.args[0] as usize;
            let pop = match step.op {
                Op::Command | Op::CallActionProp | Op::Send | Op::Return => {
                    if step.op == Op::Command && plan.str(StrId(arg as u32)) == command {
                        calls.push(stack.literals);
                    }
                    stack = Stack::default();
                    continue;
                }
                Op::Jump | Op::JumpIfFalse | Op::JumpIfNone => {
                    if step.op == Op::JumpIfFalse {
                        stack.depth = stack.depth.checked_sub(1)?;
                    }
                    jumps
                        .entry(arg)
                        .and_modify(|saved| saved.join(stack))
                        .or_insert(stack);
                    falls_through = step.op != Op::Jump;
                    continue;
                }
                Op::BindLocal | Op::Pop | Op::StoreSlot | Op::SendKey => {
                    stack.depth = stack.depth.checked_sub(1)?;
                    continue;
                }
                Op::Map | Op::Filter => {
                    skip_to = arg;
                    1
                }
                Op::Call => Stdlib::from_wire(arg as u8)?.arity(),
                Op::CallFn => plan.functions.get(arg)?.arity as usize,
                Op::PendingKey => 1,
                Op::List => arg,
                Op::NativeProps => 2 * arg,
                Op::Record => plan.type_(TypesId(arg as u32)).fields.len as usize,
                op => match exact_core_eval::fixed_inputs(op) {
                    Some(n) => n,
                    None => continue,
                },
            };
            stack.depth = stack.depth.checked_sub(pop)?;
            if let Some(value) = stack.literals.get_mut(stack.depth) {
                *value = (step.op == Op::Str).then(|| plan.str(StrId(arg as u32)));
            }
            stack.depth += 1;
        }
    }
    Some(calls)
}

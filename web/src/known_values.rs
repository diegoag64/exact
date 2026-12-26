//! Work out what the known values in a published plan decide.
//!
//! A component's arguments and an `fn`'s body stand in the plan at each use. This pass puts the
//! value of each operation on known operands in its place, keeps only the taken side of a decided
//! condition, and reads through a derived value that is known or only names another one. It runs
//! before the page's derived values and bindings are numbered, so every later step sees its result.
use exact_core_eval::{lower, run_with_locals};
use exact_plan::asm::{Arg, Asm, Expansion};
use exact_plan::builder::PlanBuilder;
use exact_plan::bytecode::{instructions, page_derive, Instruction};
use exact_plan::{Code, Opcode, Operand, Plan, RegionKind, Stdlib, StrId, TypesId, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

/// The longest text to work out, in UTF-8 bytes. A longer one could stand at each of its readers.
const TEXT_MAX: usize = 256;
/// The longest chain of derived values to read through.
const CHAIN_MAX: usize = 64;

/// Whether [`settle`] leaves out a side of a condition or writes a value where an expression stood.
/// The caller then checks the plan as it is first, because a refusal can stand in what is left out
/// and some attributes admit only a literal.
pub(crate) fn decides(plan: &Plan) -> bool {
    let mut derives = Derives::default();
    let expression = |code| {
        Body::read(plan, plan.code(code), &[], &mut derives)
            .is_some_and(|body| !body.decided.is_empty() || body.changed && body.value.is_some())
    };
    decided(plan).next().is_some() || expressions(plan).into_iter().any(expression)
}

/// The plan with its known values worked out, and the notes of the calls that its code still holds.
pub(crate) fn settle(
    plan: Plan,
    notes: &contract_lower::Expansions,
) -> Result<(Plan, contract_lower::Expansions), String> {
    let codes = expressions(&plan);
    let mut derives = Derives::default();
    let mut b = PlanBuilder::from_plan(plan);
    let mut settled = HashMap::new();
    for code in codes {
        let bytes = b.plan().code(code).to_vec();
        let notes = notes.get(&bytes).map_or(&[][..], Vec::as_slice);
        let body = Body::read(b.plan(), &bytes, notes, &mut derives);
        if let Some(body) = body.filter(|body| body.changed) {
            let asm = body.assemble(notes, &mut |text| b.str(text));
            settled.insert(code, b.code(asm));
        }
    }
    let mut notes = notes.clone();
    notes.append(&mut b.expansions);
    let mut plan = b.finish().map_err(|error| error.to_string())?;
    plan.each_code_mut(&mut |code| *code = settled.get(code).copied().unwrap_or(*code));
    crate::app_data::rekey_pages(&mut plan)?;
    let regions = decided(&plan).collect();
    let mut b = PlanBuilder::from_plan(plan);
    let guards = crate::baked_arms::guards(&mut b, regions);
    let mut plan = b.finish().map_err(|error| error.to_string())?;
    for (region, subject) in guards {
        plan.regions[region].subject = subject;
    }
    compact(&mut plan);
    Ok((plan, notes))
}

/// Every expression of the plan once. The lowerer's records of an action's writes and commands name
/// places in its body, so those stay as they are.
fn expressions(plan: &Plan) -> Vec<Code> {
    let mut seen: BTreeSet<_> = plan.actions.iter().map(|a| place(a.body)).collect();
    let mut codes = Vec::new();
    plan.each_code(&mut |code| {
        if code.len != 0 && seen.insert(place(code)) {
            codes.push(code);
        }
    });
    codes
}

/// The conditions of the view that read as a literal.
fn decided(plan: &Plan) -> impl Iterator<Item = (usize, bool)> + '_ {
    let conditions = plan.regions.iter().enumerate();
    conditions
        .filter(|(_, region)| region.kind == RegionKind::When)
        .filter_map(|(id, region)| {
            let test = crate::plan::direct(plan, region.subject)?;
            (test.op == Opcode::Bool).then_some((id, test.args[0] != 0))
        })
}

fn place(code: Code) -> (u32, u32) {
    (code.offset, code.len)
}

/// Drop the replaced bodies. Later steps look for reads in all the code of a plan.
fn compact(plan: &mut Plan) {
    let old = std::mem::take(plan.code_mut());
    let mut bytes = Vec::new();
    let mut offsets = HashMap::new();
    plan.each_code_mut(&mut |code| {
        let body = &old[code.offset as usize..][..code.len as usize];
        code.offset = *offsets.entry(body).or_insert_with(|| {
            let offset = bytes.len() as u32;
            bytes.extend_from_slice(body);
            offset
        });
    });
    plan.replace_code(bytes);
}

/// What a read of a derived value comes to.
#[derive(Clone)]
enum Read {
    Value(Value),
    Derive(u32),
}

#[derive(Default)]
struct Derives {
    known: BTreeMap<u32, Read>,
    open: Vec<u32>,
}

impl Derives {
    fn read(&mut self, plan: &Plan, id: u32) -> Read {
        if let Some(read) = self.known.get(&id) {
            return read.clone();
        }
        if self.open.len() == CHAIN_MAX || self.open.contains(&id) {
            return Read::Derive(id);
        }
        self.open.push(id);
        let read = self.body(plan, id).unwrap_or(Read::Derive(id));
        self.open.pop();
        self.known.insert(id, read.clone());
        read
    }

    fn body(&mut self, plan: &Plan, id: u32) -> Option<Read> {
        let row = &plan.derives[id as usize];
        // A shared component's input holds a placeholder.
        if plan.component_prop(id).is_some() || paged(plan, id) {
            return None;
        }
        let body = Body::read(plan, plan.code(row.body), &[], self)?;
        if let Some(value) = body.value {
            return Some(Read::Value(value));
        }
        let mut items = body.items.iter().filter(|item| !matches!(item, Item::Gone));
        let (Some(Item::Op(op)), None) = (items.next(), items.next()) else {
            return None;
        };
        if op.op != Opcode::LoadDerive {
            return None;
        }
        // A settled value refuses before its readers run, and one worked out where it is read does not.
        let other = op.args[0] as u32;
        let source = &plan.derives[other as usize];
        (source.ty == row.ty && (row.unsettled || !source.unsettled) && !paged(plan, other))
            .then_some(Read::Derive(other))
    }
}

struct Context<'a> {
    plan: &'a Plan,
    derives: &'a mut Derives,
}

fn paged(plan: &Plan, id: u32) -> bool {
    !plan.resource_pages.is_empty() && page_derive(plan, id as usize).is_some()
}

/// One step of the body to write.
enum Item {
    Op(Instruction),
    Known(Value),
    Jump(Opcode, usize),
    Label(usize),
    Bind,
    Load(usize),
    Drop,
    /// A step that a later one made unnecessary.
    Gone,
}

/// A value on the stack: known, and the item that pushes it, or read when the page runs.
#[derive(Clone)]
enum Entry {
    Known(Value, usize),
    /// The first item of a value that is a plain read, which cannot refuse.
    Live(Option<usize>),
}

#[derive(Clone)]
struct Local {
    bound: usize,
    value: Option<Value>,
}

/// A local as the body binds it. One that nothing reads is left out.
struct Bound {
    outer: Option<usize>,
    loads: usize,
    /// The items of its value, when reading that cannot refuse.
    simple: Option<Range<usize>>,
    /// The items that bind and drop it.
    steps: Vec<usize>,
    gone: bool,
}

/// A call whose known arguments decide nothing in it. They stay arguments, so that the page can
/// print the body once for all its calls.
struct Shared {
    range: Range<usize>,
    params: Vec<usize>,
}

/// An expression as it is worked out: what to write for the instructions passed so far.
struct Body {
    ops: Vec<Instruction>,
    items: Vec<Item>,
    bounds: Vec<Bound>,
    labels: usize,
    stack: Vec<Entry>,
    locals: Vec<Local>,
    /// For each instruction, the first item written for it and after it, and whether the value on
    /// top of the stack is known there.
    places: Vec<(usize, bool)>,
    /// The locals in force where each noted call begins. `None` for a call in an excluded side.
    starts: BTreeMap<usize, Option<Vec<Local>>>,
    /// The conditions decided so far.
    decided: Vec<usize>,
    shared: Vec<Shared>,
    /// Where each argument of a shared call that has begun is known again.
    hidden: Vec<(usize, usize, Value)>,
    value: Option<Value>,
    changed: bool,
}

impl Body {
    /// `None` for code that is not one expression in the shape the lowerer writes.
    fn read(plan: &Plan, code: &[u8], notes: &[Expansion], derives: &mut Derives) -> Option<Self> {
        let cx = &mut Context { plan, derives };
        let body = Self::settle(cx, code, notes, Vec::new())?;
        let mut shared: Vec<_> = notes.iter().filter_map(|note| body.shares(note)).collect();
        if shared.is_empty() {
            return Some(body);
        }
        // Where two calls begin together, the outer one holds their arguments back until it ends.
        shared.sort_by_key(|call| std::cmp::Reverse(call.range.end));
        Self::settle(cx, code, notes, shared)
    }

    fn settle(
        cx: &mut Context<'_>,
        code: &[u8],
        notes: &[Expansion],
        shared: Vec<Shared>,
    ) -> Option<Self> {
        let ops: Vec<_> = instructions(code).collect::<Result<_, _>>().ok()?;
        let last = ops.len().checked_sub(1)?;
        (ops[last].op == Opcode::Return).then_some(())?;
        let mut body = Self {
            items: Vec::with_capacity(ops.len()),
            bounds: Vec::new(),
            labels: 0,
            stack: Vec::new(),
            locals: Vec::new(),
            places: vec![(0, true); ops.len()],
            starts: BTreeMap::new(),
            decided: Vec::new(),
            shared,
            hidden: Vec::new(),
            value: None,
            changed: false,
            ops,
        };
        for note in notes {
            let at = body.at(note.start.into())?;
            body.starts.insert(at, None);
        }
        body.run(cx, 0..last, 0)?;
        body.arrive(last);
        let top = body.stack.pop().filter(|_| body.stack.is_empty())?;
        body.locals.is_empty().then_some(())?;
        if let Entry::Known(value, _) = top {
            body.value = Some(value);
        }
        body.omit_unread();
        Some(body)
    }

    fn shares(&self, note: &Expansion) -> Option<Shared> {
        let range = self.at(note.start.into())?..self.at(note.end.into())?;
        let locals = self.starts[&range.start].as_ref()?;
        let params: Vec<_> = (note.params.iter())
            .filter(|param| param.0 == Opcode::LoadLocal)
            .map(|param| usize::from(param.1))
            .filter(|&id| locals.get(id).is_some_and(|local| local.value.is_some()))
            .collect();
        let decides = self.places[range.end].1 || self.decided.iter().any(|at| range.contains(at));
        (!decides && !params.is_empty()).then_some(Shared { range, params })
    }

    /// The instruction at an offset.
    fn at(&self, pc: u64) -> Option<usize> {
        self.ops.binary_search_by_key(&(pc as usize), |i| i.pc).ok()
    }

    fn arrive(&mut self, at: usize) {
        while let Some((_, id, value)) = self.hidden.pop_if(|(end, ..)| *end <= at) {
            self.locals[id].value = Some(value);
        }
        let known = matches!(self.stack.last(), Some(Entry::Known(..)));
        self.places[at] = (self.items.len(), known);
        if let Some(locals) = self.starts.get_mut(&at) {
            *locals = Some(self.locals.clone());
        }
        for call in self.shared.iter().filter(|call| call.range.start == at) {
            for &id in &call.params {
                if let Some(value) = self.locals[id].value.take() {
                    self.hidden.push((call.range.end, id, value));
                }
            }
        }
    }

    fn push(&mut self, item: Item) -> usize {
        self.items.push(item);
        self.items.len() - 1
    }

    fn know(&mut self, value: Value) {
        let item = self.push(Item::Known(value.clone()));
        self.stack.push(Entry::Known(value, item));
    }

    /// Take the known value on top of the stack out of the items too.
    fn take(&mut self) -> Option<Value> {
        let Some(Entry::Known(_, item)) = self.stack.last() else {
            return None;
        };
        self.items[*item] = Item::Gone;
        match self.stack.pop() {
            Some(Entry::Known(value, _)) => Some(value),
            _ => None,
        }
    }

    /// Settle `range`, whose instructions may take only what stands above `floor` on the stack.
    fn run(&mut self, cx: &mut Context<'_>, range: Range<usize>, floor: usize) -> Option<()> {
        let mut at = range.start;
        while at < range.end {
            self.arrive(at);
            let i = self.ops[at];
            at = match i.op {
                Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    self.choose(cx, at, range.end, floor)?
                }
                Opcode::Map | Opcode::Filter => self.each(cx, at, range.end, floor)?,
                _ => {
                    self.step(cx, i, floor)?;
                    at + 1
                }
            };
        }
        (at == range.end).then_some(())
    }

    fn choose(
        &mut self,
        cx: &mut Context<'_>,
        at: usize,
        limit: usize,
        floor: usize,
    ) -> Option<usize> {
        let i = self.ops[at];
        let other = self.at(i.args[0])?;
        let jump = other.checked_sub(1).filter(|&jump| jump > at)?;
        (self.ops[jump].op == Opcode::Jump).then_some(())?;
        let end = self.at(self.ops[jump].args[0])?;
        (other < end && end <= limit && self.stack.len() > floor).then_some(())?;
        // An option stays on the stack for the side that reads it.
        let base = self.stack.len() - 1;
        let taken = match (i.op, &self.stack[base]) {
            (Opcode::JumpIfFalse, Entry::Known(Value::Bool(test), _)) => Some(*test),
            (Opcode::JumpIfNone, Entry::Known(Value::Option(value), _)) => Some(value.is_some()),
            _ => None,
        };
        if let Some(taken) = taken {
            self.changed = true;
            self.decided.push(at);
            if i.op == Opcode::JumpIfFalse {
                self.take();
            }
            let side = if taken { at + 1..jump } else { other..end };
            self.run(cx, side.clone(), base)?;
            // A call can end with its side.
            self.arrive(side.end);
            return (self.stack.len() == base + 1).then_some(end);
        }
        if i.op == Opcode::JumpIfFalse {
            self.stack.pop();
        }
        let (otherwise, done) = (self.labels, self.labels + 1);
        self.labels += 2;
        self.push(Item::Jump(i.op, otherwise));
        let saved = (self.stack.clone(), self.locals.clone());
        self.run(cx, at + 1..jump, base)?;
        self.arrive(jump);
        self.push(Item::Jump(Opcode::Jump, done));
        self.push(Item::Label(otherwise));
        let (stack, locals) = (
            std::mem::replace(&mut self.stack, saved.0),
            self.locals.len(),
        );
        self.locals = saved.1;
        self.run(cx, other..end, base)?;
        self.push(Item::Label(done));
        let level = [stack.len(), self.stack.len()] == [base + 1; 2] && locals == self.locals.len();
        level.then_some(())?;
        self.stack[base] = Entry::Live(None);
        Some(end)
    }

    fn each(
        &mut self,
        cx: &mut Context<'_>,
        at: usize,
        limit: usize,
        floor: usize,
    ) -> Option<usize> {
        let i = self.ops[at];
        let end = self.at(i.args[0]).filter(|&end| end <= limit)?;
        self.pop(floor)?;
        let label = self.labels;
        self.labels += 1;
        self.push(Item::Jump(i.op, label));
        // The item and its index.
        let (base, locals) = (self.stack.len(), self.locals.len());
        self.bind(None, None);
        self.bind(None, None);
        self.run(cx, at + 1..end, base)?;
        self.push(Item::Label(label));
        let level = [self.stack.len(), self.locals.len()] == [base + 1, locals + 2];
        level.then_some(())?;
        self.locals.truncate(locals);
        self.stack[base] = Entry::Live(None);
        Some(end)
    }

    fn bind(&mut self, simple: Option<Range<usize>>, value: Option<Value>) {
        let outer = self.locals.last().map(|local| local.bound);
        let bound = self.bounds.len();
        self.locals.push(Local { bound, value });
        self.bounds.push(Bound {
            outer,
            loads: 0,
            simple,
            steps: Vec::new(),
            gone: false,
        });
    }

    fn pop(&mut self, floor: usize) -> Option<Entry> {
        (self.stack.len() > floor).then(|| self.stack.pop())?
    }

    fn step(&mut self, cx: &mut Context<'_>, i: Instruction, floor: usize) -> Option<()> {
        use Opcode::{
            BindLocal, Bool, DropLocal, Field, LoadBound, LoadDerive, LoadIndex, LoadItem,
            LoadLocal, LoadParam, LoadSlot, Number, Pop, Str,
        };
        let id = i.args[0];
        let live = |start| Entry::Live(Some(start));
        match i.op {
            Number => self.know(Value::Number(i.number)),
            Bool => self.know(Value::Bool(id != 0)),
            Str => self.know(Value::str(cx.plan.str(StrId(id as u32)))),
            Opcode::None => self.know(Value::Option(None)),
            LoadDerive => match cx.derives.read(cx.plan, id as u32) {
                Read::Value(value) => {
                    self.changed = true;
                    self.know(value);
                }
                Read::Derive(source) => {
                    self.changed |= u64::from(source) != id;
                    self.push(Item::Op(Instruction {
                        args: [source.into(), 0, 0],
                        ..i
                    }));
                    self.stack.push(Entry::Live(None));
                }
            },
            BindLocal => {
                let (simple, value) = match self.pop(floor)? {
                    Entry::Known(value, item) => (Some(item..item + 1), Some(value)),
                    Entry::Live(start) => (start.map(|start| start..self.items.len()), None),
                };
                let item = self.push(Item::Bind);
                self.bind(simple, value);
                self.bounds.last_mut()?.steps.push(item);
            }
            LoadLocal => {
                let Local { bound, value } = self.locals.get(id as usize)?.clone();
                if let Some(value) = value {
                    self.changed = true;
                    self.know(value);
                } else {
                    self.bounds[bound].loads += 1;
                    let item = self.push(Item::Load(bound));
                    self.stack.push(live(item));
                }
            }
            DropLocal => {
                let item = self.push(Item::Drop);
                let bound = self.locals.pop()?.bound;
                self.bounds[bound].steps.push(item);
                if let Some(Entry::Live(start)) = self.stack.last_mut() {
                    *start = None;
                }
            }
            Pop => {
                (self.stack.len() > floor).then_some(())?;
                if self.take().is_none() {
                    self.stack.pop();
                    self.push(Item::Op(i));
                }
            }
            LoadSlot | LoadItem | LoadIndex | LoadBound | LoadParam => {
                let item = self.push(Item::Op(i));
                self.stack.push(live(item));
            }
            Field => {
                let Entry::Live(start) = self.pop(floor)? else {
                    return None;
                };
                self.push(Item::Op(i));
                self.stack.push(Entry::Live(start));
            }
            op => {
                let taken = operands(cx.plan, op, id)?;
                let from = self.stack.len().checked_sub(taken)?;
                (from >= floor).then_some(())?;
                let value = self.stack[from..]
                    .iter()
                    .map(|entry| match entry {
                        Entry::Known(value, _) => Some(value.clone()),
                        Entry::Live(_) => None,
                    })
                    .collect::<Option<Vec<_>>>()
                    .and_then(|args| value(cx.plan, i, &args));
                if let Some(value) = value {
                    self.changed = true;
                    for _ in 0..taken {
                        self.take();
                    }
                    self.know(value);
                } else {
                    self.stack.truncate(from);
                    self.push(Item::Op(i));
                    self.stack.push(Entry::Live(None));
                }
            }
        }
        Some(())
    }

    /// Leave out each local that no side taken reads. A local's value can read an earlier one.
    fn omit_unread(&mut self) {
        for id in (0..self.bounds.len()).rev() {
            let bound = &mut self.bounds[id];
            let Some(items) = bound.simple.clone().filter(|_| bound.loads == 0) else {
                continue;
            };
            bound.gone = true;
            for item in items.chain(std::mem::take(&mut bound.steps)) {
                if let Item::Load(read) = std::mem::replace(&mut self.items[item], Item::Gone) {
                    self.bounds[read].loads -= 1;
                }
            }
        }
    }

    /// The place of a local among those in force where it is read.
    fn index(&self, bound: usize) -> u16 {
        let outer = |&id: &usize| self.bounds[id].outer;
        std::iter::successors(outer(&bound), outer)
            .filter(|&id| !self.bounds[id].gone)
            .count() as u16
    }

    fn assemble(&self, notes: &[Expansion], intern: &mut dyn FnMut(&str) -> StrId) -> Asm {
        let mut asm = Asm::new();
        let labels: Vec<_> = (0..self.labels).map(|_| asm.label()).collect();
        let mut offsets = Vec::with_capacity(self.items.len() + 1);
        for item in &self.items {
            offsets.push(asm.position());
            match item {
                Item::Op(i) => {
                    asm.op(i.op, &arguments(i));
                }
                Item::Known(value) => literal(&mut asm, value, intern),
                Item::Jump(op, label) => {
                    let label = labels[*label];
                    match op {
                        Opcode::Jump => asm.jump(label),
                        Opcode::JumpIfFalse => asm.jump_if_false(label),
                        Opcode::JumpIfNone => asm.jump_if_none(label),
                        _ => asm.each_item(*op, label),
                    };
                }
                Item::Label(label) => {
                    asm.place(labels[*label]);
                }
                Item::Bind => {
                    asm.bind_local();
                }
                Item::Load(bound) => {
                    asm.load_local(self.index(*bound));
                }
                Item::Drop => {
                    asm.drop_local();
                }
                Item::Gone => {}
            }
        }
        offsets.push(asm.position());
        asm.expansions = notes
            .iter()
            .filter_map(|note| self.note(note, &offsets))
            .collect();
        asm
    }

    /// Where a call's body now stands. A call that came to a known value has none.
    fn note(&self, note: &Expansion, offsets: &[u32]) -> Option<Expansion> {
        let (start, end) = (self.at(note.start.into())?, self.at(note.end.into())?);
        let ((from, _), (to, known)) = (self.places[start], self.places[end]);
        let locals = self.starts.get(&start)?.as_ref()?;
        let kept =
            |local: &Local| (!self.bounds[local.bound].gone).then(|| self.index(local.bound));
        let (from, to) = (*offsets.get(from)?, *offsets.get(to)?);
        (!known && from < to).then(|| Expansion {
            start: from,
            end: to,
            locals: locals.iter().filter_map(kept).count() as u16,
            params: (note.params.iter())
                .filter_map(|&(op, id, kind)| match op {
                    Opcode::LoadLocal => Some((op, kept(locals.get(usize::from(id))?)?, kind)),
                    _ => Some((op, id, kind)),
                })
                .collect(),
            result: note.result,
        })
    }
}

/// How many operands an operation takes to leave one value. `None` for a statement.
fn operands(plan: &Plan, op: Opcode, first: u64) -> Option<usize> {
    let count = first as usize;
    if let Some(count) = crate::expr::primitive_arity(op) {
        return Some(count);
    }
    Some(match op {
        Opcode::Unit
        | Opcode::PendingMutation
        | Opcode::FailedMutation
        | Opcode::FailureMutation => 0,
        op if exact_core_eval::reads_resource(op) => 0,
        Opcode::Some | Opcode::Unwrap | Opcode::PendingKey => 1,
        Opcode::List => count,
        Opcode::NativeProps => 2 * count,
        Opcode::Record => plan.type_(TypesId(first as u32)).fields.len as usize,
        Opcode::Call => Stdlib::from_wire(first as u8)?.arity(),
        Opcode::CallFn => plan.functions[count].arity.into(),
        _ => return None,
    })
}

/// What an operation makes of known operands, by the evaluator that every host runs. One that
/// refuses them stays, so that it still refuses where the page reads it.
fn value(plan: &Plan, i: Instruction, args: &[Value]) -> Option<Value> {
    crate::bindings::keeps(i.op, i.args[0]).then_some(())?;
    let mut asm = Asm::new();
    for local in 0..args.len() {
        asm.load_local(local as u16);
    }
    asm.op(i.op, &arguments(&i));
    let steps = lower(&asm.finish()).ok()?;
    let mut scope = crate::bindings::ConstantScope::default();
    let value = run_with_locals(&steps, plan, &mut scope, args).ok()?;
    writable(&value).then_some(value)
}

fn writable(value: &Value) -> bool {
    match value {
        Value::Bool(_) => true,
        Value::Number(n) => n.is_finite(),
        Value::Option(inner) => inner.as_deref().is_none_or(writable),
        other => other.as_str().is_some_and(|text| text.len() <= TEXT_MAX),
    }
}

fn literal(asm: &mut Asm, value: &Value, intern: &mut dyn FnMut(&str) -> StrId) {
    match value {
        Value::Bool(b) => asm.bool(*b),
        Value::Number(n) => asm.number(*n),
        Value::Option(None) => asm.simple(Opcode::None),
        Value::Option(Some(inner)) => {
            literal(asm, inner, intern);
            asm.simple(Opcode::Some)
        }
        text => asm.str(intern(text.as_str().expect("a known text"))),
    };
}

fn arguments(i: &Instruction) -> Vec<Arg> {
    let operand = |(operand, &arg): (&Operand, &u64)| match operand {
        Operand::U8 => Arg::U8(arg as u8),
        Operand::U16 => Arg::U16(arg as u16),
        Operand::U32 => Arg::U32(arg as u32),
        Operand::F64 => Arg::F64(i.number),
        Operand::Str => Arg::Str(StrId(arg as u32)),
        Operand::Enum(_) => Arg::Enum(arg as u8),
        Operand::Idx(_) => Arg::Idx(arg as u32),
    };
    i.op.operands().iter().zip(&i.args).map(operand).collect()
}

#[cfg(test)]
#[path = "known_values_tests.rs"]
mod tests;

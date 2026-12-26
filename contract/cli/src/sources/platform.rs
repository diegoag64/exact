//! `use … by platform`: the target's own sibling of the named file is loaded in its
//! place, and answers to the declarations of the named file (LLP 1091).

use super::helpers::declarations;
use super::{described, name_error, use_error, Loader};
use crate::resolve::{resolve_reading_in, Origin, Refusal, ResolveInputs, Resolved, Unreadable};
use crate::{CompileError, RelatedLocation, MODULE_TARGETS};
use contract_syntax::ast::vnext::{RefinementKind, RefinementTarget};
use contract_syntax::scope::Kind;
use contract_syntax::{Component, File, Node, Span, TypeExpr, UseDecl, UseName};
use std::path::Path;

/// The file a `use` line loads.
pub(super) struct Selected {
    pub(super) resolved: Resolved,
    /// The specifier that names it from the importing file.
    pub(super) specifier: String,
    /// The file the line names, when the target's sibling replaces it.
    pub(super) interface: Option<Resolved>,
}

impl Loader<'_, '_> {
    fn resolve_line(
        &mut self,
        spec: &str,
        dir: &Path,
        from: &Origin,
        unreadable: &mut Option<Unreadable>,
    ) -> Result<Resolved, Refusal> {
        resolve_reading_in(
            ResolveInputs {
                policy: self.cx.policy.as_mut(),
                contract_overlays: Some(&self.cx.contract_overlays),
            },
            spec,
            dir,
            from,
            self.app_root,
            &mut self.sources.consulted,
            self.declaration_files.boundary.is_some(),
            unreadable,
        )
    }

    /// Resolve the file `u` names, then its sibling for this target. Only a
    /// sibling that does not exist leaves the named file selected.
    pub(super) fn select(
        &mut self,
        u: &UseDecl,
        dir: &Path,
        from: &Origin,
    ) -> Result<Selected, Vec<CompileError>> {
        let mut unreadable = None;
        let refuse = |loader: &Self, (id, message): Refusal, unreadable| {
            let error = use_error(id, format!("{}: {message}", described(u)), u);
            loader.reference_error(error, from, unreadable)
        };
        let named = match self.resolve_line(&u.path, dir, from, &mut unreadable) {
            Ok(resolved) => resolved,
            Err(refusal) => return Err(refuse(self, refusal, unreadable)),
        };
        let target = self.cx.page_target.as_deref();
        let sibling = target
            .filter(|target| u.by_platform && MODULE_TARGETS.contains(target))
            .zip(u.path.strip_suffix(".contract"))
            .map(|(target, stem)| format!("{stem}.{target}.contract"));
        let Some(sibling) = sibling else {
            return Ok(Selected {
                resolved: named,
                specifier: u.path.clone(),
                interface: None,
            });
        };
        match self.resolve_line(&sibling, dir, from, &mut unreadable) {
            Ok(resolved) => Ok(Selected {
                resolved,
                specifier: sibling,
                interface: Some(named),
            }),
            Err(("contract-use-unreadable", _))
                if crate::cx::missing_file_key(&dir.join(&sibling)).is_some() =>
            {
                Ok(Selected {
                    resolved: named,
                    specifier: u.path.clone(),
                    interface: None,
                })
            }
            Err(refusal) => Err(refuse(self, refusal, unreadable)),
        }
    }

    /// Refuse a `by platform` line of unit `index` whose selected unit `used` a
    /// caller of the named file could not use alike. The named file's own `use`
    /// lines are not loaded.
    pub(super) fn check_selected(
        &mut self,
        u: &UseDecl,
        index: usize,
        used: usize,
        interface: Option<Resolved>,
    ) -> Result<(), Vec<CompileError>> {
        let Some(interface) = interface else {
            return Ok(());
        };
        // A file that did not parse whole already has its refusals.
        if !self.refused.errors.is_empty() {
            return Ok(());
        }
        let expected = &self.parse_interface(u, &interface)?;
        let actual = &self.units[used].file;
        let shown = self.shown(used);
        let mut errors = Vec::new();
        for name in &u.names {
            let of = |file: &File| file.components.iter().position(|c| c.name == name.name);
            let of_name = |d: &(Kind, &str)| d.1 == name.name;
            let mut wanted = declarations(expected).filter(of_name).peekable();
            if wanted.peek().is_none() {
                errors.push(name_error(
                    "contract-use-interface",
                    format!(
                        "`by platform` needs `{}` to declare every name of the line, and it declares no `{}`: declare it there, or `use` it from the file that does",
                        u.path, name.name
                    ),
                    name.span,
                ));
                continue;
            }
            let caller = &self.units[index].file;
            let called = |prop: Option<&str>| call_site(caller, UseName::local(name), prop);
            let mut refuse = |message: String, at: Option<Span>, declared: Span| {
                let at = at.unwrap_or(name.span);
                let mut error = name_error("contract-use-interface", message, at);
                error.related = Box::new([RelatedLocation {
                    span: declared,
                    file: None,
                    note: format!("the `{}` this target selects", name.name),
                }]);
                errors.push(error);
            };
            for (kind, _) in wanted.filter(|(kind, _)| *kind != Kind::Component) {
                let want = signature(expected, kind, &name.name);
                if !declarations(actual).any(|d| d == (kind, &name.name)) {
                    // A signature starts with the word that declares it.
                    let what = want.as_ref().and_then(|(text, _)| text.split(' ').next());
                    let message = format!(
                        "`{shown}` declares no {} `{}`, which `{}` does: declare it in both files",
                        what.unwrap_or(kind.what()),
                        name.name,
                        u.path
                    );
                    refuse(message, None, Span::at(1, 1, 1, used as u32));
                    continue;
                }
                let have = signature(actual, kind, &name.name);
                if let (Some((want, _)), Some((have, at))) = (want, have) {
                    if want != have {
                        let message = format!(
                            "`{shown}` declares `{have}`, and `{}` declares `{want}`: both need the same parameters, result, fields or values",
                            u.path
                        );
                        refuse(message, None, at);
                    }
                }
            }
            let Some(want) = of(expected) else { continue };
            let Some(have) = of(actual) else {
                let message = format!(
                    "`{shown}` declares no component `{}`, which `{}` does: declare it with the same props and slot",
                    name.name, u.path
                );
                refuse(message, called(None), Span::at(1, 1, 1, used as u32));
                continue;
            };
            let have = (actual, &actual.components[have]);
            for (message, prop, declared) in
                differences((expected, &expected.components[want]), have)
            {
                let message = format!(
                    "`{}` in `{shown}` {message}: match the props, callbacks and slot that `{}` declares",
                    name.name, u.path
                );
                refuse(message, called(prop.as_deref()), declared);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn parse_interface(
        &mut self,
        u: &UseDecl,
        interface: &Resolved,
    ) -> Result<File, Vec<CompileError>> {
        let refuse = |id: &str, message: String| {
            vec![use_error(id, format!("{}: {message}", described(u)), u)]
        };
        let text = match self.cx.held_contract_text(&interface.key) {
            Some(text) => text,
            None => interface
                .read_in(self.cx.policy.as_mut(), self.app_root)
                .map_err(|error| refuse("contract-use-unreadable", error.to_string()))?,
        };
        // Its text is an input of this program: a link's target is watched too.
        self.sources.consulted.push(interface.key.clone());
        let parsed = match self
            .cx
            .try_parse_cached(&mut self.file_load, &interface.key, &text, 0)
        {
            Some(parsed) => parsed.map(|(file, _)| file),
            None => contract_syntax::parse_source_partial_raw(&text, 0),
        };
        parsed.map_err(|partial| {
            let first = partial.errors.first().map_or_else(String::new, |e| {
                format!(" at {}:{}: {}", e.span.line, e.span.col, e.message)
            });
            refuse(
                "contract-use-interface",
                format!("the file does not parse{first}"),
            )
        })
    }
}

/// What callers of the style, `fn`, type or `data` that `file` declares as `name`
/// rely on, as written, and where it is declared.
fn signature(file: &File, kind: Kind, name: &str) -> Option<(String, Span)> {
    let vnext = file.names.vnext();
    let bound = |target: RefinementTarget| {
        let mut all = vnext.iter().flat_map(|v| &v.refinements);
        match all.find(|r| r.target == target).map(|r| &r.kind) {
            Some(RefinementKind::Range { min, max }) => format!(" where {min}..{max}"),
            Some(RefinementKind::NonEmpty) => " where !isEmpty".to_owned(),
            None => String::new(),
        }
    };
    let row = |name: &str, ty: Option<&TypeExpr>| match ty {
        Some(ty) => format!("{name}: {ty}"),
        None => name.to_owned(),
    };
    let list = |rows: Vec<String>, by: &str| rows.join(by);
    if kind == Kind::Style {
        let style = file.styles.iter().find(|s| s.name == name)?;
        let of = match &*style.params {
            [] => String::new(),
            of => {
                let rows = of.iter().map(|p| row(&p.name, p.ty.as_ref()));
                format!("({})", list(rows.collect(), ", "))
            }
        };
        return Some((format!("style {name}{of}"), style.span));
    }
    if kind != Kind::Call {
        return None;
    }
    if let Some(f) = file.fns.iter().find(|f| f.name == name) {
        let func = || name.to_owned();
        let params = f.params.iter().map(|p| {
            let param = p.name.clone();
            let bound = bound(RefinementTarget::FnParam {
                func: func(),
                param,
            });
            row(&p.name, p.ty.as_ref()) + &bound
        });
        let params = list(params.collect(), ", ");
        let bound = bound(RefinementTarget::FnRet { func: func() });
        return Some((format!("fn {name}({params}) -> {}{bound}", f.ret), f.span));
    }
    if let Some(s) = file.shapes.iter().find(|s| s.name == name) {
        // A caller can leave out a field that has a default. The default itself can differ.
        let fields = s.fields.iter().map(|f| {
            let of = (name.to_owned(), f.name.clone());
            let default = vnext.is_some_and(|v| v.field_defaults.contains_key(&of));
            let (shape, field) = of;
            let bound = bound(RefinementTarget::ShapeField { shape, field });
            row(&f.name, Some(&f.ty)) + &bound + if default { " = …" } else { "" }
        });
        let fields = list(fields.collect(), ", ");
        return Some((format!("type {name} = {{ {fields} }}"), s.span));
    }
    if let Some(e) = file.enums.iter().find(|e| e.name == name) {
        let of = e.variants.iter().map(|v| match &*v.fields {
            [] => v.name.clone(),
            of => {
                let rows = of.iter().map(|f| row(&f.name, Some(&f.ty)));
                format!("{}({})", v.name, list(rows.collect(), ", "))
            }
        });
        return Some((
            format!("enum {name} = {}", list(of.collect(), " | ")),
            e.span,
        ));
    }
    if let Some(d) = file.data_decls().iter().find(|d| d.name == name) {
        let bound = bound(RefinementTarget::Data { name: name.into() });
        return Some((format!("data {name}: {}{bound}", d.ty), d.span));
    }
    let of = vnext?.enum_vocabs.get(name)?;
    let values = of.values.iter().map(|v| format!("{v:?}"));
    Some((
        format!("enum {name} = {}", list(values.collect(), " | ")),
        of.span,
    ))
}

/// Where `file` first gives `component` the argument `prop`, or uses it at all.
fn call_site(file: &File, component: &str, prop: Option<&str>) -> Option<Span> {
    let uses = || {
        let nodes = file.components.iter().flat_map(|c| Node::walk(&c.view));
        nodes.filter_map(|node| match node {
            Node::Use {
                name, args, span, ..
            } if name == component => Some((args, *span)),
            _ => None,
        })
    };
    let given = |name: &str| {
        uses().find_map(|(args, _)| args.iter().find(|a| a.name == name).map(|a| a.span))
    };
    prop.and_then(given)
        .or_else(|| uses().next().map(|(_, span)| span))
}

/// How `have` refuses a use that `want` admits: what differs, the prop it
/// concerns and where `have` declares it.
fn differences(
    (wanted, want): (&File, &Component),
    (having, have): (&File, &Component),
) -> Vec<(String, Option<String>, Span)> {
    let mut found = Vec::new();
    let ty = |p: &contract_syntax::Param| p.ty.as_ref().map(ToString::to_string);
    let optional =
        |file: &File, c: &Component, prop: &str| file.prop_default(&c.name, prop).is_some();
    for prop in &want.props {
        let name = &prop.name;
        let message = match have.props.iter().find(|p| p.name == *name) {
            None => Some((format!("has no prop `{name}`"), have.span)),
            Some(p) if ty(p) != ty(prop) => {
                let ty = ty(p).unwrap_or_default();
                Some((format!("declares `{name}` as `{ty}`"), p.span))
            }
            Some(p) if optional(wanted, want, name) && !optional(having, have, name) => {
                Some((format!("gives `{name}` no default"), p.span))
            }
            Some(_) => None,
        };
        found.extend(message.map(|(message, span)| (message, Some(name.clone()), span)));
    }
    for prop in &have.props {
        if !want.props.iter().any(|p| p.name == prop.name) && !optional(having, have, &prop.name) {
            found.push((format!("needs `{}`", prop.name), None, prop.span));
        }
    }
    let pair = |c: &Component| {
        let pair = c.binding.as_ref()?;
        Some((
            c.props[pair.value].name.clone(),
            c.props[pair.edit].name.clone(),
        ))
    };
    if want.binding.is_some() && pair(want) != pair(have) {
        found.push(("declares another `bind` pair".into(), None, have.span));
    }
    if want.unnamed_slot && !have.unnamed_slot {
        found.push(("takes no such slot".into(), None, have.span));
    }
    let slots = having.named_slots(&have.name);
    for slot in wanted.named_slots(&want.name) {
        if !slots.iter().any(|s| s.name == slot.name) {
            found.push((format!("has no slot `@{}`", slot.name), None, have.span));
        }
    }
    for slot in slots.iter().filter(|s| s.required) {
        let mut shared = wanted.named_slots(&want.name).iter();
        if !shared.any(|s| s.name == slot.name && s.required) {
            found.push((format!("needs `@{}`", slot.name), None, have.span));
        }
    }
    for exposed in &want.exposes {
        if !have.exposes.iter().any(|e| e.name == exposed.name) {
            let message = format!("does not give its slot `{}`", exposed.name);
            found.push((message, None, have.span));
        }
    }
    found
}

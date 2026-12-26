//! What a test without a host cannot run or measure, named where the app writes it.
use super::*;
use exact_core::style_ir::{Align, StyleValue};
use exact_core_plan::{AdmissionSite, BindingKey, Links};
use exact_schema::StyleId;

/// A construct that the test ignores and that can move boxes.
#[derive(Debug)]
pub(super) struct Unlaid {
    /// The declarations that set it. Empty when admission names none.
    nodes: BTreeSet<u32>,
    text: String,
}

fn style(key: &str) -> Option<StyleId> {
    let key = key.strip_prefix("value.").unwrap_or(key);
    StyleId::from_name(key.strip_prefix("style.")?)
}

/// The construct as the app writes it.
fn written(key: &str) -> String {
    let name = key.strip_prefix("value.").unwrap_or(key);
    let kinds = [
        ("style.", ""),
        ("prop.", ""),
        ("command.", ""),
        ("stdlib.", ""),
        ("handlers.event.", " event"),
    ];
    let Some((name, kind)) = kinds
        .iter()
        .find_map(|(prefix, kind)| Some((name.strip_prefix(prefix)?, kind)))
    else {
        return format!("`{key}`");
    };
    match style(key) {
        Some(_) => format!("`{}`", name.trim_start_matches('_').replace('_', "-")),
        None => format!("`{name}`{kind}"),
    }
}

impl DevState {
    /// The text, then each file and line.
    fn with_places(&self, mut text: String, at: impl Iterator<Item = (String, usize)>) -> String {
        let places: BTreeSet<_> = at
            .map(|(file, line)| (self.display_file(Path::new(&file)), line))
            .collect();
        for (i, (file, line)) in places.iter().enumerate() {
            text += if i == 0 { " (" } else { ", " };
            text += &format!("{file}:{line}");
        }
        if !places.is_empty() {
            text.push(')');
        }
        text
    }
}

/// `hidden`, `scroll` and `auto`. The content of a `clip` box still sets its least size.
const SCROLLERS: [u16; 3] = [1, 2, 3];

/// `align-self: baseline`.
const SELF_BASELINE: u16 = 8;

/// Styles that can make the size of a box depend on what is in it or beside it.
const RESIZES: [StyleId; 9] = [
    StyleId::PositionType,
    StyleId::MinWidth,
    StyleId::MinHeight,
    StyleId::MaxWidth,
    StyleId::MaxHeight,
    StyleId::FlexGrow,
    StyleId::FlexShrink,
    StyleId::FlexBasis,
    StyleId::AlignSelf,
];

impl Compiled {
    /// Each construct that `links` do not support, with the declarations that use it.
    fn unsupported(&self, links: Links, host: &str) -> Vec<(String, BTreeSet<u32>, String)> {
        let mut sites = BTreeMap::<String, BTreeSet<AdmissionSite>>::new();
        let missing = links
            .admit_with_sites(&self.plan, |site, key| {
                sites.entry(key.into()).or_default().insert(site);
            })
            .unwrap_or_default()
            .missing;
        let named = missing.into_keys().flat_map(|key| {
            // The key of a computed style does not name the style, so its bindings do.
            let mut styles = BTreeMap::<String, BTreeSet<AdmissionSite>>::new();
            for site in sites.remove(&key).unwrap_or_default() {
                let name = self.computed_style(&key, site).unwrap_or(key.clone());
                styles.entry(name).or_default().insert(site);
            }
            if styles.is_empty() {
                styles.insert(key.clone(), BTreeSet::new());
            }
            styles
                .into_iter()
                .map(move |(name, sites)| (key.clone(), name, sites))
        });
        let named = named.map(|(key, name, sites)| {
            let mut ranges = self.map.admission_ranges(&self.plan, &sites);
            if ranges.is_empty() {
                ranges = self.map.admission_key_ranges(&self.plan, host, &key);
            }
            let places = ranges.into_iter().map(|at| (at.file, at.line));
            let text = self.dev.with_places(written(&name), places);
            let nodes = self.declarations(&key, &sites);
            (key, nodes, text)
        });
        named.collect()
    }

    fn computed_style(&self, key: &str, site: AdmissionSite) -> Option<String> {
        let (AdmissionSite::Binding(id) | AdmissionSite::NodeBinding(_, id)) = site else {
            return None;
        };
        let row = self.plan.binding(id);
        let mut styles = StyleId::ALL
            .into_iter()
            .filter(|style| row.is_style(*style));
        key.ends_with("style-binding.computed")
            .then(|| styles.next())?
            .map(|style| format!("style.{}", style.name()))
    }

    fn declarations(&self, key: &str, sites: &BTreeSet<AdmissionSite>) -> BTreeSet<u32> {
        let style = style(key);
        let uses = |(index, node): (usize, exact_plan::NodesRow)| {
            let id = exact_plan::NodesId(index as u32);
            let used = sites.contains(&AdmissionSite::Node(id))
                || node.bindings.iter().any(|b| {
                    sites.contains(&AdmissionSite::Binding(b))
                        || sites.contains(&AdmissionSite::NodeBinding(id, b))
                        || style.is_some_and(|style| self.plan.binding(b).is_style(style))
                });
            used.then_some(id.0)
        };
        self.plan
            .nodes
            .iter()
            .enumerate()
            .filter_map(uses)
            .collect()
    }

    /// What can move a box and has no effect in a test that `links` alone would refuse.
    pub(super) fn unlaid(&self, links: Links, host: &str) -> Rc<[Unlaid]> {
        self.unsupported(links, host)
            .into_iter()
            .filter(|(key, ..)| exact_core_plan::authored::places_boxes(key))
            .map(|(_, nodes, text)| Unlaid { nodes, text })
            .collect()
    }

    /// Both models refused the app. Say why for each, because an author can satisfy either.
    pub(super) fn refusal(&self, models: [(&str, Links, String); 2]) -> String {
        let mut admitted = true;
        let [web, ios] = models.map(|(host, links, reason)| {
            let named = self.unsupported(links, host);
            if named.is_empty() {
                return reason;
            }
            admitted = false;
            let texts = Vec::from_iter(named.into_iter().map(|(.., text)| text));
            format!("A test cannot run {}.", texts.join(", "))
        });
        // A launch that fails after admission fails for the app's own reason.
        if admitted && web == ios {
            return web;
        }
        format!("The app cannot run without a host.\nWith the web's rules: {web}\nWith iOS's rules: {ios}\nTest it in a browser with `exact test web`.")
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Why an authored test cannot measure `node`, when a construct that it ignores, or a
    /// style with a value that it cannot read, can move the box.
    pub fn unmeasured(&self, node: u32) -> Option<String> {
        let dev = self.inspect.dev.as_ref().filter(|dev| dev.authored)?;
        let session = self.session.as_ref()?;
        let (core, reader) = (session.core(), session.reader());
        let measured = reader.resolve(node)?;
        let mut above = BTreeSet::new();
        reader.ancestor(measured, |slot| {
            above.insert(slot);
            false
        });
        // A box whose size its content cannot change keeps the effect inside.
        let bounds = |slot: SlotId| {
            let fixed = core.computed_style(slot).is_some_and(|style| {
                let sides = [style.width, style.height];
                sides
                    .iter()
                    .all(|side| matches!(side, StyleValue::Length(_)))
                    && style.overflow.iter().all(|axis| SCROLLERS.contains(axis))
            });
            fixed
                && self.view.sites.site(core, slot).is_some_and(|(_, site)| {
                    let node = self.plan().nodes.get(site.declaration as usize);
                    node.is_some_and(|node| {
                        let mut styles = node.bindings.iter().map(|b| self.plan().binding(b));
                        !styles.any(|b| RESIZES.iter().any(|&style| b.is_style(style)))
                    })
                })
                // The text inside a box can set the baseline that places what is beside it.
                && reader
                    .ancestor(slot, |slot| {
                        core.computed_style(slot).is_some_and(|style| {
                            style.align == Align::Baseline || style.align_self == SELF_BASELINE
                        })
                    })
                    .is_none()
        };
        let reaches = |id: SlotId| {
            let parent = reader.get(id).and_then(|row| row.layout?.parent);
            let edge = parent.and_then(|parent| reader.ancestor(parent, bounds));
            edge.is_none_or(|edge| edge != measured && above.contains(&edge))
        };
        let rows = reader.preorder(&self.view.sites.roots).flatten();
        let mounted: Vec<_> = rows
            .filter_map(|(row, _)| {
                let (_, site) = self.view.sites.site(core, row.id)?;
                Some((row.id, site.declaration))
            })
            .collect();
        let found = dev.unlaid.iter().find(|unlaid| {
            unlaid.nodes.is_empty()
                || mounted
                    .iter()
                    .any(|(id, declared)| unlaid.nodes.contains(declared) && reaches(*id))
        });
        if let Some(found) = found {
            return Some(format!(
                "{} can change this layout, and only a host applies it",
                found.text
            ));
        }
        let (style, declared) = mounted.iter().find_map(|&(id, declared)| {
            let row = reader.get(id)?;
            let style = exact_core_plan::authored::unread(&row).find(|s| s.affects_layout())?;
            reaches(id).then_some((style, declared))
        })?;
        let node = exact_plan::NodesId(declared);
        let bindings = self.plan().nodes.get(declared as usize)?.bindings;
        let sites = bindings
            .iter()
            .filter(|&b| self.plan().binding(b).is_style(style))
            .map(|b| AdmissionSite::NodeBinding(node, b))
            .collect();
        let map = dev.map.as_ref()?;
        let ranges = map.admission_ranges(self.plan(), &sites).into_iter();
        let places = ranges.map(|at| (at.file, at.line));
        let text = dev.with_places(written(&format!("style.{}", style.name())), places);
        Some(format!(
            "{text} can change this layout, and the core cannot read its value"
        ))
    }
}

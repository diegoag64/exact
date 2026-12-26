use super::*;
use exact_core_plan::{BindingKey, Links};
use exact_plan::BindingsId;
use exact_schema::StyleId;

/// The key of every style that a state changes. It does not name the style.
const CHANGED: &str = "style-binding.computed";

impl Compiled {
    /// Name the styles that stop a hostless test, where they are first written. Other refusals
    /// keep `reason`.
    pub(super) fn unlaid_styles(&self, links: Links, reason: String) -> String {
        let mut computed = BTreeSet::new();
        let missing = links
            .admit_with_binding_sites(&self.plan, |id, key| {
                computed.extend((key == CHANGED).then_some(id));
            })
            .unwrap_or_default()
            .missing;
        if !missing.contains_key(CHANGED) {
            computed.clear();
        }
        let place = |binding: &dyn Fn(BindingsId) -> bool| {
            let node = self.plan.nodes.iter().position(|n| {
                (n.bindings.start..n.bindings.start + n.bindings.len)
                    .any(|id| binding(BindingsId(id)))
            })?;
            let at = self.dev.locations.table.get(0, node as u64)?;
            Some(format!("{}:{}", at.path, at.position[0]))
        };
        let changed = computed.into_iter().filter_map(|id| {
            let row = self.plan.binding(id);
            let style = StyleId::ALL
                .into_iter()
                .find(|style| row.is_style(*style))?;
            Some((style, place(&|other| other == id)?))
        });
        let styles: BTreeSet<String> = missing
            .keys()
            .filter_map(|key| {
                let name = key
                    .strip_prefix("value.")
                    .unwrap_or(key)
                    .strip_prefix("style.")?;
                let style = StyleId::from_name(name)?;
                Some((style, place(&|id| self.plan.binding(id).is_style(style))?))
            })
            .chain(changed)
            .map(|(style, at)| format!("`{}` ({at})", style.name().replace('_', "-")))
            .collect();
        if styles.is_empty() {
            return reason;
        }
        let styles = Vec::from_iter(styles).join(", ");
        format!("The app cannot run without a host, because only a host applies these styles: {styles}. Test it in a browser with `exact test web`.")
    }
}

//! A sideways `scroll` that opens at its trailing edge: `scroll-start="end"`.

use crate::{
    control_emission::pick,
    plan::Plan,
    projection::{props::direct, Page},
};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::NodesRow;

pub(crate) const ATTRIBUTE: &str = "data-exact-scroll-start";
/// A page can keep the elements of an embedded module that it has ended.
const ENDED: &str = "routeEmbedAc.signal.addEventListener('abort',()=>{sizes.disconnect();boxes.disconnect();},{once:true});";

pub(crate) const SCRIPT: BoxScript = BoxScript {
    attribute: ATTRIBUTE,
    source: include_str!("scroll-start.js"),
    holds: opens_at_end,
    added:
        "const boxes=new MutationObserver(find);boxes.observe(root,{childList:true,subtree:true});",
};

/// The window of a virtualized list reads the word itself.
pub(crate) fn opens_at_end(plan: &Plan, site: usize, node: &NodesRow) -> bool {
    node.node_type == NodeType::ScrollView as u8
        && direct(plan, site, PropId::ScrollStart) == Some("end")
}

/// A script for the boxes with an attribute, on the pages that have or can come to have one.
/// Its source finds the boxes under `/*root*/null` in a function `find`.
pub(crate) struct BoxScript {
    pub attribute: &'static str,
    pub source: &'static str,
    pub holds: fn(&Plan, usize, &NodesRow) -> bool,
    /// Watches as `boxes` for the boxes and content that a session adds.
    pub added: &'static str,
}

impl BoxScript {
    pub(crate) fn selected(&self, plan: &Plan) -> bool {
        plan.view_nodes()
            .any(|(site, node)| (self.holds)(plan, site, &node))
    }

    fn script(&self, root: &str, live: bool, more: &str) -> String {
        let source = self
            .source
            .replace("/*root*/null", root)
            .replace("/*added*/", &(pick(live, self.added).to_owned() + more));
        crate::events::compact_script(&source)
    }

    pub(crate) fn embedded(&self) -> String {
        self.script("r", true, ENDED)
    }

    /// Runs before the browser shows the document. An embedded module installs the script itself.
    pub(crate) fn publish(&self, plan: &Plan, page: &mut Page, census: &crate::census::Census) {
        let live = !page.activation.is_empty();
        let shared = plan.facts.tx_split || census.shared_region_url;
        let later = || {
            plan.view_nodes().any(|(site, node)| {
                (self.holds)(plan, site, &node)
                    && (shared || crate::regions::emitted_node(plan, &node))
            })
        };
        if census.embed.is_some() || !page.html.contains(self.attribute) && !(live && later()) {
            return;
        }
        let root = crate::embed_build::script_root(census.fragment.as_deref());
        // The session adopts the page's boxes by their places, so it may not find a script there.
        let leave = pick(live && !page.adopts, "document.currentScript?.remove();");
        page.run_fixed(&(self.script(&root, live, "") + leave));
    }
}

#[cfg(test)]
mod tests;

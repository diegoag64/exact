//! Link the screen readers selected by each Apple product (LLP 1172.008.001).

use super::core_product::Selected;
use std::fmt::Write;
use std::path::PathBuf;

/// A UIKit observer can follow a session without reading a wake record.
pub fn visibility_sources() -> [PathBuf; 2] {
    let dir = crate::root().join("apple/wakelock");
    [
        dir.join("WindowVisibility.swift"),
        dir.join("SceneVisibility.swift"),
    ]
}

impl Selected {
    pub(super) fn link_screen_requests(
        &self,
        prefix: &str,
        header: &mut String,
        registry: &mut String,
        sources: &mut Vec<PathBuf>,
    ) -> Result<(), String> {
        return_if!(!self.config.wakelock && !self.config.uikit.orientationlock => Ok(()));
        reject_if!(prefix == "exact_worker_" =>
            "Screen requests need a main-thread UIKit session. Set apple.workerEngine to false in app.json.");
        if self.config.wakelock {
            register(prefix, header, registry);
            let dir = crate::root().join("apple/wakelock");
            sources.extend(visibility_sources());
            sources.push(dir.join("WakeCombiner.swift"));
            sources.push(dir.join("Wakelock.swift"));
        }
        if self.config.uikit.orientationlock {
            writeln!(
                header,
                "typedef struct {{ uint8_t manifest, platform, natural, observed; }} ExactOrientationSample;\n\
                 typedef struct {{ uint64_t incarnation, revision; uint8_t mask; }} ExactOrientationRecord;\n\
                 bool {prefix}orientationlock(void *, ExactOrientationSample, ExactOrientationRecord *);"
            ).unwrap();
            writeln!(registry, "let observeOrientation = {prefix}orientationlock").unwrap();
            let dir = crate::root().join("apple/orientationlock");
            sources.push(dir.join("OrientationPolicy.swift"));
            sources.push(dir.join("OrientationLock.swift"));
        }
        let mut hook = |name: &str, wake: &str, lock: &str| {
            writeln!(registry, "@MainActor func {name}(_ view: SessionView) {{").unwrap();
            if self.config.wakelock {
                writeln!(registry, "  {wake}(view)").unwrap();
            }
            if self.config.uikit.orientationlock {
                writeln!(registry, "  {lock}(view)").unwrap();
            }
            registry.push_str("}\n");
        };
        hook(
            "updateScreenWindow",
            "updateWakelockWindow",
            "syncOrientationLock",
        );
        hook("syncScreenRequests", "syncWakelock", "syncOrientationLock");
        hook(
            "closeScreenRequests",
            "closeWakelock",
            "closeOrientationLock",
        );
        Ok(())
    }
}

/// Both Apple hosts read the same committed record, including from an AppKit worker.
pub fn register(prefix: &str, header: &mut String, registry: &mut String) {
    header.push_str(
        "typedef struct { uint64_t incarnation; uint64_t revision; bool held; } ExactWakeRecord;\n",
    );
    writeln!(header, "bool {prefix}wakelock(void *, ExactWakeRecord *);").unwrap();
    writeln!(registry, "let readWakelock = {prefix}wakelock").unwrap();
}

#[cfg(test)]
#[path = "wakelock_tests.rs"]
mod tests;

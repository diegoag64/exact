use crate::{
    shared::{Handle, Pool},
    slot::SLOT_LIMIT,
    CoreFault,
};
#[cfg(debug_assertions)]
use alloc::rc::Rc;
#[cfg(debug_assertions)]
use core::cell::Cell;

const WORDS: usize = 64;
const PAGE_SLOTS: u32 = (WORDS * 64) as u32;
const SET_PAGES: usize = (SLOT_LIMIT / PAGE_SLOTS) as usize;
const _: () = assert!(SLOT_LIMIT % PAGE_SLOTS == 0);

#[derive(Clone)]
struct Page {
    words: [u64; WORDS],
    count: u16,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            words: [0; WORDS],
            count: 0,
        }
    }
}

/// The nodes that a set names.
#[derive(Clone, Copy)]
pub(super) enum Members {
    /// A node with a parent.
    Directed,
    /// A node that [`Properties::navigates`](super::Properties::navigates) accepts.
    Pane,
    /// A node with an `id`, which a command can name.
    Named,
}

#[derive(Clone, Default)]
struct Dir([[Option<Handle<Page>>; SET_PAGES]; 3]);

fn place(slot: u32) -> (usize, usize) {
    ((slot / PAGE_SLOTS) as usize, (slot % PAGE_SLOTS) as usize)
}

/// Persistent paged bitmaps of slots, one for each kind of [`Members`], backed by fallible
/// [`Pool`]s. They share one directory, so that a scene without panes and names holds
/// nothing for them. Cloning retains only the directory handle (zero heap allocations).
#[derive(Clone, Default)]
pub(super) struct NodeSets {
    pages: Pool<Page>,
    dir: Pool<Dir>,
    #[cfg(debug_assertions)]
    row_reads: Rc<Cell<u64>>,
    root: Option<Handle<Dir>>,
}

impl NodeSets {
    pub(super) fn give_back(&self) {
        self.pages.give_back();
        self.dir.give_back();
    }

    #[cfg(debug_assertions)]
    pub(super) fn row_reads(&self) -> u64 {
        self.row_reads.get()
    }

    #[cfg(debug_assertions)]
    pub(super) fn reclaims(&self) -> u64 {
        self.pages.reclaims() + self.dir.reclaims()
    }

    #[inline]
    pub(super) fn contains(&self, set: Members, slot: u32) -> bool {
        let Some(root) = &self.root else {
            return false;
        };
        let (p, bit) = place(slot);
        let found = root.read(|d| {
            let page = d.0[set as usize].get(p).and_then(Option::as_ref);
            page.is_some_and(|page| {
                page.read(|pg| (pg.words[bit / 64] & (1u64 << (bit % 64))) != 0)
            })
        });
        #[cfg(debug_assertions)]
        if found {
            self.row_reads.set(self.row_reads.get().saturating_add(1));
        }
        found
    }

    /// The caller checked that membership changes.
    pub(super) fn set(&mut self, set: Members, slot: u32, present: bool) -> Result<(), CoreFault> {
        if slot >= SLOT_LIMIT {
            return Err(CoreFault::OutOfBounds);
        }
        let (p, bit) = place(slot);
        let set = set as usize;
        let w = bit / 64;
        let mask = 1u64 << (bit % 64);
        // Borrow through the directory. Retaining its handle would make even a
        // private page look shared for the duration of the edit.
        let next_page = {
            let dir = self.root.as_ref().map(Handle::get);
            let page = dir.as_ref().and_then(|d| d.0[set][p].as_ref());
            debug_assert_ne!(
                page.is_some_and(|h| h.read(|pg| pg.words[w] & mask != 0)),
                present
            );
            let update = |pg: &mut Page| {
                if present {
                    pg.words[w] |= mask;
                    pg.count += 1;
                } else {
                    pg.words[w] &= !mask;
                    pg.count -= 1;
                }
            };
            match page {
                Some(h) if !present && h.read(|pg| pg.count == 1) => None,
                Some(h) if self.root.as_ref().is_some_and(Handle::sole) && h.sole() => {
                    h.write(update);
                    return Ok(());
                }
                _ => {
                    let mut next = page.map(|h| h.read(Clone::clone)).unwrap_or_default();
                    update(&mut next);
                    Some(self.pages.put(next)?)
                }
            }
        };
        match &self.root {
            Some(root) if root.sole() => {
                root.write(|d| d.0[set][p] = next_page);
            }
            Some(root) => {
                let mut copy = root.read(Clone::clone);
                copy.0[set][p] = next_page;
                self.root = Some(self.dir.put(copy)?);
            }
            None => {
                let mut dir = Dir::default();
                dir.0[set][p] = next_page;
                self.root = Some(self.dir.put(dir)?);
            }
        }
        Ok(())
    }

    /// Visit each slot of one set in order.
    pub(super) fn for_each(&self, set: Members, mut visit: impl FnMut(u32)) {
        let Some(root) = &self.root else {
            return;
        };
        root.read(|d| {
            let pages = &d.0[set as usize];
            for (start, page) in (0u32..).step_by(PAGE_SLOTS as usize).zip(pages) {
                let Some(page) = page else {
                    continue;
                };
                page.read(|pg| {
                    for (base, &word) in (start..).step_by(64).zip(&pg.words) {
                        let mut rest = word;
                        while rest != 0 {
                            visit(base + rest.trailing_zeros());
                            rest &= rest - 1;
                        }
                    }
                });
            }
        });
    }

    /// The number of directed slots before `slot`.
    pub(super) fn rank(&self, slot: u32) -> u32 {
        let Some(root) = &self.root else {
            return 0;
        };
        let (p, bit) = place(slot);
        root.read(|d| {
            let pages = &d.0[Members::Directed as usize];
            let mut total = 0u32;
            for page in pages.iter().take(p).flatten() {
                total += page.read(|pg| u32::from(pg.count));
            }
            if let Some(Some(page)) = pages.get(p) {
                total += page.read(|pg| {
                    let w = bit / 64;
                    let mut n = 0u32;
                    for &word in &pg.words[..w] {
                        n += word.count_ones();
                    }
                    let b = bit % 64;
                    if b != 0 {
                        n += (pg.words[w] & ((1u64 << b) - 1)).count_ones();
                    }
                    n
                });
            }
            total
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_change_to_a_shared_page_copies_it() {
        use Members::{Directed, Named, Pane};
        let mut set = NodeSets::default();
        for slot in [0, 63, 64, 4095, 4096, SLOT_LIMIT - 1] {
            set.set(Directed, slot, true).unwrap();
        }
        assert_eq!(set.pages.allocated_slots(), 3);
        let held = set.clone();
        set.set(Directed, 63, false).unwrap();
        set.set(Directed, 128, true).unwrap();
        set.set(Directed, 4095, false).unwrap();
        assert_eq!(set.pages.allocated_slots(), 4);
        assert_eq!(set.rank(4096), 3);
        assert_eq!(held.rank(4096), 4);
        assert_eq!(set.rank(SLOT_LIMIT), 5);
        assert!(held.contains(Directed, 63) && !set.contains(Directed, 63));
        assert!(!held.contains(Directed, 128) && set.contains(Directed, 128));
        // A change to one set leaves the others as they are.
        set.set(Pane, 0, true).unwrap();
        set.set(Named, SLOT_LIMIT - 1, true).unwrap();
        assert_eq!(set.rank(SLOT_LIMIT), 5);
        let slots = |of| {
            let mut slots = alloc::vec::Vec::new();
            set.for_each(of, |slot| slots.push(slot));
            slots
        };
        assert_eq!(slots(Directed), [0, 64, 128, 4096, SLOT_LIMIT - 1]);
        assert_eq!(slots(Pane), [0]);
        assert_eq!(slots(Named), [SLOT_LIMIT - 1]);
    }
}

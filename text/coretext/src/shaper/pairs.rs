//! Core Text's own glyphs and advances for Latin text, kept by pairs of
//! characters (LLP 1186.008).
//!
//! `certify::follow` proves which pairs decide a glyph alone, and which of
//! them kern. Core Text shapes one line of what a text is the first to need,
//! and later texts are read from what that line taught.
use super::*;
use crate::certify::follow::{character, slot, Rules, ALPHABET};
use std::rc::Rc;

/// Faces, sizes and languages that one session keeps tables for.
const MAX_TABLES: usize = 16;
/// The space's place in the alphabet.
const SPACE: u8 = 0;

/// One character that Core Text has shown.
struct Row {
    glyph: u32,
    /// Its advance at the end of a text.
    end: f32,
    /// Its advance by the character that follows; NaN until Core Text has
    /// shown the pair. A pair that neither kerns nor is refused holds `end`.
    before: [f32; ALPHABET],
}

struct Table {
    rules: Rc<Rules>,
    rows: [Option<Box<Row>>; ALPHABET],
    /// Characters whose ink starts at or right of their origin. Core Text
    /// widens a line that begins with another.
    starts: u128,
    /// The characters whose ink has been measured.
    measured: u128,
}

/// Whether a text may be cut before `next`: at a space, and after any
/// character that is no letter or digit. A cut inside a word is never called
/// safe, which spares measuring the ink of most characters.
fn leads(behind: Option<u8>, next: u8) -> bool {
    next == SPACE || !behind.is_some_and(|slot| character(slot.into()).is_ascii_alphanumeric())
}

struct Entry {
    font: FontId,
    lang: Lang,
    /// `None` for a face that has no table.
    table: Option<Box<Table>>,
}

#[derive(Default)]
pub(super) struct PairTables {
    entries: Vec<Entry>,
    /// The text being shaped, as places in the alphabet.
    text: Vec<u8>,
}

impl PairTables {
    fn entry(&self, font: FontId, lang: Lang) -> Option<usize> {
        let mut entries = self.entries.iter();
        entries.position(|e| e.font == font && e.lang == lang)
    }

    /// Starts a table; without `rules`, Core Text shapes everything in `font`.
    pub(super) fn insert(&mut self, font: FontId, lang: Lang, rules: Option<Rc<Rules>>) -> usize {
        if self.entries.len() == MAX_TABLES {
            self.entries.remove(0);
        }
        let table = rules.map(|rules| {
            Box::new(Table {
                rules,
                rows: [const { None }; ALPHABET],
                starts: 0,
                measured: 0,
            })
        });
        self.entries.push(Entry { font, lang, table });
        self.entries.len() - 1
    }
}

impl Table {
    /// The run of `text`, or `None` where the table lacks part of it.
    fn read(&self, text: &[u8], font: FontId, start: usize) -> Option<ShapedRun> {
        let mut glyphs = Vec::with_capacity(text.len());
        let mut cuts = Vec::with_capacity(text.len());
        let (mut cluster, mut cut, mut any_safe) = (start as u32, true, false);
        let mut behind = None;
        for (i, &slot) in text.iter().enumerate() {
            let lead = leads(behind.replace(slot), slot);
            let slot = usize::from(slot);
            let row = self.rows[slot].as_ref()?;
            if lead && self.measured >> slot & 1 == 0 {
                return None;
            }
            cuts.push(cut);
            let advance = match text.get(i + 1) {
                None => row.end,
                Some(&next) => {
                    // No rule joins the two sides here. They are shaped alike
                    // apart unless the pair kerns or the second side leads.
                    cut = !leads(behind, next)
                        || (self.rules.kerned(slot) | !self.starts) >> next & 1 != 0;
                    any_safe |= !cut;
                    row.before[usize::from(next)]
                }
            };
            if advance.is_nan() {
                return None;
            }
            glyphs.push(Glyph {
                id: row.glyph,
                advance,
                x_offset: 0.,
                y_offset: 0.,
                cluster,
            });
            cluster += character(slot).len_utf8() as u32;
        }
        let cuts = any_safe.then_some(cuts);
        Some(ShapedRun {
            glyphs: glyphs.into(),
            font,
            unsafe_to_break: cuts.clone(),
            unsafe_to_concat: cuts,
        })
    }

    /// A line that shows all that `text` needs and the table lacks. `None`
    /// if `text`, or a join the line would need, holds a refused pair.
    fn lesson(&self, text: &[u8]) -> Option<Vec<u8>> {
        let mut line = Lesson {
            table: self,
            // Core Text widens a line that begins with ink left of its origin.
            line: vec![SPACE],
            shown: 0,
            pairs: [0; ALPHABET],
        };
        for pair in text.windows(2) {
            let (first, next) = (usize::from(pair[0]), usize::from(pair[1]));
            if self.rules.refused(first) >> next & 1 != 0 {
                return None;
            }
            let kerned = self.rules.kerned(first) >> next & 1 != 0;
            let known = match &self.rows[first] {
                Some(row) => !row.before[next].is_nan(),
                None => !kerned && line.shown >> first & 1 != 0,
            };
            if known || line.pairs[first] >> next & 1 != 0 {
                continue;
            }
            if line.line.last() != Some(&pair[0]) {
                line.push(pair[0])?;
            }
            line.push(pair[1])?;
        }
        // A character's plain advance shows before one it does not kern with.
        for &slot in text {
            let at = usize::from(slot);
            if self.rows[at].is_none() && line.shown >> at & 1 == 0 {
                if line.ends() != Some(slot) {
                    line.push(slot)?;
                }
                let other = (!(self.rules.kerned(at) | self.rules.refused(at))).trailing_zeros();
                line.push(
                    u8::try_from(other)
                        .ok()
                        .filter(|&o| usize::from(o) < ALPHABET)?,
                )?;
            }
        }
        let last = line.ends()?;
        (!self.rules.refuses_alone(last.into())).then_some(line.line)
    }

    /// Keeps what Core Text made of `line` in `font`. `false` if it is not one
    /// plain glyph for each character, or contradicts the rules or the table.
    fn learn(&mut self, line: &[u8], glyphs: &[Glyph]) -> bool {
        // Core Text can round an advance either way by where it stands.
        let near = |a: f32, b: f32| (a - b).abs() <= 1. / 1024.;
        let mut byte = 0;
        if line.len() != glyphs.len() {
            return false;
        }
        for (&slot, glyph) in line.iter().zip(glyphs) {
            let plain = glyph.cluster == byte
                && (glyph.x_offset, glyph.y_offset) == (0., 0.)
                && glyph.advance.is_finite();
            if !plain {
                return false;
            }
            byte += character(slot.into()).len_utf8() as u32;
        }
        // Plain advances first, because a row starts from one.
        for kerned in [false, true] {
            for (i, (&slot, glyph)) in line.iter().zip(glyphs).enumerate() {
                let slot = usize::from(slot);
                let next = line.get(i + 1).map(|&next| usize::from(next));
                let rules = &self.rules;
                if next.is_some_and(|next| rules.kerned(slot) >> next & 1 != 0) != kerned {
                    continue;
                }
                let row = match &mut self.rows[slot] {
                    Some(row) => row,
                    // The line did not show it plainly; the text goes to Core Text.
                    None if kerned => continue,
                    empty => {
                        let unknown = rules.kerned(slot) | rules.refused(slot);
                        empty.insert(Box::new(Row {
                            glyph: glyph.id,
                            end: glyph.advance,
                            before: std::array::from_fn(|next| match unknown >> next & 1 {
                                0 => glyph.advance,
                                _ => f32::NAN,
                            }),
                        }))
                    }
                };
                let advance = next.map_or(&mut row.end, |next| &mut row.before[next]);
                if advance.is_nan() {
                    *advance = glyph.advance;
                }
                if row.glyph != glyph.id || !near(*advance, glyph.advance) {
                    return false;
                }
            }
        }
        true
    }

    /// Measures the ink of the characters that `text` can begin a line with.
    fn measure(&mut self, text: &[u8], font: &CtFont) {
        let mut behind = None;
        let leads = text
            .iter()
            .filter(|&&slot| leads(behind.replace(slot), slot));
        let new = leads.fold(0, |mask, &slot| mask | 1u128 << slot) & !self.measured;
        let rows = self.rows.iter().enumerate();
        let (slots, glyphs): (Vec<usize>, Vec<CGGlyph>) = rows
            .filter(|(slot, _)| new >> slot & 1 != 0)
            .filter_map(|(slot, row)| Some((slot, row.as_ref()?.glyph as CGGlyph)))
            .unzip();
        for (slot, rect) in slots.into_iter().zip(font.bounding_rects(&glyphs)) {
            self.starts |= u128::from(rect.origin.x >= -1e-3) << slot;
            self.measured |= 1 << slot;
        }
    }
}

/// A line being written for Core Text.
struct Lesson<'a> {
    table: &'a Table,
    line: Vec<u8>,
    /// Characters that the line shows before a follower they do not kern with.
    shown: u128,
    /// The pairs that the line shows, by first character.
    pairs: [u128; ALPHABET],
}

impl Lesson<'_> {
    fn ends(&self) -> Option<u8> {
        self.line.last().copied()
    }
    /// Adds `next`, after a space where it may not follow what is there.
    fn push(&mut self, next: u8) -> Option<()> {
        let rules = &self.table.rules;
        if let Some(last) = self.ends() {
            if rules.refused(last.into()) >> next & 1 != 0 {
                if last == SPACE || next == SPACE {
                    return None;
                }
                self.push(SPACE)?;
                return self.push(next);
            }
            let last = usize::from(last);
            self.pairs[last] |= 1 << next;
            self.shown |= u128::from(rules.kerned(last) >> next & 1 == 0) << last;
        }
        self.line.push(next);
        Some(())
    }
}

impl CoreTextShaper {
    /// Shapes an isolated left-to-right text of the alphabet from its
    /// table, first teaching the table what it lacks.
    pub(super) fn try_shape_pairs(&mut self, req: &ShapeRequest<'_>) -> Option<ShapedRun> {
        if req.level.0 != 0 || req.features != FeatureSetId(0) {
            return None;
        }
        let bytes = req.paragraph[req.target.clone()].as_bytes();
        let mut text = std::mem::take(&mut self.pairs.text);
        text.clear();
        let mut at = 0;
        while let Some((slot, len)) = bytes.get(at).and_then(|_| slot(bytes, at)) {
            text.push(slot as u8);
            at += len;
        }
        let shaped = (at == bytes.len())
            .then(|| self.shape_slots(&text, req))
            .flatten();
        if text.capacity() <= SCRATCH_HIGH_WATER {
            self.pairs.text = text;
        }
        shaped
    }

    fn shape_slots(&mut self, text: &[u8], req: &ShapeRequest<'_>) -> Option<ShapedRun> {
        let entry = match self.pairs.entry(req.font, req.lang) {
            Some(entry) => entry,
            None => {
                let rules = self.fonts.rules(req.font);
                self.pairs.insert(req.font, req.lang, rules)
            }
        };
        let table = self.pairs.entries[entry].table.as_deref()?;
        let first = *text.first()?;
        let mut shaped = table.read(text, req.font, req.target.start);
        if shaped.is_none() {
            let line = table.lesson(text)?;
            // A line of only its first space has nothing to show.
            let glyphs = (line.len() > 1).then(|| self.ask(&line, req.font, req.lang));
            let table = self.pairs.entries[entry].table.as_deref_mut()?;
            if glyphs.is_some_and(|glyphs| !glyphs.is_some_and(|g| table.learn(&line, &g))) {
                // The reading of the face is wrong, for its every size and language.
                let refuted = table.rules.clone();
                for entry in &mut self.pairs.entries {
                    let rests = |table: &Box<Table>| Rc::ptr_eq(&table.rules, &refuted);
                    entry.table = entry.table.take().filter(|table| !rests(table));
                }
                self.fonts.refute_rules(req.font);
                return None;
            }
            table.measure(text, self.fonts.font(req.font));
            shaped = table.read(text, req.font, req.target.start);
        }
        let table = self.pairs.entries[entry].table.as_deref()?;
        shaped.filter(|_| table.starts >> first & 1 != 0)
    }

    /// Core Text's glyphs for `line`, or `None` unless it is one
    /// left-to-right run in `font` as wide as its advances.
    fn ask(&mut self, line: &[u8], font: FontId, lang: Lang) -> Option<Vec<Glyph>> {
        let text: String = line.iter().map(|&slot| character(slot.into())).collect();
        self.scratch.utf16.fill(&text);
        let units = CfString::new(&self.scratch.utf16.units);
        let string = CfAttributedString::new(&units, self.fonts.attributes(font, lang));
        let range = CFRange {
            location: 0,
            length: self.scratch.utf16.units.len() as CFIndex,
        };
        let options = self.options_for(Some(0));
        let shaped = CtTypesetter::with_options(&string, options).line(range, 0.)?;
        let runs = shaped.glyph_runs();
        let [run] = runs.as_slice() else {
            return None;
        };
        let face = run.font()?;
        if run.rtl() || self.fonts.intern(&face) != font {
            return None;
        }
        let glyphs = self.extract_clean_run_glyphs(run);
        self.scratch.trim_oversized();
        glyphs
    }
}

#[cfg(test)]
#[path = "pairs_tests.rs"]
mod tests;

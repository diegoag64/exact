//! Which neighbours can change a character's glyph (LLP 1186.008 D2).
//!
//! A pair table is right where the next character alone decides how far a
//! character moves the pen. This reads the rules that shaping applies by
//! default. It refuses every pair of the alphabet at which a rule other than
//! kerning can start, and lists the pairs that kern. What it cannot read
//! refuses the face.
use crate::ffi::CtFont;
use std::cell::Cell;

/// The characters a table describes: printable ASCII, then common marks.
pub(crate) const ALPHABET: usize = 95 + MARKS.len();
const MARKS: [char; 8] = ['‘', '’', '“', '”', '–', '—', '…', '•'];

/// The place in the alphabet of the character at `bytes[at]`, and its length.
#[inline]
pub(crate) fn slot(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    let first = bytes[at];
    if (0x20..0x7F).contains(&first) {
        return Some((usize::from(first) - 0x20, 1));
    }
    if first != 0xE2 || *bytes.get(at + 1)? != 0x80 {
        return None;
    }
    let mark = match bytes.get(at + 2)? {
        0x98 => 0,
        0x99 => 1,
        0x9C => 2,
        0x9D => 3,
        0x93 => 4,
        0x94 => 5,
        0xA6 => 6,
        0xA2 => 7,
        _ => return None,
    };
    Some((95 + mark, 3))
}

pub(crate) fn character(slot: usize) -> char {
    match slot.checked_sub(95) {
        None => char::from(slot as u8 + 0x20),
        Some(mark) => MARKS[mark],
    }
}

/// Features that Core Text leaves off in Latin text unless a style asks. Any
/// other tag counts as on.
pub(crate) const OFF: &str =
    "aalt afrc c2pc c2sc case cpsp dlig dnom expt falt fina frac fwid halt \
    hist hkna hlig hngl hojo hwid init isol ital jp04 jp78 jp83 jp90 lnum \
    medi mgrk nalt nlck numr onum ordn ornm palt pcap pkna pnum pwid qwid \
    ruby salt sinf smcp smpl subs sups swsh titl tnam tnum trad twid unic \
    vhal vkna zero";

fn off_by_default(tag: &[u8]) -> bool {
    matches!(tag, [b's', b's', a, b] | [b'c', b'v', a, b] if a.is_ascii_digit() && b.is_ascii_digit())
        || OFF.as_bytes().chunks(5).any(|off| off.starts_with(tag))
}

/// What a face's default rules do to the alphabet, by character and follower.
pub(crate) struct Rules {
    /// Followers with which a rule other than kerning can start.
    refused: [u128; ALPHABET],
    /// Characters at which such a rule can start whatever follows.
    alone: u128,
    /// Followers before which the character's advance is adjusted.
    kerned: [u128; ALPHABET],
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            refused: [0; ALPHABET],
            alone: 0,
            kerned: [0; ALPHABET],
        }
    }
}

impl Rules {
    /// The rules of a face in which only `first` before `next` kerns.
    #[cfg(test)]
    pub(crate) fn only_kerns(first: usize, next: usize) -> Self {
        let mut rules = Self::default();
        rules.kerned[first] = 1 << next;
        rules
    }
    #[inline]
    pub(crate) fn refused(&self, first: usize) -> u128 {
        self.refused[first]
    }
    #[inline]
    pub(crate) fn refuses_alone(&self, slot: usize) -> bool {
        self.alone >> slot & 1 != 0
    }
    #[inline]
    pub(crate) fn kerned(&self, first: usize) -> u128 {
        self.kerned[first]
    }
}

fn slots_of(mask: u128) -> impl Iterator<Item = usize> {
    (0..ALPHABET).filter(move |slot| mask >> slot & 1 != 0)
}

/// A layout table. A read beyond its end gives 0 and marks the face as one
/// that this cannot read, and so does any form that this does not know.
#[derive(Clone, Copy)]
struct Data<'a> {
    bytes: &'a [u8],
    unread: &'a Cell<bool>,
}

/// The value at `at` in a record that is known to hold it.
#[inline]
fn value(record: &[u8], at: usize) -> usize {
    usize::from(u16::from_be_bytes([record[at], record[at + 1]]))
}

impl<'a> Data<'a> {
    #[inline(never)]
    fn u16(self, at: usize) -> usize {
        match self.bytes.get(at..).and_then(|rest| rest.first_chunk()) {
            Some(&two) => u16::from_be_bytes(two).into(),
            None => {
                self.unread.set(true);
                0
            }
        }
    }
    fn u32(self, at: usize) -> usize {
        self.u16(at) << 16 | self.u16(at + 2)
    }
    /// The target of the offset stored at `at`, from `base`.
    fn offset(self, base: usize, at: usize) -> usize {
        base + self.u16(at)
    }
    /// `count` records of `size` bytes from `at`. A large face lists thousands.
    fn records(self, at: usize, count: usize, size: usize) -> std::slice::ChunksExact<'a, u8> {
        let records = self.bytes.get(at..at + count * size);
        records
            .unwrap_or_else(|| {
                self.unread.set(true);
                &[]
            })
            .chunks_exact(size)
    }
    fn unknown(self) {
        self.unread.set(true);
    }
}

/// The glyphs that the alphabet can become, each with the characters it stands for.
#[derive(Default)]
struct Glyphs {
    list: Vec<(usize, u128)>,
    /// One more than a glyph's place in `list`, by glyph; 0 for others.
    places: Vec<u8>,
}

impl Glyphs {
    fn place(&self, glyph: usize) -> Option<usize> {
        usize::from(*self.places.get(glyph)?).checked_sub(1)
    }
    fn slots(&self, glyph: usize) -> u128 {
        self.place(glyph).map_or(0, |at| self.list[at].1)
    }
    /// Whether `glyph` now stands for more characters than before.
    fn add(&mut self, glyph: usize, slots: u128) -> bool {
        let at = self.place(glyph).unwrap_or_else(|| {
            self.list.push((glyph, 0));
            if self.places.len() <= glyph {
                self.places.resize(glyph + 1, 0);
            }
            self.places[glyph] = self.list.len() as u8;
            self.list.len() - 1
        });
        let before = self.list[at].1;
        self.list[at].1 |= slots;
        self.list[at].1 != before
    }
    /// The glyphs in `list` from `start` through `end`: how far each is from
    /// `start`, and its place. Most ranges of a large face hold none.
    fn between(&self, start: usize, end: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let from = self.places.get(start..).unwrap_or(&[]).iter();
        let places = from.take((end + 1).saturating_sub(start)).enumerate();
        places.filter_map(|(offset, &place)| Some((offset, usize::from(place).checked_sub(1)?)))
    }
    /// The coverage index of each glyph in `list` that is covered, and its place.
    fn covered(&self, data: Data, at: usize) -> Vec<(usize, usize)> {
        let count = data.u16(at + 2);
        let mut out = Vec::new();
        match data.u16(at) {
            1 => {
                for (i, glyph) in data.records(at + 4, count, 2).enumerate() {
                    out.extend(self.place(value(glyph, 0)).map(|place| (i, place)));
                }
            }
            2 => {
                for range in data.records(at + 4, count, 6) {
                    for (offset, place) in self.between(value(range, 0), value(range, 2)) {
                        out.push((value(range, 4) + offset, place));
                    }
                }
            }
            _ => data.unknown(),
        }
        out
    }
    fn mask(&self, data: Data, at: usize) -> u128 {
        let covered = self.covered(data, at);
        covered.iter().fold(0, |mask, c| mask | self.list[c.1].1)
    }
    /// The class of each glyph in `list`.
    fn classes(&self, data: Data, at: usize) -> Vec<usize> {
        let mut out = vec![0; self.list.len()];
        match data.u16(at) {
            1 => {
                let (start, count) = (data.u16(at + 2), data.u16(at + 4));
                for (class, &(glyph, _)) in out.iter_mut().zip(&self.list) {
                    if (start..start + count).contains(&glyph) {
                        *class = data.u16(at + 6 + (glyph - start) * 2);
                    }
                }
            }
            2 => {
                for range in data.records(at + 4, data.u16(at + 2), 6) {
                    for (_, place) in self.between(value(range, 0), value(range, 2)) {
                        out[place] = value(range, 4);
                    }
                }
            }
            _ => data.unknown(),
        }
        out
    }
    /// The characters of the glyphs whose class satisfies `test`.
    fn classed(&self, classes: &[usize], test: impl Fn(usize) -> bool) -> u128 {
        let members = classes.iter().zip(&self.list);
        members.fold(0, |mask, (class, glyph)| {
            mask | if test(*class) { glyph.1 } else { 0 }
        })
    }
}

/// How a contextual rule names the glyphs at a place.
enum Names {
    Glyph,
    /// The class of each glyph of the alphabet.
    Class(Vec<usize>),
    /// Coverage tables, by offset from here.
    Coverage(usize),
}

struct Reader<'a> {
    data: Data<'a>,
    glyphs: &'a Glyphs,
    rules: &'a mut Rules,
}

impl Reader<'_> {
    /// A rule can start at `first` when one of `next` follows, or at once.
    fn refuse(&mut self, first: u128, next: Option<u128>) {
        for slot in slots_of(first) {
            self.rules.refused[slot] |= next.unwrap_or(u128::MAX);
        }
        if next.is_none() {
            self.rules.alone |= first;
        }
    }
    /// Adds to `out` the characters that can stand at each of `count` places
    /// from `at`.
    fn places(&self, names: &Names, at: usize, count: usize, out: &mut Vec<u128>) {
        for i in 0..count {
            let value = self.data.u16(at + i * 2);
            out.push(match names {
                Names::Glyph => self.glyphs.slots(value),
                Names::Class(classes) => self.glyphs.classed(classes, |class| class == value),
                Names::Coverage(base) => self.glyphs.mask(self.data, base + value),
            });
        }
    }

    fn ligatures(&mut self, at: usize) {
        let data = self.data;
        for (index, place) in self.glyphs.covered(data, data.offset(at, at + 2)) {
            let set = data.offset(at, at + 6 + index * 2);
            for i in 0..data.u16(set) {
                let ligature = data.offset(set, set + 2 + i * 2);
                let rest = data.u16(ligature + 2).saturating_sub(1);
                let mut places = vec![self.glyphs.list[place].1];
                self.places(&Names::Glyph, ligature + 4, rest, &mut places);
                self.sequence(&places);
            }
        }
    }
    /// Refuses where a rule for these places can start, if the alphabet can
    /// complete it.
    fn sequence(&mut self, places: &[u128]) {
        if !places.contains(&0) {
            self.refuse(places[0], places.get(1).copied());
        }
    }

    /// Chained rules in their three formats.
    fn chains(&mut self, at: usize) {
        let data = self.data;
        let format = data.u16(at);
        if format == 3 {
            let coverage = Names::Coverage(at);
            return self.chain(at + 2, None, [&coverage; 3]);
        }
        let covered = self.glyphs.covered(data, data.offset(at, at + 2));
        // The class definitions of a rule before, in and after its input.
        let (by, sets) = match format {
            1 => ([Names::Glyph, Names::Glyph, Names::Glyph], at + 4),
            2 => {
                let classes = [4, 6, 8].map(|rel| match data.u16(at + rel) {
                    // Without a definition every glyph has class 0.
                    0 => vec![0; self.glyphs.list.len()],
                    rel => self.glyphs.classes(data, at + rel),
                });
                (classes.map(Names::Class), at + 10)
            }
            _ => return data.unknown(),
        };
        for (index, place) in covered {
            let set = match &by[1] {
                Names::Class(classes) => classes[place],
                _ => index,
            };
            if set >= data.u16(sets) || data.u16(sets + 2 + set * 2) == 0 {
                continue;
            }
            let set = data.offset(at, sets + 2 + set * 2);
            for i in 0..data.u16(set) {
                let rule = data.offset(set, set + 2 + i * 2);
                self.chain(rule, Some(self.glyphs.list[place].1), by.each_ref());
            }
        }
    }

    /// One rule. `first` is its first glyph where the rule does not list it.
    fn chain(&mut self, mut at: usize, first: Option<u128>, by: [&Names; 3]) {
        let mut places = Vec::new();
        let mut behind = 0;
        for (part, names) in by.into_iter().enumerate() {
            let mut count = self.data.u16(at);
            if part == 1 {
                behind = places.len();
                places.extend(first);
                count = count.saturating_sub(places.len() - behind);
            }
            self.places(names, at + 2, count, &mut places);
            at += 2 + count * 2;
        }
        if places.len() > behind && !places.contains(&0) {
            self.sequence(&places[behind..]);
        }
    }

    /// The pairs that an adjustment of the first glyph's advance moves.
    fn kerning(&mut self, at: usize) {
        const ADVANCE: usize = 0x0004 | 0x0040;
        let (data, glyphs) = (self.data, self.glyphs);
        let covered = glyphs.covered(data, data.offset(at, at + 2));
        if covered.is_empty() {
            return;
        }
        let adjusts = data.u16(at + 4);
        // A pair that has a value for its second glyph also hides that glyph
        // from the pair it begins.
        if adjusts & !ADVANCE != 0 || data.u16(at + 6) != 0 {
            return data.unknown();
        }
        let values = adjusts.count_ones() as usize;
        let moves = |at: usize| (0..values).any(|i| data.u16(at + i * 2) != 0);
        let classes = |i: usize| glyphs.classes(data, data.offset(at, at + 8 + i * 2));
        let (first, second) = match data.u16(at) {
            1 => Default::default(),
            2 => (classes(0), classes(1)),
            _ => return data.unknown(),
        };
        // The second classes, each with its characters, and the rows read so far.
        let mut columns: Vec<(usize, u128)> = Vec::new();
        for (&class, &(_, slots)) in second.iter().zip(&glyphs.list) {
            match columns.iter_mut().find(|column| column.0 == class) {
                Some(column) => column.1 |= slots,
                None => columns.push((class, slots)),
            }
        }
        let mut rows: Vec<(usize, u128)> = Vec::new();
        for (index, place) in covered {
            let next = if second.is_empty() {
                let set = data.offset(at, at + 10 + index * 2);
                let mut next = 0;
                for pair in data.records(set + 2, data.u16(set), 2 + values * 2) {
                    let slots = glyphs.slots(value(pair, 0));
                    if slots != 0 && pair[2..].iter().any(|&byte| byte != 0) {
                        next |= slots;
                    }
                }
                next
            } else if let Some(row) = rows.iter().find(|row| row.0 == first[place]) {
                row.1
            } else {
                let row = at + 16 + first[place] * data.u16(at + 14) * values * 2;
                let moved = columns.iter().filter(|c| moves(row + c.0 * values * 2));
                let next = moved.fold(0, |mask, column| mask | column.1);
                rows.push((first[place], next));
                next
            };
            for slot in slots_of(glyphs.list[place].1) {
                self.rules.kerned[slot] |= next;
            }
        }
    }

    /// One subtable of a lookup type, as `GSUB` or as `GPOS` numbers them.
    fn subtable(&mut self, positions: bool, kind: usize, at: usize) {
        match (positions, kind) {
            // One character's own glyph, already in `glyphs`, or its own advance.
            (_, 1) => (),
            (true, 2) => self.kerning(at),
            (false, 4) => self.ligatures(at),
            (false, 6) => self.chains(at),
            // Any other rule that can start in the alphabet gives no table.
            _ => {
                let start = match (positions, kind, self.data.u16(at)) {
                    (false, 5, 3) | (true, 7, 3) => at + 6,
                    // After the glyphs behind and the number of its own.
                    (true, 8, 3) => at + 6 + self.data.u16(at + 2) * 2,
                    _ => at + 2,
                };
                let start = self.glyphs.mask(self.data, self.data.offset(at, start));
                if start != 0 || kind > 8 {
                    self.data.unknown();
                }
            }
        }
    }
}

/// A lookup that applies by default.
struct Lookup {
    flag: usize,
    /// The type and offset of each subtable.
    subtables: Vec<(usize, usize)>,
    /// Whether some script or language does not apply it.
    varies: bool,
}

/// The lookups that any script or language applies by default.
fn default_lookups(data: Data, extension: usize) -> Vec<Lookup> {
    // A version 1.1 table can replace its features by axis values.
    if data.u16(0) != 1 || (data.u16(2) != 0 && data.u32(10) != 0) {
        data.unknown();
    }
    let [scripts, features, lookups] = [4, 6, 8].map(|at| data.offset(0, at));
    let on: Vec<bool> = (0..data.u16(features))
        .map(|i| (data.u32(features + 2 + i * 6) as u32).to_be_bytes())
        .map(|tag| !off_by_default(&tag))
        .collect();
    // How many systems apply each lookup, and the last that did.
    let mut applied = vec![(0, 0); data.u16(lookups)];
    let mut systems = 0;
    let mut fallback = false;
    for i in 0..data.u16(scripts) {
        let record = scripts + 2 + i * 6;
        fallback |= data.u32(record) == u32::from_be_bytes(*b"DFLT") as usize;
        let script = data.offset(scripts, record + 4);
        // The script's default language, then the others by their records.
        for i in 0..=data.u16(script + 2) {
            systems += 1;
            let system = match data.u16(script + if i == 0 { 0 } else { 2 + i * 6 }) {
                // A script without a default language applies nothing by default.
                0 => continue,
                at => script + at,
            };
            // A language's required feature applies whatever its tag.
            let listed = (0..data.u16(system + 4)).map(|i| data.u16(system + 6 + i * 2));
            let listed = listed.filter(|&feature| on.get(feature).copied().unwrap_or(true));
            let required = Some(data.u16(system + 2)).filter(|&feature| feature != 0xFFFF);
            for feature in listed.chain(required) {
                let feature = data.offset(features, features + 6 + feature * 6);
                for i in 0..data.u16(feature + 2) {
                    match applied.get_mut(data.u16(feature + 4 + i * 2)) {
                        Some((_, last)) if *last == systems => (),
                        Some(applied) => *applied = (applied.0 + 1, systems),
                        None => data.unknown(),
                    }
                }
            }
        }
    }
    // Text without a letter falls back to a system that is not here.
    systems += usize::from(!fallback);
    let on = applied.iter().enumerate().filter(|(_, by)| by.0 != 0);
    on.map(|(i, by)| {
        let lookup = data.offset(lookups, lookups + 2 + i * 2);
        let subtables = (0..data.u16(lookup + 4)).map(|j| {
            let (kind, at) = (data.u16(lookup), data.offset(lookup, lookup + 6 + j * 2));
            if kind == extension {
                (data.u16(at + 2), at + data.u32(at + 4))
            } else {
                (kind, at)
            }
        });
        Lookup {
            flag: data.u16(lookup + 2),
            subtables: subtables.collect(),
            varies: by.0 != systems,
        }
    })
    .collect()
}

/// Adds what single substitutions make of `glyphs`.
fn substitute(data: Data, glyphs: &mut Glyphs, lookups: &[Lookup]) {
    let mut grew = true;
    while grew {
        grew = false;
        let subtables = lookups.iter().flat_map(|lookup| &lookup.subtables);
        for &(_, at) in subtables.filter(|subtable| subtable.0 == 1) {
            for (index, place) in glyphs.covered(data, data.offset(at, at + 2)) {
                let (glyph, slots) = glyphs.list[place];
                let to = match data.u16(at) {
                    1 => (glyph + data.u16(at + 4)) & 0xFFFF,
                    _ => data.u16(at + 6 + index * 2),
                };
                grew |= glyphs.add(to, slots);
            }
        }
        // No text face gives the alphabet as many forms as `places` can count.
        if glyphs.list.len() > usize::from(u8::MAX) - ALPHABET {
            return data.unknown();
        }
    }
}

/// The rules of `font`, or `None` for a face that no pair table can describe.
pub(crate) fn face(font: &CtFont) -> Option<Rules> {
    if [*b"morx", *b"mort", *b"kerx", *b"kern"]
        .into_iter()
        .any(|tag| font.has_table(tag))
        || font.has_feature_settings()
    {
        return None;
    }
    let mut glyphs = Glyphs::default();
    let alphabet: Vec<u16> = (0..ALPHABET).map(|slot| character(slot) as u16).collect();
    for (slot, glyph) in font.glyphs(&alphabet).into_iter().enumerate() {
        // A missing character is Core Text's to substitute.
        if glyph == 0 {
            return None;
        }
        glyphs.add(glyph.into(), 1 << slot);
    }
    let mut rules = Rules::default();
    let unread = Cell::new(false);
    for (tag, extension) in [(*b"GSUB", 7), (*b"GPOS", 9)] {
        let Some(table) = font.table(tag) else {
            continue;
        };
        let data = Data {
            bytes: table.bytes(),
            unread: &unread,
        };
        let lookups = default_lookups(data, extension);
        if extension == 7 {
            substitute(data, &mut glyphs, &lookups);
        }
        for lookup in lookups {
            let mut own = Rules::default();
            let mut reader = Reader {
                data,
                glyphs: &glyphs,
                rules: &mut own,
            };
            let mut touched = 0;
            for (kind, at) in lookup.subtables {
                if kind == 1 {
                    touched |= glyphs.mask(data, data.offset(at, at + 2));
                }
                reader.subtable(extension == 9, kind, at);
            }
            // Skipping bases or ligatures joins characters that are not neighbours.
            let skips = lookup.flag & 0x0006 != 0;
            for slot in 0..ALPHABET {
                let mut joins = own.refused[slot] | own.kerned[slot];
                joins |= own.alone >> slot & 1;
                // A letter has its own script. Any other character takes the script
                // of the text around it, so all scripts must treat it alike.
                let shifts = lookup.varies && !character(slot).is_ascii_alphabetic();
                if joins != 0 && (skips || shifts) || shifts && touched >> slot & 1 != 0 {
                    data.unknown();
                }
                rules.refused[slot] |= own.refused[slot];
                rules.kerned[slot] |= own.kerned[slot];
            }
            rules.alone |= own.alone;
        }
    }
    // A lookup's flags can also skip marks.
    if let Some(table) = font.table(*b"GDEF") {
        let data = Data {
            bytes: table.bytes(),
            unread: &unread,
        };
        let classes = data.u16(4);
        if classes != 0 && glyphs.classes(data, classes).contains(&3) {
            return None;
        }
    }
    (!unread.get()).then_some(rules)
}

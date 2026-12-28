//! A table's answers are Core Text's, whatever a face's rules are and in
//! whatever order texts arrive.
use super::*;
use crate::certify::follow::{Rules, OFF};

const EXPLAIN: &[u8] = include_bytes!("../../../../fonts/explain-sans/ExplainSans-Regular.ttf");

fn request(text: &str, font: FontId) -> ShapeRequest<'_> {
    ShapeRequest {
        paragraph: text,
        shared: None,
        target: 0..text.len(),
        context: 0..text.len(),
        font,
        features: FeatureSetId(0),
        level: BidiLevel(0),
        script: exact_layout::Script(0),
        lang: Lang(0),
    }
}

/// xorshift64, so that every run sees the same texts.
struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// The shaper under test beside one whose face has no table.
struct Both {
    pairs: CoreTextShaper,
    plain: CoreTextShaper,
    font: FontId,
}

impl Both {
    fn new(font: impl Fn(&mut CoreTextShaper) -> FontId) -> Self {
        let (mut pairs, mut plain) = (CoreTextShaper::default(), CoreTextShaper::default());
        let id = font(&mut pairs);
        assert_eq!(font(&mut plain), id);
        Self {
            pairs,
            plain,
            font: id,
        }
    }
    fn system(size: f32, weight: u16) -> Self {
        Self::new(|shaper| {
            shaper.primary(&FontStyle {
                size,
                weight: weight as _,
                ..Default::default()
            })
        })
    }
    fn face(bytes: &[u8]) -> Self {
        let font = CtFont::from_bytes(bytes, 16.).expect("a face");
        Self::new(|shaper| shaper.fonts.intern(&font))
    }

    /// Core Text's own answer: no table, and nothing kept from other texts.
    fn core_text(&mut self, text: &str) -> ShapedRun {
        self.plain.word_cache = WordCache::default();
        self.plain.single_char_cache = FastHashMap::default();
        self.plain.fallback_windows = VecDeque::new();
        self.plain.pairs = PairTables::default();
        self.plain.pairs.insert(self.font, Lang(0), None);
        self.plain.shape(&request(text, self.font))
    }

    fn open(&self) -> bool {
        self.pairs.pairs.entries.iter().all(|e| e.table.is_some())
    }

    /// Whether a table answered `text`. Its answer must be Core Text's, and
    /// the two sides of each cut that it calls safe must be shaped alike apart.
    fn check(&mut self, text: &str) -> Result<bool, String> {
        let req = request(text, self.font);
        let Some(ours) = self.pairs.try_shape_pairs(&req) else {
            return Ok(false);
        };
        let theirs = self.core_text(text);
        alike(&ours.glyphs, theirs.glyphs.iter().copied()).map_err(|e| format!("{text:?}: {e}"))?;
        if ours.font != theirs.font || ours.unsafe_to_break != ours.unsafe_to_concat {
            return Err(format!("{text:?}: another face, or uneven cuts"));
        }
        let cuts = ours.unsafe_to_break.as_deref().unwrap_or(&[]);
        for (glyph, _) in ours.glyphs.iter().zip(cuts).filter(|(_, cut)| !**cut) {
            let (left, right) = text.split_at(glyph.cluster as usize);
            let (left_run, right_run) = (self.core_text(left), self.core_text(right));
            let moved = right_run.glyphs.iter().map(|g| Glyph {
                cluster: g.cluster + left.len() as u32,
                ..*g
            });
            alike(&ours.glyphs, left_run.glyphs.iter().copied().chain(moved))
                .map_err(|e| format!("{left:?} | {right:?}: {e}"))?;
        }
        Ok(true)
    }
}

fn alike(ours: &[Glyph], theirs: impl Iterator<Item = Glyph>) -> Result<(), String> {
    let theirs: Vec<Glyph> = theirs.collect();
    let same = ours.len() == theirs.len()
        && ours.iter().zip(&theirs).all(|(a, b)| {
            (a.id, a.cluster) == (b.id, b.cluster)
                && (a.advance - b.advance).abs() <= 1. / 1024.
                && (a.x_offset, a.y_offset) == (b.x_offset, b.y_offset)
        });
    same.then_some(())
        .ok_or_else(|| format!("{ours:?} is not {theirs:?}"))
}

/// Every pair of the alphabet, alone and inside random lines.
fn every_pair(mut both: Both, least: usize) {
    let mut answered = 0;
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut texts: Vec<String> = (0..ALPHABET * ALPHABET)
        .map(|i| {
            [character(i / ALPHABET), character(i % ALPHABET)]
                .iter()
                .collect()
        })
        .collect();
    texts.extend((0..4000).map(|_| {
        (0..3 + random.below(4))
            .map(|_| character(random.below(ALPHABET)))
            .collect()
    }));
    // Lines that no rule but kerning reaches.
    let rules = both.pairs.fonts.rules(both.font).expect("rules");
    texts.extend((0..200).map(|_| {
        let mut slot = random.below(ALPHABET);
        let mut line = String::from(character(slot));
        for _ in 0..80 {
            let next = random.below(ALPHABET);
            if rules.refused(slot) >> next & 1 == 0 {
                line.push(character(next));
                slot = next;
            }
        }
        line
    }));
    for i in (1..texts.len()).rev() {
        texts.swap(i, random.below(i + 1));
    }
    for text in &texts {
        answered += usize::from(both.check(text).unwrap());
    }
    assert!(both.open(), "the face's table closed");
    assert!(answered >= least, "a table answered {answered} texts");
}

#[test]
fn the_system_face_at_text_sizes() {
    for (size, weight) in [(13., 400), (17., 400), (20., 600)] {
        every_pair(Both::system(size, weight), 13_000);
    }
}
#[test]
fn the_system_face_at_a_display_size() {
    every_pair(Both::system(34., 700), 13_000);
}
#[test]
fn a_bundled_face() {
    every_pair(Both::face(EXPLAIN), 10_000);
}
#[test]
fn an_italic_face() {
    const ITALIC: &[u8] = include_bytes!("../../../../fonts/explain-sans/ExplainSans-Italic.ttf");
    every_pair(Both::face(ITALIC), 10_000);
}

// Faces with one rule each: Explain Sans with its layout tables replaced.

fn words(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// A lookup's type, flag and subtable.
type Lookup = (u16, u16, Vec<u8>);

/// A `GSUB` or `GPOS` whose one feature applies the first `on` lookups.
fn layout([script, tag]: [&[u8; 4]; 2], required: bool, on: u16, lookups: &[Lookup]) -> Vec<u8> {
    // Header 10, script list 20, feature list 12 and its lookups' numbers.
    let feature = if required { 0 } else { 0xFFFF };
    let mut out = words(&[1, 0, 10, 30, 42 + on * 2]);
    out.extend(words(&[1]));
    out.extend(script);
    out.extend(words(&[8, 4, 0, 0, feature, 1, 0]));
    out.extend(words(&[1]));
    out.extend(tag);
    out.extend(words(&[8, 0, on]));
    out.extend((0..on).flat_map(u16::to_be_bytes));
    assert_eq!(out.len(), 42 + usize::from(on) * 2);
    out.extend(words(&[lookups.len() as u16]));
    let mut at = 2 + lookups.len() as u16 * 2;
    for (_, _, table) in lookups {
        out.extend(words(&[at]));
        at += 8 + table.len() as u16;
    }
    for (kind, flag, table) in lookups {
        out.extend(words(&[*kind, *flag, 1, 8]));
        out.extend(table);
    }
    out
}

/// `face` with `tables` in place of its own of the same tags.
fn with_tables(face: &[u8], tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let u32 = |at: usize| u32::from_be_bytes(face[at..at + 4].try_into().unwrap()) as usize;
    let count = usize::from(u16::from_be_bytes([face[4], face[5]]));
    let mut all: std::collections::BTreeMap<[u8; 4], Vec<u8>> = (0..count)
        .map(|i| 12 + i * 16)
        .map(|r| {
            let data = face[u32(r + 8)..][..u32(r + 12)].to_vec();
            (face[r..r + 4].try_into().unwrap(), data)
        })
        .collect();
    for tag in [*b"GSUB", *b"GPOS", *b"GDEF", *b"kern"] {
        all.remove(&tag);
    }
    all.extend(tables.iter().cloned());
    let mut out = face[..4].to_vec();
    out.extend(words(&[all.len() as u16, 0, 0, 0]));
    let mut at = 12 + all.len() * 16;
    for (tag, data) in &all {
        out.extend(tag);
        for word in [0, at, data.len()] {
            out.extend((word as u32).to_be_bytes());
        }
        at += data.len().next_multiple_of(4);
    }
    for data in all.values() {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

/// A face with one rule, and what the reader must make of it.
struct Case {
    name: &'static str,
    tables: Vec<([u8; 4], Vec<u8>)>,
    /// Whether the face keeps a table.
    table: bool,
}

fn cases() -> Vec<Case> {
    let mut plain = CoreTextShaper::default();
    let font = CtFont::from_bytes(EXPLAIN, 16.).unwrap();
    let id = plain.fonts.intern(&font);
    let mut glyph = |c: &str| plain.shape(&request(c, id)).glyphs[0].id as u16;
    let [a, b, c, d, e, and] = ["A", "B", "C", "D", "E", "&"].map(&mut glyph);
    let on =
        |lookups: Vec<Lookup>| vec![(*b"GSUB", layout([b"DFLT", b"calt"], false, 1, &lookups))];
    let place =
        |lookups: Vec<Lookup>| vec![(*b"GPOS", layout([b"DFLT", b"kern"], false, 1, &lookups))];
    // One glyph for another; one glyph's advance; `first` and `next` joined.
    let single = |from, to| (1, 0, words(&[2, 8, 1, to, 1, 1, from]));
    let wider = |glyph| (1, 0, words(&[1, 8, 4, 200, 1, 1, glyph]));
    let ligature = |first, next, to| (4, 0, words(&[1, 8, 1, 14, 1, 1, first, 1, 4, to, 2, next]));
    let kern = |flag, second: &[u16]| {
        let format = if second.is_empty() { 0 } else { 4 };
        let coverage = 18 + second.len() as u16 * 2;
        let mut table = words(&[1, coverage, 4, format, 1, 12, 1, b, (-150i16) as u16]);
        table.extend(words(second));
        table.extend(words(&[1, 1, a]));
        (2, flag, table)
    };
    // `A` behind, `B` changed, `C` ahead, by coverage.
    let chain = words(&[3, 1, 20, 1, 26, 1, 32, 1, 0, 1, 1, 1, a, 1, 1, b, 1, 1, c]);
    let behind = words(&[3, 1, 18, 1, 24, 0, 1, 0, 1, 1, 1, a, 1, 1, b, 0]);
    // `A B C` by glyph, by class and by coverage, changing its second glyph.
    let by_glyph = words(&[1, 8, 1, 14, 1, 1, a, 1, 4, 3, 1, b, c, 1, 1]);
    let mut by_class = words(&[2, 12, 18, 2, 0, 40, 1, 1, a, 2, 3]);
    let mut classes = [(a, 1), (b, 2), (c, 3)];
    classes.sort_unstable();
    by_class.extend(
        classes
            .iter()
            .flat_map(|&(glyph, class)| words(&[glyph, glyph, class])),
    );
    by_class.extend(words(&[1, 4, 3, 1, 2, 3, 1, 1]));
    let by_coverage = words(&[3, 3, 1, 16, 22, 28, 1, 1, 1, 1, a, 1, 1, b, 1, 1, c]);
    // The same rule chained, by glyph; then by class, with any glyph behind.
    let glyphs_chain = words(&[1, 8, 1, 14, 1, 1, b, 1, 4, 1, a, 1, 1, c, 1, 0, 1]);
    #[rustfmt::skip]
    let classes_chain = words(&[
        2, 16, 22, 22, 30, 2, 0, 38, 1, 1, b, 1, b, 1, 1, 1, c, 1, 1,
        1, 4, 1, 0, 1, 1, 1, 1, 0, 1,
    ]);
    // Before `B`, after `A`, from the end of the text.
    let reverse = words(&[1, 14, 1, 20, 0, 1, d, 1, 1, b, 1, 1, a]);
    let cursive = words(&[1, 14, 2, 22, 28, 22, 28, 1, 2, a, b, 1, 0, 0, 1, 500, 100]);
    let class = |glyph, class| (*b"GDEF", words(&[1, 0, 12, 0, 0, 0, 1, glyph, 1, class]));
    let case = |name, tables, table| Case {
        name,
        tables,
        table,
    };
    let mut skipped = place(vec![kern(0x0004, &[])]);
    skipped.push(class(and, 2));
    let mut mark = place(vec![kern(0x0008, &[])]);
    mark.push(class(and, 3));
    let format_0 = words(&[0, 1, 0, 20, 1, 1, 0, 0, 0, a, b, (-150i16) as u16]);
    vec![
        case("kerning", place(vec![kern(0, &[])]), true),
        case("a kern table", vec![(*b"kern", format_0)], false),
        case("kerning that skips ligatures", skipped, false),
        case(
            "kerning that moves both",
            place(vec![kern(0, &[90])]),
            false,
        ),
        case("kerning that skips marks", mark, false),
        case("a ligature", on(vec![ligature(a, b, e)]), true),
        case(
            "a ligature of a substitute",
            vec![(
                *b"GSUB",
                layout(
                    [b"DFLT", b"calt"],
                    false,
                    2,
                    &[single(a, d), ligature(d, b, e)],
                ),
            )],
            true,
        ),
        case(
            "a required optional feature",
            vec![(
                *b"GSUB",
                layout([b"DFLT", b"dlig"], true, 1, &[ligature(a, b, e)]),
            )],
            true,
        ),
        case(
            "a chain of glyphs",
            on(vec![(6, 0, glyphs_chain), single(b, d)]),
            true,
        ),
        case(
            "a chain of classes",
            on(vec![(6, 0, classes_chain), single(b, d)]),
            true,
        ),
        case(
            "a chain of coverages",
            on(vec![(6, 0, chain.clone()), single(b, d)]),
            true,
        ),
        case(
            "a chain from behind",
            on(vec![(6, 0, behind), single(b, d)]),
            true,
        ),
        case(
            "a chain that moves",
            place(vec![(8, 0, chain), wider(b)]),
            false,
        ),
        case(
            "a sequence of glyphs",
            on(vec![(5, 0, by_glyph), single(b, d)]),
            false,
        ),
        case(
            "a sequence of classes",
            on(vec![(5, 0, by_class), single(b, d)]),
            false,
        ),
        case(
            "a sequence of coverages",
            on(vec![(5, 0, by_coverage), single(b, d)]),
            false,
        ),
        case("a reverse chain", on(vec![(8, 0, reverse)]), false),
        case("cursive joins", place(vec![(3, 0, cursive)]), false),
    ]
}

/// Faces whose rules the neighbouring characters alone do not decide, with two
/// texts of which one teaches a table to answer the other wrongly.
fn misleading() -> Vec<(&'static str, Vec<u8>, [&'static str; 2])> {
    let mut plain = CoreTextShaper::default();
    let font = CtFont::from_bytes(EXPLAIN, 16.).unwrap();
    let id = plain.fonts.intern(&font);
    let mut glyph = |c: &str| plain.shape(&request(c, id)).glyphs[0].id as u16;
    let [a, b, c, d, e, dash, one] = ["A", "B", "C", "D", "E", "-", "1"].map(&mut glyph);
    // `-` before `1` in Latin text; neither has a script of its own.
    let kern = words(&[1, 18, 4, 0, 1, 12, 1, one, (-150i16) as u16, 1, 1, dash]);
    // `A` becomes `C D`, which joins `B` where that follows.
    let expand = words(&[1, 8, 1, 14, 1, 1, a, 2, c, d]);
    let join = words(&[1, 8, 1, 14, 1, 1, c, 2, 6, 14, e, 3, d, b, a, 2, d]);
    let latin = layout([b"latn", b"kern"], false, 1, &[(2, 0, kern)]);
    let joined = layout(
        [b"DFLT", b"ccmp"],
        false,
        2,
        &[(2, 0, expand), (4, 0, join)],
    );
    let face = |tag, table| with_tables(EXPLAIN, &[(tag, table)]);
    vec![
        (
            "a rule of one script",
            face(*b"GPOS", latin),
            ["A -1", "-1"],
        ),
        (
            "a glyph that expands",
            face(*b"GSUB", joined),
            ["ADB", "AB"],
        ),
    ]
}

#[test]
fn a_rule_that_neighbours_do_not_decide_gives_no_table() {
    for (name, bytes, texts) in misleading() {
        for texts in [texts, [texts[1], texts[0]]] {
            let mut both = Both::face(&bytes);
            for text in texts {
                assert_eq!(both.check(text), Ok(false), "{name}");
            }
        }
        // The seeded failure: a reader that takes the rule for no rule, or for kerning.
        let caught = [(0x0D, 0x11), (0, 1)].into_iter().any(|(first, next)| {
            let mut both = Both::face(&bytes);
            let blind = std::rc::Rc::new(Rules::only_kerns(first, next));
            both.pairs.pairs.insert(both.font, Lang(0), Some(blind));
            texts.into_iter().any(|text| both.check(text).is_err())
        });
        assert!(caught, "{name}: nothing showed the missed rule");
    }
}

/// Checks random texts of a case's characters in one session.
fn history(both: &mut Both, seed: u64) -> Result<usize, String> {
    let mut random = Random(seed);
    let mut answered = 0;
    for _ in 0..600 {
        let text: String = (0..2 + random.below(5))
            .map(|_| ['A', 'B', 'C', 'D', '&', ' '][random.below(6)])
            .collect();
        answered += usize::from(both.check(&text)?);
    }
    Ok(answered)
}

#[test]
fn each_kind_of_rule_is_core_texts_or_refused() {
    for case in cases() {
        let bytes = with_tables(EXPLAIN, &case.tables);
        for seed in 1..=4 {
            let mut both = Both::face(&bytes);
            let answered =
                history(&mut both, seed).unwrap_or_else(|e| panic!("{}: {e}", case.name));
            assert_eq!(both.open(), case.table, "{}: the table", case.name);
            assert_eq!(
                answered > 100,
                case.table,
                "{}: {answered} answers",
                case.name
            );
        }
    }
}

/// The reader leaves out lookups that Core Text does not apply unasked.
#[test]
fn core_text_leaves_the_optional_features_off() {
    let mut plain = CoreTextShaper::default();
    let font = CtFont::from_bytes(EXPLAIN, 16.).unwrap();
    let id = plain.fonts.intern(&font);
    let mut glyph = |c: &str| plain.shape(&request(c, id)).glyphs[0].id;
    let (a, d) = (glyph("A"), glyph("D"));
    let becomes = words(&[2, 8, 1, d as u16, 1, 1, a as u16]);
    let shown = |tag: &str| {
        let tag = tag.as_bytes().try_into().unwrap();
        let table = layout([b"latn", tag], false, 1, &[(1, 0, becomes.clone())]);
        let mut both = Both::face(&with_tables(EXPLAIN, &[(*b"GSUB", table)]));
        let ids = both.core_text("BAB").glyphs[1].id;
        ids
    };
    assert_eq!(shown("calt"), d);
    for tag in OFF.split(' ').chain(["ss01", "ss20", "cv01", "cv99"]) {
        assert_eq!(shown(tag), a, "{tag}");
    }
}

/// The seeded failure: a reader that sees `A` kern before `B`, and no other rule.
#[test]
fn seeded_reader_that_misses_a_rule_is_refused() {
    for case in cases().into_iter().skip(2) {
        let bytes = with_tables(EXPLAIN, &case.tables);
        let caught = (1..=4).any(|seed| {
            let mut both = Both::face(&bytes);
            let font = both.font;
            let blind = std::rc::Rc::new(Rules::only_kerns(33, 34));
            both.pairs.pairs.insert(font, Lang(0), Some(blind));
            let wrong = history(&mut both, seed).is_err();
            // A contradiction is about the face, not one size of it.
            assert!(both.open() || both.pairs.fonts.rules(font).is_none());
            wrong || !both.open()
        });
        assert!(caught, "{}: nothing showed the missed rule", case.name);
    }
}

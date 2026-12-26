//! The rows of a section in a grouped window. A tall section builds the rows near the reader
//! between two spacers inside its own card, so the card keeps its edges, header and footer
//! (LLP 1172.002 E3).
use super::*;
use exact_core_regions::template::{Kept, Occurrence, Occurrences};

/// A release whose plan has no such list omits this code.
const LINKED: bool = cfg!(not(exact_no_section_rows));
/// A section with at most this many rows is built whole.
const WHOLE: usize = 16;
/// The height of a row until the first rows of the list are measured.
const ROW: f64 = 44.;
/// The height that a list fills before its host reports a port.
const OPENING: f64 = 512.;

/// A stretch of the list, measured from a section's top. A section that ends above the reader
/// is measured from its bottom, because the reader reaches it there.
#[derive(Clone, Copy)]
pub(super) struct Band {
    from: f64,
    to: f64,
    bottom: bool,
}

/// How far a row's top is from the next row's top.
#[derive(Clone, Copy, Default)]
struct Extent {
    /// Nothing before the row's first measurement.
    size: Option<f64>,
    /// Whether the size is from the row as it is now, and no more than an estimate otherwise.
    fresh: bool,
    /// Whether the reader has seen the row at this size. A row that comes into the scene with
    /// an estimate has to be measured first.
    seen: bool,
}

/// What a list knows of one section, which it keeps while the section is out of the scene.
#[derive(Clone)]
pub(super) struct Section {
    /// The section's own item when its rows were read.
    item: Value,
    pub(super) rows: Rc<Vec<Keyed>>,
    extents: Rc<Vec<Extent>>,
    estimate: f64,
    measured: bool,
    /// The space between two rows, where the Mac draws a separator. Layout adds it between a
    /// spacer and a row too.
    gap: f64,
    /// The parts of the section above its first row and below its last.
    lead: f64,
    tail: f64,
    /// The declaration of the node that holds the rows.
    card: u32,
    /// The rows in the scene, how many nodes each has, and the spacers above and below them.
    built: Range<usize>,
    nodes: Vec<usize>,
    spacers: [f64; 2],
}

struct Standing<'a>(&'a [Keyed]);
impl Kept for Standing<'_> {
    fn identity(&self, index: usize, key: &Value) -> Option<String> {
        let row = self.0.get(index)?;
        exact_core_eval::equivalent(&row.key, key).then(|| row.identity.clone())
    }
    fn stands(&self, index: usize, item: &Value) -> Option<usize> {
        let row = self.0.get(index)?;
        (row.own && rows::identical(&row.item, item)).then_some(row.bytes)
    }
    fn at(&self, index: usize) -> &str {
        &self.0[index].identity
    }
}

impl Section {
    fn new(item: &Value, card: u32, estimate: f64) -> Self {
        Self {
            item: item.clone(),
            rows: Default::default(),
            extents: Default::default(),
            estimate,
            measured: false,
            gap: 0.,
            lead: 0.,
            tail: 0.,
            card,
            built: 0..0,
            nodes: Vec::new(),
            spacers: [0.; 2],
        }
    }

    /// Take the rows that the section's loop has now. A row keeps its extent under its key.
    fn take(&mut self, found: Occurrences) {
        if found.keyed.is_empty() && found.len == self.rows.len() {
            return;
        }
        let known: BTreeMap<&str, Extent> = (self.rows.iter().zip(self.extents.iter()))
            .map(|(row, extent)| (row.identity.as_str(), *extent))
            .collect();
        let mut changed = found.keyed.into_iter().peekable();
        let (rows, extents): (Vec<_>, Vec<_>) = (0..found.len)
            .map(|i| match changed.next_if(|(at, _)| *at == i) {
                Some((_, row)) => {
                    let known = known.get(row.identity.as_str());
                    let extent = known.copied().unwrap_or_default();
                    (row, extent)
                }
                None => (self.rows[i].clone(), self.extents[i]),
            })
            .unzip();
        (self.rows, self.extents) = (Rc::new(rows), Rc::new(extents));
    }

    /// Every known height becomes an estimate.
    fn forget(&mut self) {
        let extents = Rc::make_mut(&mut self.extents).iter_mut();
        extents.for_each(|extent| extent.fresh = false);
    }

    /// The reader has not seen a row that only now comes into the scene, unless its height is
    /// known.
    fn enter(&mut self, scene: Option<&Self>) {
        let shown = scene.and_then(|scene| scene.rows.get(scene.built.clone()));
        let shown = shown.unwrap_or_default();
        let extents = Rc::make_mut(&mut self.extents);
        for row in self.built.clone() {
            let same = |old: &Keyed| old.identity == self.rows[row].identity;
            let extent = &mut extents[row];
            extent.seen &= extent.fresh || shown.iter().any(same);
        }
    }

    pub(super) fn position(&self, identity: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.identity == identity)
    }

    fn extent(&self, row: usize) -> f64 {
        self.extents[row].size.unwrap_or(self.estimate)
    }

    fn sum(&self, rows: Range<usize>) -> f64 {
        rows.map(|row| self.extent(row)).sum()
    }

    /// The top and bottom of a row below the section's top.
    pub(super) fn span(&self, row: usize) -> [f64; 2] {
        let top = self.lead + self.sum(0..row);
        [top, top + (self.extent(row) - self.gap).max(0.)]
    }

    pub(super) fn height(&self) -> f64 {
        self.lead + (self.sum(0..self.rows.len()) - self.gap).max(0.) + self.tail
    }

    fn sliced(&self) -> bool {
        self.rows.len() > WHOLE
    }

    /// The rows in a band, or the row nearest to it.
    fn slice(&self, band: Band) -> Range<usize> {
        if !self.sliced() {
            return 0..self.rows.len();
        }
        let base = if band.bottom { self.height() } else { 0. };
        self.row_at(base + band.from)..self.row_at(base + band.to) + 1
    }

    /// The row at a distance from the section's top, or the row nearest to it.
    fn row_at(&self, at: f64) -> usize {
        let (mut row, mut bottom) = (0, self.lead);
        while row + 1 < self.rows.len() {
            bottom += self.extent(row);
            if bottom > at {
                break;
            }
            row += 1;
        }
        row
    }

    fn wanted_spacers(&self) -> [f64; 2] {
        [0..self.built.start, self.built.end..self.rows.len()]
            .map(|rows| (self.sum(rows) - self.gap).max(0.))
    }

    /// Whether every row in the scene has been measured.
    fn settled(&self) -> bool {
        self.extents[self.built.clone()].iter().all(|e| e.fresh)
    }

    /// The nodes in the section's card, the spacers included.
    fn children<'a>(
        &self,
        core: &'a CoreSession,
        wrapper: SlotId,
    ) -> Option<(SlotId, SlotId, impl Iterator<Item = SlotId> + 'a)> {
        let root = core.collection(wrapper)?.iter().next()?;
        let mut parts = core.collection(root)?.iter();
        let card = parts.find(|id| core.declaration(*id) == Some(self.card))?;
        Some((root, card, core.collection(card)?.iter()))
    }

    /// The first node of a row in the scene.
    pub(super) fn slot(&self, core: &CoreSession, wrapper: SlotId, row: usize) -> Option<SlotId> {
        if !self.built.contains(&row) {
            return None;
        }
        let before = &self.nodes[..row - self.built.start];
        let at = usize::from(self.spacers[0] > 0.) + before.iter().sum::<usize>();
        let (.., mut nodes) = self.children(core, wrapper)?;
        (self.nodes[before.len()] > 0).then(|| nodes.nth(at))?
    }

    /// The section with the extents that layout gave the rows in the scene. A hidden row
    /// takes no space.
    fn measure(&self, core: &CoreSession, wrapper: SlotId) -> Option<Self> {
        let frame = |id| core.reader_frame(id).map(|f| f.map(f64::from));
        let (root, card, mut nodes) = self.children(core, wrapper)?;
        let origin = frame(root)?[1] + frame(card)?[1];
        let start = match self.spacers[0] > 0. {
            true => Some(frame(nodes.next()?)?),
            false => None,
        };
        let mut next = self.clone();
        let mut spans = Vec::with_capacity(self.nodes.len());
        let mut bottom = start.map(|[_, y, _, height]| y + height);
        for &count in &self.nodes {
            let mut top = None;
            for _ in 0..count {
                let [_, y, width, height] = frame(nodes.next()?)?;
                if width > 0. || height > 0. {
                    if let Some(above) = bottom {
                        next.gap = y - above;
                    }
                    top.get_or_insert(y);
                    bottom = Some(y + height);
                }
            }
            spans.push(top);
        }
        let extents = Rc::make_mut(&mut next.extents);
        let extent = |size| Extent {
            size: Some(size),
            fresh: true,
            seen: true,
        };
        let Some(mut bottom) = bottom else {
            extents[self.built.clone()].fill(extent(0.));
            return Some(next);
        };
        let mut below = bottom + next.gap;
        if self.spacers[1] > 0. {
            let [_, y, _, height] = frame(nodes.next()?)?;
            next.gap = y - bottom;
            (below, bottom) = (y, y + height);
        }
        let (mut total, mut shown) = (0., 0.);
        for (row, top) in self.built.clone().zip(spans).rev() {
            let size = top.map_or(0., |top| core::mem::replace(&mut below, top) - top);
            extents[row] = extent(size);
            total += size;
            shown += f64::from(u8::from(top.is_some()));
        }
        next.lead = origin + start.map_or(below, |[_, y, ..]| y);
        next.tail = frame(wrapper)?[3] - origin - bottom;
        if !next.measured && shown > 0. {
            next.measured = true;
            next.estimate = crate::vocab::float::ceil(total / shown * 64.) / 64.;
        }
        Some(next)
    }

    /// How far the rows in the view at `at` moved between two states of the section. After a
    /// measurement the first one that the reader has seen tells it. After an edit the one that
    /// moved least does, so a row that the edit carried away does not take the reader along. If
    /// all of them left, the reader stays at the same place of the section.
    fn moved(&self, after: &Self, at: f64, port: f64) -> f64 {
        if at < self.lead || self.rows.is_empty() {
            return 0.;
        }
        let (first, end) = (self.row_at(at), self.rows.len());
        let by = |old, new| after.span(new)[0] - self.span(old)[0];
        if Rc::ptr_eq(&self.rows, &after.rows) {
            let row = (first..end).find(|row| self.extents[*row].seen);
            return row.map_or(0., |row| by(row, row));
        }
        let kept = |old| Some(by(old, after.position(&self.rows[old].identity)?));
        let moved = (first..=self.row_at(at + port)).filter_map(kept);
        moved
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.)
    }
}

impl PreparedList {
    /// An edit can move the reader's row inside its section. Take the window there before the
    /// edit reaches the scene. Returns whether the window moved.
    pub(super) fn follow_section(
        &mut self,
        old: &List,
        realized: &Realized,
    ) -> Result<bool, IndexError> {
        let next = &mut self.next;
        let geometry = next.index.clone();
        let reading = next.read_section(&geometry.borrow(), next.offset);
        let (Some((row, at)), Some((port, ..))) = (reading, next.port) else {
            return Ok(false);
        };
        let fresh = |(child, _, fresh): &(Child, Option<usize>, Option<RenderedChild>)| {
            (*child == Child::Row(row)).then(|| fresh.as_ref()?.section.clone())?
        };
        let Some(after) = realized.children.iter().find_map(fresh) else {
            return Ok(false);
        };
        let by = next.moved_inside((row, at), port, Some(&after));
        if by == 0. {
            return Ok(false);
        }
        self.index_turn.get_or_insert_with(|| IndexTurn::arm(old));
        let mut index = geometry.borrow_mut();
        next.expect_height(&mut index, row, after.height())?;
        next.take_section(row, Some(after));
        next.placement.move_section(by);
        let offset = (next.offset + by).clamp(-index.leading(), index.max_offset(port));
        next.apply_anchor(placement::Restored::moved(offset, by));
        Ok(true)
    }
}

/// The sections of one list, by key. A list whose rows are no sections keeps none.
#[derive(Clone, Default)]
pub(super) struct Sections {
    grouped: bool,
    known: Rc<BTreeMap<Rc<str>, Rc<Section>>>,
}

impl Sections {
    pub(super) fn new(p: &Plan, list: NodesId) -> Self {
        Self {
            grouped: crate::lists::has_style(p, list),
            ..Self::default()
        }
    }

    pub(super) fn grouped(&self) -> bool {
        LINKED && self.grouped
    }

    pub(super) fn get(&self, key: &str) -> Option<&Rc<Section>> {
        LINKED.then(|| self.known.get(key))?
    }

    pub(super) fn put(&mut self, key: &str, section: Option<Section>) {
        if section.is_none() && self.get(key).is_none() {
            return;
        }
        let known = Rc::make_mut(&mut self.known);
        match section {
            Some(section) => known.insert(key.into(), Rc::new(section)),
            None => known.remove(key),
        };
    }

    pub(super) fn retain(&mut self, held: impl Fn(&str) -> bool) {
        if self.known.keys().any(|key| !held(key)) {
            Rc::make_mut(&mut self.known).retain(|key, _| held(key));
        }
    }

    /// The known heights in these sections become estimates.
    pub(super) fn forget(&mut self, changed: impl Fn(&str) -> bool) {
        let known = Rc::make_mut(&mut self.known).iter_mut();
        for (_, section) in known.filter(|(key, _)| changed(key)) {
            Rc::make_mut(section).forget();
        }
    }

    fn estimate(&self) -> f64 {
        let measured = self.known.values().find(|section| section.measured);
        measured.map_or(ROW, |section| section.estimate)
    }
}

/// The section that a window row's render meets.
pub(super) struct Slice<'a> {
    program: &'a rows::Program<'a>,
    previous: &'a Instances<Value>,
    item: &'a Value,
    known: Option<&'a Section>,
    estimate: f64,
    band: Band,
    /// A reveal looks for a key and builds no row.
    pub(super) keys_only: bool,
    pub(super) built: Option<Section>,
}

impl Slice<'_> {
    /// Render the wanted rows of the section's loop between their spacers.
    pub(super) fn render(
        &mut self,
        hook: &mut dyn exact_core_regions::template::Sole,
        site: &SoleSite,
        card: u32,
        p: &Plan,
        scope: &mut dyn Scope,
        writes: &LocalWrites<Value>,
        live: &mut Instances<Value>,
    ) -> Result<(Vec<Node<Value>>, usize), Trap> {
        let mut section = match self.known {
            Some(known) if known.card == card => known.clone(),
            _ => Section::new(self.item, card, self.estimate),
        };
        // A row that stays the same can still read the section's item.
        if !exact_core_eval::equivalent(&section.item, self.item) {
            section.item = self.item.clone();
            section.forget();
        }
        let kept = Standing(&section.rows);
        let found = self.program.occurrences(p, site.region, scope, &kept)?;
        section.take(found);
        if self.keys_only {
            self.built = Some(section);
            return Ok((Vec::new(), 0));
        }
        section.built = section.slice(self.band);
        section.spacers = section.wanted_spacers();
        let spacer = |n: usize| {
            let height = section.spacers[n];
            let key = format!("{}/gap/{n}", site.path);
            (height > 0.).then(|| nodes::spacer(key, height))
        };
        let mut nodes: Vec<_> = spacer(0).into_iter().collect();
        let mut counts = Vec::with_capacity(section.built.len());
        let mut bytes = 0;
        for index in section.built.clone() {
            let row = Occurrence {
                plan: p,
                depth: site.depth,
                at: (site.region, &site.path, &site.context),
                previous: self.previous,
                writes,
                keyed: &section.rows[index],
                index,
            };
            let links = &self.program.links;
            let row = (links.occurrence)(
                self.program.program,
                &row,
                scope,
                live,
                &mut Some(&mut *hook),
            )?;
            bytes += row.bytes;
            counts.push(row.nodes.len());
            nodes.extend(row.nodes);
        }
        nodes.extend(spacer(1));
        section.nodes = counts;
        self.built = Some(section);
        Ok((nodes, bytes))
    }
}

impl List {
    /// Whether a region repeats the rows in the card of one of this list's sections.
    pub(super) fn section_rows(p: &Plan, list: u32, region: u32) -> Option<u32> {
        let (outer, card) = crate::lists::section_rows(p, region)?;
        (outer == list).then_some(card)
    }

    pub(super) fn section(&self, row: usize) -> Option<&Section> {
        let key = self.get_row(row)?.identity.as_str();
        self.sections.get(key).map(Rc::as_ref)
    }

    /// The reader's port with a share of the window's lead, as `row` sees it.
    fn band(&self, row: usize, share: f64) -> Band {
        let index = self.index.borrow();
        let (at, port, lead) = match self.port {
            None => (0., OPENING, [0.; 2]),
            Some((port, ..)) if self.jump_buffer.is_some() => (self.offset, port, [0.25, 0.35]),
            Some((port, ..)) => (self.offset, port, self.lead_mult),
        };
        let top = index.prefix(row).unwrap_or(0.);
        let end = top + index.height(row).unwrap_or(0.);
        let bottom = end <= at;
        let base = if bottom { end } else { top };
        Band {
            from: at - lead[0] * share * port - base,
            to: at + port + lead[1] * share * port - base,
            bottom,
        }
    }

    pub(super) fn slice<'a>(
        &'a self,
        row: usize,
        program: &'a rows::Program<'a>,
        previous: &'a Instances<Value>,
    ) -> Option<Slice<'a>> {
        self.sections.grouped().then(|| Slice {
            program,
            previous,
            item: &self.row(row).item,
            known: self.section(row),
            estimate: self.sections.estimate(),
            band: self.band(row, 1.),
            keys_only: false,
            built: None,
        })
    }

    /// Whether the rows that a mounted section has in the scene still serve the reader. They
    /// stand until the reader has used half of the lead.
    pub(super) fn section_stands(&self, row: usize) -> bool {
        let Some(section) = self.section(row).filter(|s| s.sliced()) else {
            return true;
        };
        let within = |a: &Range<usize>, b: &Range<usize>| b.start <= a.start && a.end <= b.end;
        within(&section.slice(self.band(row, 0.5)), &section.built)
            && within(&section.built, &section.slice(self.band(row, 2.)))
            && section.spacers == section.wanted_spacers()
    }

    /// Keep what a render or a reveal read of a section.
    pub(super) fn take_section(&mut self, row: usize, section: Option<Section>) {
        if self.sections.grouped() {
            let key = self.row(row).identity.clone();
            self.sections.put(&key, section);
        }
    }

    /// Keep a render of a section that replaces what the `scene` has of it.
    pub(super) fn place_section(&mut self, row: usize, section: Option<Section>, scene: &Self) {
        let section = section.map(|mut section| {
            let known = scene.sections.get(&self.row(row).identity);
            section.enter(known.map(Rc::as_ref));
            section
        });
        self.take_section(row, section);
    }

    pub(super) fn drop_sections(&mut self) {
        let index = self.index.borrow();
        self.sections.retain(|key| index.position(key).is_some());
    }

    /// Learn the height of a section that is not in the scene, so that a reveal can reach a row in it.
    pub(super) fn expect_section(&mut self, row: usize, section: Section) {
        if !self.mounted_row_indices().any(|mounted| mounted == row) {
            let mut index = self.index.borrow_mut();
            let _ = self.expect_height(&mut index, row, section.height());
        }
        self.take_section(row, Some(section));
    }

    /// Take a section's height before layout measures it.
    fn expect_height(
        &self,
        index: &mut SizeIndex,
        row: usize,
        height: f64,
    ) -> Result<(), IndexError> {
        let token = index.measurement_token_at(row);
        let token = token.ok_or(IndexError::InvalidGeometry)?;
        index.set_measured_height_at(row, token, height).map(drop)
    }

    /// Whether layout measured these rows of the list and every row inside a mounted section.
    pub(super) fn rows_measured(&self, index: &SizeIndex, rows: Range<usize>) -> bool {
        index.range_measured(rows) && self.sections_measured()
    }

    /// The top and bottom of a row of the list, or of a row inside one of its sections.
    pub(super) fn span(
        &self,
        index: &SizeIndex,
        row: usize,
        inside: Option<(usize, &Section)>,
    ) -> Option<[f64; 2]> {
        let top = index.prefix(row)?;
        Some(match inside {
            Some((at, section)) => section.span(at).map(|edge| top + edge),
            None => [top, top + index.height(row)?],
        })
    }

    fn mounted_sections(&self) -> impl Iterator<Item = (usize, &Section)> {
        self.mounted_row_indices()
            .filter_map(|row| Some((row, self.section(row)?)))
    }

    pub(super) fn sections_stand(&self) -> bool {
        self.mounted_row_indices()
            .all(|row| self.section_stands(row))
    }

    pub(super) fn sections_measured(&self) -> bool {
        self.mounted_sections()
            .all(|(_, section)| section.settled())
    }

    /// Read a mounted section's rows. Returns the section's height with the spacers that its
    /// next render gives it.
    pub(super) fn measure_section(
        &mut self,
        core: &CoreSession,
        row: usize,
        wrapper: SlotId,
    ) -> Option<f64> {
        let section = self.section(row)?.measure(core, wrapper)?;
        let height = section.sliced().then(|| section.height());
        self.take_section(row, Some(section));
        height
    }

    /// The section at the reader's line and the reader's distance from its top. Every pass of
    /// one edit reads the same section. A reader at the start stays there.
    pub(super) fn read_section(&self, index: &SizeIndex, offset: f64) -> Option<(usize, f64)> {
        if !self.sections.grouped() || self.follow_anchor() || offset <= 0. {
            return None;
        }
        let row = match self.placement.shown {
            Some(_) => index.position(self.placement.section.as_ref()?)?,
            None => index.row_at(offset).ok()??,
        };
        self.section(row)?;
        Some((row, offset - index.prefix(row)?))
    }

    /// How far a later state of the section at the reader's line moved the rows there.
    pub(super) fn moved_inside(
        &self,
        (row, at): (usize, f64),
        port: f64,
        after: Option<&Section>,
    ) -> f64 {
        match (self.section(row), after) {
            (Some(before), Some(after)) => before.moved(after, at, port),
            _ => 0.,
        }
    }

    /// The stretches of the list where a mounted section has no rows in the scene.
    pub(super) fn unbuilt<'a>(
        &'a self,
        index: &'a SizeIndex,
    ) -> impl Iterator<Item = [f64; 2]> + 'a {
        let stretches = self.mounted_sections().flat_map(move |(row, section)| {
            let top = index.prefix(row).unwrap_or(0.) + section.lead;
            let edge = |row| top + section.sum(0..row);
            let (built, end) = (&section.built, section.rows.len());
            [[0, built.start], [built.end, end]].map(|rows| rows.map(edge))
        });
        stretches.filter(|[top, bottom]| top < bottom)
    }
}

//! A page as tiles (LLP 1172.023.007 D9): what each scroller moves is drawn once, into textures
//! that the window system then moves, so that a scroll draws only what comes near the screen.
use crate::{
    Corners, Group, Page, RasterKey, Renderer, Shape,
    lower::{Placed, UNCLIPPED, placed},
    render::{Cover, Pass},
};
use exact_gpu_device::{Frame, Handle, Size, TextureView};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

/// The most layers that a page is split into. One that needs more is a single layer, and a
/// scroll draws its tiles again.
const LAYERS: usize = 12;
/// How many tiles are drawn ahead of a scroll, and how many are kept behind it.
const AHEAD: i32 = 2;
const BEHIND: i32 = 1;
/// Tiles away from what shows are kept too, those shown last: as many screens' worth, or this
/// many pixels where that is more. A scroll back to one draws nothing, and makes none of its
/// pictures again.
const SPARE: i64 = 4;
const SPARE_PIXELS: i64 = 12 << 20;
/// The shortest side of a tile in device pixels, unless its layer shows less.
const SHORTEST: i32 = 128;
/// How far ahead of a scroll, in parts of the view, pictures are wanted.
const WANTED: f32 = 1.;
/// How many plans a tile on the screen shows what it did before while a picture is not there.
const PATIENCE: u8 = 3;

/// A part of the page that moves together: what one scroller holds, or what does not scroll
/// between two such parts. A page's layers are in paint order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerKey {
    /// The scroller's node, or 0.
    pub node: u32,
    /// How many layers of that node are below this one.
    pub nth: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub key: LayerKey,
    /// How far, in device pixels, the layer has moved right and down.
    pub offset: [i32; 2],
    /// The left, top, right and bottom of what shows of it, on the screen.
    pub clip: [i32; 4],
    /// How many of [`Page::apart`] it is over. It is under the views of the others.
    pub over: usize,
    /// A box on the screen whose corners cut it too. Those that are round have one radius.
    pub round: Option<Shape>,
    pub tiles: Vec<Tile>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// Its column and row, which it keeps while the layer keeps the size of its tiles.
    pub at: [i32; 2],
    /// Its left, top, right and bottom in the layer.
    pub edges: [i32; 4],
    /// Whether it shows nothing of what is behind it.
    pub opaque: bool,
    pub shows: Shows,
}

/// What a tile shows. A tile drawn again is in another texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Colour([u8; 3]),
    Drawn(Handle<TextureView>),
}

/// What a host does for one refresh.
#[derive(Debug, Default)]
pub struct Plan {
    /// To be submitted. The host calls [`Tiles::done`] with the number once the GPU has done it.
    pub frame: Option<(u64, Frame)>,
    /// To be shown now, the lowest first, over the page's background.
    pub layers: Vec<Layer>,
    /// Textures that no layer shows any longer. One may be drawn into again when the window
    /// system no longer reads it.
    pub free: Vec<Handle<TextureView>>,
    /// Pictures that a tile waits for, the nearest first. The host answers each with
    /// [`Tiles::give`], from any thread it likes.
    pub wanted: Vec<RasterKey>,
    /// Whether a tile on the screen has nothing to show yet.
    pub late: bool,
    /// Whether there is more to plan even when nothing is scrolled, shown or given.
    pub busy: bool,
}

/// What a tile was drawn from and as, and whether every picture was there.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    hash: u64,
    whole: bool,
    opaque: bool,
    edges: [i32; 4],
}

#[derive(Default)]
struct Kept {
    /// The page and places that `wants` was read from, and the hash of what they show here.
    read: u64,
    wants: u64,
    shown: Option<(Look, Shows)>,
    /// What the GPU draws for it now, and the number of that frame.
    drawing: Option<(u64, Look, Handle<TextureView>)>,
    waited: u8,
    /// The number of the last plan that it was near in.
    near: u64,
}

impl Kept {
    fn latest(&self) -> Option<Look> {
        let drawing = self.drawing.map(|(_, look, _)| look);
        drawing.or(self.shown.map(|(look, _)| look))
    }

    /// How many pixels it holds, if it shows all that it should and nothing is drawn for it.
    fn settled(&self) -> Option<i64> {
        let (look, shows) = self.shown.filter(|(look, _)| look.whole)?;
        let [left, top, right, bottom] = look.edges.map(i64::from);
        self.drawing.is_none().then_some(match shows {
            Shows::Colour(_) => 0,
            Shows::Drawn(_) => (right - left) * (bottom - top),
        })
    }
}

/// A run of the page's instances that move together.
struct Plane {
    key: LayerKey,
    /// The group of the scroller that moves it.
    scroller: Option<usize>,
    over: usize,
    instances: Range<u32>,
    chunks: Range<usize>,
    /// The box around what it draws.
    bounds: [f32; 4],
    /// The opaque colour behind all that shows of it.
    behind: Option<[u8; 3]>,
}

/// A column or a row of tiles.
struct Strip {
    at: i32,
    edges: [i32; 2],
    away: i32,
    near: bool,
    /// Whether what shows has moved on from it.
    passed: bool,
}

/// A tile that a plan looks at.
struct Cell {
    plane: usize,
    key: (LayerKey, [i32; 2]),
    edges: [i32; 4],
    /// How far it is from what shows of its layer, in device pixels.
    away: i32,
    /// Whether it is kept. A tile farther ahead only has its pictures made.
    near: bool,
}

/// Keeps a page as tiles, and draws those that show or soon will.
pub struct Tiles {
    renderer: Renderer,
    size: Size,
    background: Option<[u8; 3]>,
    planes: Vec<Plane>,
    /// The page's groups within their layers, where a layer's scroller moves and cuts nothing.
    groups: Vec<Group>,
    placed: Vec<Placed>,
    /// Counts the changes to the page and to `placed`.
    read: u64,
    kept: HashMap<(LayerKey, [i32; 2]), Kept>,
    /// How many plans were made.
    plans: u64,
    /// Where each layer was, and on each axis whether what shows last moved forward in it.
    moved: HashMap<LayerKey, ([i32; 2], [bool; 2])>,
    /// The number of the last frame planned, and of the last that the GPU has done.
    planned: u64,
    done: u64,
    /// Textures that the GPU draws into for no tile, with the number of the frame.
    leaving: Vec<(u64, Handle<TextureView>)>,
    free: Vec<Handle<TextureView>>,
}

/// What shows in `within` of a box in a group placed so. Empty when it ends before it starts.
fn shown(edges: [f32; 4], Placed { offset, clip, .. }: Placed, within: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| {
        let edge = edges[i] + offset[i % 2];
        match i {
            0 | 1 => edge.max(clip[i]).max(within[i]),
            _ => edge.min(clip[i]).min(within[i]),
        }
    })
}

fn is_empty([left, top, right, bottom]: [f32; 4]) -> bool {
    left >= right || top >= bottom
}

fn floats(edges: [i32; 4]) -> [f32; 4] {
    edges.map(|edge| edge as f32)
}

impl Tiles {
    pub fn new(renderer: Renderer) -> Self {
        Self {
            renderer,
            size: Size {
                width: 0,
                height: 0,
            },
            background: None,
            planes: vec![],
            groups: vec![],
            placed: vec![],
            read: 0,
            kept: HashMap::new(),
            plans: 0,
            moved: HashMap::new(),
            planned: 0,
            done: 0,
            leaving: vec![],
            free: vec![],
        }
    }

    /// Shows `page` from the next plan on. A tile that it does not change is not drawn again.
    /// Fails as [`Renderer::show`] does.
    pub fn show(&mut self, page: &Page) -> Result<(), String> {
        self.placed.clear();
        self.renderer.show(page)
    }

    /// The pixels of a picture, as [`RasterKey::resample`] makes them.
    pub fn give(&mut self, key: RasterKey, pixels: Vec<u8>) {
        self.renderer.give(key, pixels);
    }

    /// Takes back a plan's frame that was submitted, as [`Renderer::reuse`] does.
    pub fn reuse(&mut self, frame: Frame) {
        self.renderer.reuse(frame);
    }

    /// Says that the GPU has done the frame of this number, and those before it.
    pub fn done(&mut self, frame: u64) {
        self.done = self.done.max(frame);
    }

    /// What to draw and show for this refresh, over `background` or over what is behind the page.
    /// `scrolled` gives how far, in device pixels, a
    /// node's content has moved right and down. `target` gives a texture of a size to draw into,
    /// of the renderer's format.
    pub fn plan(
        &mut self,
        size: Size,
        background: Option<[u8; 3]>,
        scrolled: impl Fn(u32) -> [i32; 2],
        mut target: impl FnMut([u32; 2]) -> Handle<TextureView>,
    ) -> Plan {
        self.settle();
        let window = placed(&self.renderer.groups, &scrolled);
        self.split(size, background, &window, &scrolled);
        let mut cells = vec![];
        let mut layers: Vec<Layer> = (0..self.planes.len())
            .map(|plane| self.look(plane, &window, &mut cells))
            .collect();
        cells.sort_by_key(|cell| cell.away);
        self.evict(&cells);

        let mut plan = Plan::default();
        let mut passes = vec![];
        let mut needs = HashSet::new();
        for cell in &cells {
            if cell.near {
                self.read(cell);
            }
            let kept = self.kept.get(&cell.key);
            let latest = kept.and_then(Kept::latest);
            let wants = kept.map_or(0, |kept| kept.wants);
            let same = latest.is_some_and(|look| look.hash == wants);
            if same && latest.is_some_and(|look| look.whole) {
                continue;
            }
            let pictures = self.pictures(cell);
            let missing = pictures.iter().any(|key| !self.renderer.has(key));
            let shows = cell.away == 0;
            let waits = kept.is_none_or(|kept| {
                // A tile is drawn into one texture at a time, and without a picture only when it
                // has nothing better to show. One that does not show yet is work enough.
                let patient = kept.shown.is_some() && kept.waited < PATIENCE;
                kept.drawing.is_some()
                    || missing && (same || !shows || patient)
                    || !shows && !passes.is_empty()
            });
            if waits || missing {
                for picture in pictures {
                    if needs.insert(picture) && !self.renderer.has(&picture) {
                        plan.wanted.push(picture);
                    }
                }
            }
            let Some(kept) = self.kept.get_mut(&cell.key) else {
                continue;
            };
            if waits {
                kept.waited = kept.waited.saturating_add(1);
                plan.busy |= !missing || shows && !same;
                continue;
            }
            kept.waited = 0;
            let (sides, within, pass) = self.compose(cell);
            let look = Look {
                hash: wants,
                whole: !missing,
                opaque: pass.clear[3] == 255,
                edges: cell.edges,
            };
            let kept = self.kept.get_mut(&cell.key).expect("a tile that is kept");
            if pass.draws.is_empty() && look.opaque {
                let [red, green, blue, _] = pass.clear;
                let colour = Shows::Colour([red, green, blue]);
                if let Some((_, Shows::Drawn(view))) = kept.shown.replace((look, colour)) {
                    self.free.push(view);
                }
                continue;
            }
            let view = target(sides);
            kept.drawing = Some((self.planned + 1, look, view));
            passes.push((view, sides, within, pass));
        }

        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        if !passes.is_empty() {
            frame = self.renderer.begin();
            self.renderer.upload(&mut frame);
        }
        for (view, sides, within, pass) in passes {
            let sides = sides.map(|side| side as f32);
            self.renderer.encode(&mut frame, view, sides, &within, pass);
        }
        // A picture is in the tiles that show it from here on.
        self.renderer.forget(&mut frame, &needs);
        if !frame.commands.is_empty() {
            self.planned += 1;
            plan.frame = Some((self.planned, frame));
        }

        for cell in cells.iter().filter(|cell| cell.near) {
            let kept = &self.kept[&cell.key];
            plan.busy |= kept.drawing.is_some();
            match kept.shown {
                Some((look, shows)) => layers[cell.plane].tiles.push(Tile {
                    at: cell.key.1,
                    edges: look.edges,
                    opaque: look.opaque,
                    shows,
                }),
                None => plan.late |= cell.away == 0,
            }
        }
        plan.layers = layers;
        plan.free = std::mem::take(&mut self.free);
        plan
    }

    /// Takes in what the GPU has done.
    fn settle(&mut self) {
        for kept in self.kept.values_mut() {
            if let Some((_, look, view)) = kept.drawing.take_if(|(frame, ..)| *frame <= self.done)
                && let Some((_, Shows::Drawn(before))) =
                    kept.shown.replace((look, Shows::Drawn(view)))
            {
                self.free.push(before);
            }
        }
        self.leaving.retain(|(frame, view)| {
            let done = *frame <= self.done;
            if done {
                self.free.push(*view);
            }
            !done
        });
    }

    /// Splits a new page into its planes, and places what is in them.
    fn split(
        &mut self,
        size: Size,
        background: Option<[u8; 3]>,
        window: &[Placed],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) {
        let new = self.placed.is_empty() || self.size != size || self.background != background;
        if new {
            (self.size, self.background) = (size, background);
            self.planes = planes(&self.renderer, window);
            self.groups.clone_from(&self.renderer.groups);
            for group in self.planes.iter().filter_map(|plane| plane.scroller) {
                self.groups[group].clip = UNCLIPPED;
                self.groups[group].corners = Corners::default();
                self.groups[group].within = 0;
            }
        }
        let still: HashSet<u32> = self
            .planes
            .iter()
            .filter_map(|plane| Some(self.groups[plane.scroller?].node))
            .collect();
        let within = placed(&self.groups, |node| match still.contains(&node) {
            true => [0, 0],
            false => scrolled(node),
        });
        if new || within != self.placed {
            self.placed = within;
            self.read += 1;
            for index in 0..self.planes.len() {
                let behind = self.behind(index, window);
                let plane = &mut self.planes[index];
                plane.behind = behind;
                plane.bounds = self.renderer.chunks[plane.chunks.clone()]
                    .iter()
                    .map(|chunk| shown(chunk.bounds, self.placed[chunk.group], UNCLIPPED))
                    .filter(|bounds| !is_empty(*bounds))
                    .reduce(|a, b| {
                        std::array::from_fn(|i| match i {
                            0 | 1 => a[i].min(b[i]),
                            _ => a[i].max(b[i]),
                        })
                    })
                    .unwrap_or_default();
            }
        }
    }

    /// The colour behind all that shows of a plane, if it is one opaque colour.
    fn behind(&self, index: usize, window: &[Placed]) -> Option<[u8; 3]> {
        // A view that is between two planes can show anything.
        let over = self.planes[index].over;
        let first = self.planes.iter().position(|plane| plane.over == over)?;
        let below = &self.planes[first..index];
        let background = self.background.filter(|_| over == 0);
        let Some(scroller) = self.planes[index].scroller else {
            return background.filter(|_| below.is_empty());
        };
        // A colour in the tiles too would cover part of the border at the round corners.
        if window[scroller].round != 0 {
            return None;
        }
        let screen = [0., 0., self.size.width as f32, self.size.height as f32];
        let clip = shown(UNCLIPPED, window[scroller], screen);
        // What another scroller holds may move, there or away.
        let still = |cover: &Cover| {
            let mut planes = below.iter().filter(|plane| plane.scroller.is_none());
            planes.any(|plane| plane.instances.contains(&(cover.end - 1)))
        };
        let cover = self.renderer.covers.iter().rev().find(|cover| {
            still(cover)
                && window[cover.group].round == 0
                && shown(cover.edges, window[cover.group], clip) == clip
        });
        let (from, colour) = match cover {
            Some(cover) => (cover.end, cover.colour),
            None => (0, background?),
        };
        let clear = below.iter().all(|plane| {
            let covered = plane.instances.end <= from;
            covered
                || match plane.scroller {
                    Some(other) => is_empty(shown(UNCLIPPED, window[other], clip)),
                    None => self.renderer.chunks[plane.chunks.clone()]
                        .iter()
                        .all(|chunk| {
                            chunk.instances.clone().filter(|at| *at >= from).all(|at| {
                                let edges = self.renderer.marks[at as usize].edges;
                                is_empty(shown(edges, window[chunk.group], clip))
                            })
                        }),
                }
        });
        clear.then_some(colour)
    }

    /// Where a plane shows, and the tiles of it that a plan looks at.
    fn look(&mut self, index: usize, window: &[Placed], cells: &mut Vec<Cell>) -> Layer {
        let plane = &self.planes[index];
        let screen = [self.size.width, self.size.height].map(|side| side as i32);
        let [mut offset, mut from] = [[0; 2]; 2];
        let mut clip = [0, 0, screen[0], screen[1]];
        let mut round = None;
        if let Some(scroller) = plane.scroller {
            let Placed {
                offset: by,
                clip: of,
                round: at,
                ..
            } = window[scroller];
            round = (at != 0).then(|| Shape {
                edges: window[at].edges,
                corners: self.renderer.groups[at].corners,
            });
            offset = by.map(|by| by as i32);
            from = [of[0] as i32, of[1] as i32];
            clip = shown(UNCLIPPED, window[scroller], floats(clip)).map(|edge| edge as i32);
        }
        let layer = Layer {
            key: plane.key,
            offset,
            clip,
            over: plane.over,
            round,
            tiles: vec![],
        };
        if is_empty(floats(clip)) || is_empty(plane.bounds) {
            return layer;
        }
        let bounds = [
            plane.bounds[0].floor() as i32,
            plane.bounds[1].floor() as i32,
            plane.bounds[2].ceil() as i32,
            plane.bounds[3].ceil() as i32,
        ];
        let forward = {
            let (last, forward) = self.moved.entry(plane.key).or_insert((offset, [true; 2]));
            for axis in 0..2 {
                if offset[axis] != last[axis] {
                    forward[axis] = offset[axis] < last[axis];
                }
            }
            *last = offset;
            *forward
        };
        let axis = |axis: usize| {
            let view = [clip[axis] - offset[axis], clip[axis + 2] - offset[axis]];
            let long = view[1] - view[0];
            // A tile is as wide as the view, and as tall when its content does not scroll down.
            let divided = match plane.scroller {
                Some(_) => bounds[axis] < view[0] || bounds[axis + 2] > view[1],
                None => axis == 1,
            };
            let side = match divided {
                true => (long + 3) / 4,
                false => long,
            }
            .max(SHORTEST.min(long));
            let tile = |at: i32| (at - from[axis]).div_euclid(side);
            let content = tile(bounds[axis])..tile(bounds[axis + 2] - 1) + 1;
            let seen = tile(view[0])..tile(view[1] - 1) + 1;
            let ahead = (long as f32 * WANTED) as i32 / side;
            let [before, after] = match forward[axis] {
                true => [BEHIND, ahead.max(AHEAD)],
                false => [ahead.max(AHEAD), BEHIND],
            };
            let near = match forward[axis] {
                true => seen.start - BEHIND..seen.end + AHEAD,
                false => seen.start - AHEAD..seen.end + BEHIND,
            };
            let wanted = content.start.max(seen.start - before)..content.end.min(seen.end + after);
            let strip = |at: i32| {
                let start = from[axis] + at * side;
                Strip {
                    at,
                    edges: [start, start + side],
                    away: (view[0] - start - side).max(start - view[1]).max(-1) + 1,
                    near: near.contains(&at),
                    passed: match forward[axis] {
                        true => at < seen.start,
                        false => at >= seen.end,
                    },
                }
            };
            wanted.map(strip).collect::<Vec<_>>()
        };
        let columns = axis(0);
        for row in axis(1) {
            for column in &columns {
                let key = (plane.key, [column.at, row.at]);
                // One that was passed is kept if it was drawn, and not drawn for being there.
                if (column.passed || row.passed) && !self.kept.contains_key(&key) {
                    continue;
                }
                let ([left, right], [top, bottom]) = (column.edges, row.edges);
                let mut edges = [left, top, right, bottom];
                if plane.scroller.is_none() {
                    edges = std::array::from_fn(|i| match i {
                        0 | 1 => edges[i].max(bounds[i]),
                        _ => edges[i].min(bounds[i]),
                    });
                }
                cells.push(Cell {
                    plane: index,
                    key,
                    edges,
                    away: row.away.max(column.away),
                    near: row.near && column.near,
                });
            }
        }
        layer
    }

    /// Lets go of the tiles that are not near what shows, but for the spare ones.
    fn evict(&mut self, cells: &[Cell]) {
        let near: HashSet<_> = cells
            .iter()
            .filter(|cell| cell.near)
            .map(|cell| cell.key)
            .collect();
        self.plans += 1;
        let layers: HashSet<_> = self.planes.iter().map(|plane| plane.key).collect();
        let mut away = vec![];
        for (key, kept) in &mut self.kept {
            if near.contains(key) {
                kept.near = self.plans;
            } else if let Some(pixels) = kept.settled().filter(|_| layers.contains(&key.0)) {
                away.push((kept.near, *key, pixels));
            }
        }
        away.sort_unstable_by_key(|(near, key, _)| (std::cmp::Reverse(*near), key.1));
        let screen = i64::from(self.size.width) * i64::from(self.size.height);
        let mut room = (SPARE * screen).max(SPARE_PIXELS);
        let spare = away.into_iter().take_while(|(.., pixels)| {
            room -= pixels;
            room >= 0
        });
        let spare: HashSet<_> = spare.map(|(_, key, _)| key).collect();
        self.kept.retain(|key, kept| {
            let stays = near.contains(key) || spare.contains(key);
            if !stays {
                if let Some((_, Shows::Drawn(view))) = kept.shown {
                    self.free.push(view);
                }
                self.leaving
                    .extend(kept.drawing.map(|(frame, _, view)| (frame, view)));
            }
            stays
        });
        self.moved
            .retain(|key, _| self.planes.iter().any(|plane| plane.key == *key));
    }

    /// Hashes what a tile shows of the page, if the page or a place in it has changed.
    fn read(&mut self, cell: &Cell) {
        let kept = self.kept.entry(cell.key).or_default();
        if kept.read == self.read {
            return;
        }
        let plane = &self.planes[cell.plane];
        let tile = floats(cell.edges);
        let mut hash = DefaultHasher::new();
        (cell.edges, plane.behind).hash(&mut hash);
        for chunk in &self.renderer.chunks[plane.chunks.clone()] {
            let place = self.placed[chunk.group];
            if is_empty(shown(chunk.bounds, place, tile)) {
                continue;
            }
            for at in chunk.instances.clone() {
                let mark = &self.renderer.marks[at as usize];
                if !is_empty(shown(mark.edges, place, tile)) {
                    mark.hash.hash(&mut hash);
                    place.offset.map(f32::to_bits).hash(&mut hash);
                    shown(UNCLIPPED, place, tile)
                        .map(f32::to_bits)
                        .hash(&mut hash);
                    let mut at = place.round;
                    while at != 0 {
                        let Corners { x, y } = self.groups[at].corners;
                        let round = [self.placed[at].edges, x, y];
                        round.map(|part| part.map(f32::to_bits)).hash(&mut hash);
                        at = self.placed[at].next;
                    }
                }
            }
        }
        (kept.read, kept.wants) = (self.read, hash.finish());
    }

    /// The pictures that a tile shows.
    fn pictures(&self, cell: &Cell) -> Vec<RasterKey> {
        self.renderer.chunks[self.planes[cell.plane].chunks.clone()]
            .iter()
            .filter(|chunk| {
                chunk.picture().is_some()
                    && !is_empty(shown(
                        chunk.bounds,
                        self.placed[chunk.group],
                        floats(cell.edges),
                    ))
            })
            .filter_map(|chunk| chunk.picture())
            .collect()
    }

    /// A tile's size, the places of the groups in it, and what is drawn there.
    fn compose(&self, cell: &Cell) -> ([u32; 2], Vec<Placed>, Pass) {
        let [left, top, right, bottom] = cell.edges;
        let sides = [right - left, bottom - top].map(|side| side as u32);
        let by = [left as f32, top as f32];
        let within: Vec<Placed> = self
            .placed
            .iter()
            .map(|place| Placed {
                offset: std::array::from_fn(|i| place.offset[i] - by[i]),
                clip: std::array::from_fn(|i| place.clip[i] - by[i % 2]),
                edges: std::array::from_fn(|i| place.edges[i] - by[i % 2]),
                ..*place
            })
            .collect();
        let plane = &self.planes[cell.plane];
        let behind = plane
            .behind
            .map_or([0; 4], |[red, green, blue]| [red, green, blue, 255]);
        let pass = self.renderer.pass(
            sides.map(|side| side as f32),
            &within,
            plane.instances.clone(),
            behind,
        );
        (sides, within, pass)
    }
}

/// Whether the window system can cut a group's content as its clip and those around it do.
fn cuts_alike(groups: &[Group], window: &[Placed], group: usize) -> bool {
    let whole = |edges: [f32; 4]| edges.iter().all(|edge| edge.fract() == 0.);
    let Placed { clip, round, .. } = window[group];
    let Corners { x, y } = groups[round].corners;
    let radius = x.into_iter().fold(0., f32::max);
    whole(clip)
        && (round == 0 || whole(window[round].edges) && window[round].next == 0)
        && x == y
        && x.iter().all(|x| [0., radius].contains(x))
}

/// The outermost scroller that a group is in, if the window system can cut as it does.
fn scroller(groups: &[Group], window: &[Placed], mut group: usize) -> Option<usize> {
    let mut out = None;
    while group != 0 {
        if groups[group].scrolls {
            out = Some(group);
        }
        group = groups[group].within;
    }
    out.filter(|group| cuts_alike(groups, window, *group))
}

fn planes(renderer: &Renderer, window: &[Placed]) -> Vec<Plane> {
    let mut out: Vec<Plane> = vec![];
    for (at, chunk) in renderer.chunks.iter().enumerate() {
        let scroller = scroller(&renderer.groups, window, chunk.mover);
        match out.last_mut() {
            Some(last) if (last.scroller, last.over) == (scroller, chunk.over) => {
                last.chunks.end = at + 1;
                last.instances.end = chunk.instances.end;
            }
            _ => {
                let node = scroller.map_or(0, |group| renderer.groups[group].node);
                let nth = out.iter().filter(|plane| plane.key.node == node).count() as u32;
                out.push(Plane {
                    key: LayerKey { node, nth },
                    scroller,
                    over: chunk.over,
                    instances: chunk.instances.clone(),
                    chunks: at..at + 1,
                    bounds: [0.; 4],
                    behind: None,
                });
            }
        }
    }
    if out.len() > LAYERS {
        let mut whole: Vec<Plane> = vec![];
        for plane in out {
            let nth = whole.len() as u32;
            match whole.last_mut() {
                Some(last) if last.over == plane.over => {
                    last.instances.end = plane.instances.end;
                    last.chunks.end = plane.chunks.end;
                }
                _ => whole.push(Plane {
                    key: LayerKey { node: 0, nth },
                    scroller: None,
                    ..plane
                }),
            }
        }
        return whole;
    }
    out
}

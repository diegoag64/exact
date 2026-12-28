#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;
use std::sync::mpsc;
#[cfg(not(target_arch = "wasm32"))]
const RUN: usize = 2 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const SMALL: usize = 64 * 1024;
pub(crate) const MAX_FREE_CHUNKS: usize = 4;
#[cfg(not(target_arch = "wasm32"))]
const MAX_BYTES: u64 = (MAX_FREE_CHUNKS * RUN) as u64;
/// Retained copy-op scratch ceiling (8,192 ops ~= 320 KiB, well above 10% scattered
/// dirty ranges at 64,000 entities while dropping one-off spikes).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const MAX_OPS_CAPACITY: usize = 8_192;
/// One write of a run: the destination's index, its offset there and the bytes.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Write<'a> = (u32, u64, &'a [u8]);
/// Session-owned mapped chunks. A write is copied once, into a mapped chunk, and the
/// chunk's copies are recorded in the encoder of the passes that read them. A chunk
/// returns to the belt only after its copy completes, and chunks or scratch capacity
/// above the retained ceilings are dropped.
pub(crate) struct UploadBelt {
    free: Vec<wgpu::Buffer>,
    in_flight: usize,
    in_flight_bytes: u64,
    tx: mpsc::Sender<(wgpu::Buffer, bool)>,
    rx: mpsc::Receiver<(wgpu::Buffer, bool)>,
    /// Chunks whose copies are recorded and not submitted: a mapping waits for that.
    recorded: Vec<wgpu::Buffer>,
    /// A chunk's copies: source offset, destination, its offset and the length.
    ops: Vec<(u64, u32, u64, u64)>,
    #[cfg(debug_assertions)]
    pub stats: UploadStats,
}
#[cfg(debug_assertions)]
#[derive(Default)]
pub(crate) struct UploadStats {
    pub allocations: u64,
    #[cfg(not(target_arch = "wasm32"))]
    allocated_bytes: u64,
    /// Encoders submitted that held copies of a chunk, and whether the open one does.
    pub submissions: u64,
    open: bool,
    pub written: u64,
    pub excess: bool,
    pub unpacked: bool,
    pub keep_all: bool,
}
impl UploadBelt {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            free: vec![],
            in_flight: 0,
            in_flight_bytes: 0,
            tx,
            rx,
            recorded: vec![],
            ops: vec![],
            #[cfg(debug_assertions)]
            stats: UploadStats::default(),
        }
    }
    #[inline]
    fn keep_all(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.stats.keep_all
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }
    pub fn pending(&self) -> bool {
        self.in_flight > 0
    }
    pub fn reclaim(&mut self) {
        let keep = self.keep_all();
        for (buf, mapped) in self.rx.try_iter() {
            self.in_flight -= 1;
            self.in_flight_bytes -= buf.size();
            if mapped {
                if !keep && self.free.len() == MAX_FREE_CHUNKS {
                    self.free.remove(0);
                }
                self.free.push(buf);
            }
        }
        if !keep && self.free.len() > MAX_FREE_CHUNKS {
            self.free.truncate(MAX_FREE_CHUNKS);
        }
    }
    /// The browser binding reads the wasm slice directly; no JavaScript staging copy.
    #[cfg(target_arch = "wasm32")]
    pub fn write(&mut self, queue: &wgpu::Queue, target: &wgpu::Buffer, offset: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        #[cfg(debug_assertions)]
        for _ in 0..=u8::from(self.stats.excess) {
            queue.write_buffer(target, offset, bytes);
            self.stats.written += bytes.len() as u64;
        }
        #[cfg(not(debug_assertions))]
        queue.write_buffer(target, offset, bytes);
    }
    /// An idle mapped chunk that holds `len` bytes, or a new one, and whether it is
    /// mapped again after its copies. `available` is what the map budget has left.
    #[cfg(not(target_arch = "wasm32"))]
    fn chunk(
        &mut self,
        device: &wgpu::Device,
        len: usize,
        available: &mut u64,
    ) -> (wgpu::Buffer, bool) {
        let keep = self.keep_all();
        // A mapped allocation clears its whole range. Use a smaller class for
        // uniforms and allocate only the payload when no remap fits.
        let size = if len <= SMALL { SMALL } else { RUN } as u64;
        let idle = self
            .free
            .iter()
            .enumerate()
            .filter(|(_, b)| b.size() >= size)
            .min_by_key(|(_, b)| b.size())
            .map(|(i, _)| i);
        let buf = idle.map(|i| self.free.swap_remove(i)).unwrap_or_else(|| {
            let size = if size <= *available || keep {
                size
            } else {
                len as u64
            };
            #[cfg(debug_assertions)]
            {
                self.stats.allocations += 1;
                self.stats.allocated_bytes += size;
            }
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size,
                usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            })
        });
        // Borrow a large idle chunk for a small write, but leave room for
        // small maps if large chunks would consume the entire budget.
        let reuse = keep || (size <= *available && (buf.size() == size || buf.size() < *available));
        if reuse {
            *available = available.saturating_sub(buf.size());
        }
        (buf, reuse)
    }
    /// Copies a run of writes into mapped chunks and records their copies in
    /// `encoder`, in order. [`Self::submitted`] follows the encoder's submission.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn record<'a>(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        buffers: &BTreeMap<u32, wgpu::Buffer>,
        writes: impl Iterator<Item = Write<'a>> + Clone,
    ) {
        #[cfg(debug_assertions)]
        if self.stats.excess {
            self.stats.excess = false;
            self.record(device, encoder, buffers, writes.clone());
            self.stats.excess = true;
        }
        let mut left: usize = writes.clone().map(|(_, _, bytes)| bytes.len()).sum();
        if left == 0 {
            return;
        }
        self.reclaim();
        let mut available = MAX_BYTES.saturating_sub(self.in_flight_bytes);
        let (mut writes, mut rest) = (writes, None);
        while left > 0 {
            let len = left.min(RUN);
            let (buf, reuse) = self.chunk(device, len, &mut available);
            let mut view = buf
                .get_mapped_range_mut(..len as u64)
                .expect("belt owns mapped chunk");
            let mut used = 0;
            while used < len {
                let (target, offset, bytes): Write<'a> = rest
                    .take()
                    .or_else(|| writes.next())
                    .expect("a run holds the bytes counted");
                let take = bytes.len().min(len - used);
                view.slice(used..used + take)
                    .copy_from_slice(&bytes[..take]);
                match self.ops.last_mut() {
                    // Writes that meet in the buffer meet in the chunk too.
                    Some((_, to, at, size)) if *to == target && *at + *size == offset => {
                        *size += take as u64;
                    }
                    _ if take == 0 => {}
                    _ => self.ops.push((used as u64, target, offset, take as u64)),
                }
                used += take;
                if take < bytes.len() {
                    rest = Some((target, offset + take as u64, &bytes[take..]));
                }
            }
            drop(view);
            buf.unmap();
            for (from, target, offset, size) in self.ops.drain(..) {
                encoder.copy_buffer_to_buffer(&buf, from, &buffers[&target], offset, size);
            }
            #[cfg(debug_assertions)]
            {
                self.stats.written += len as u64;
                self.stats.open = true;
            }
            if reuse {
                self.in_flight += 1;
                self.in_flight_bytes += buf.size();
                self.recorded.push(buf);
            }
            left -= len;
        }
        if !self.keep_all() {
            // Retire idle chunks from an earlier workload before dropping a new size.
            while self.free.iter().map(wgpu::Buffer::size).sum::<u64>() > available {
                self.free.pop();
            }
            if self.ops.capacity() > MAX_OPS_CAPACITY {
                self.ops = Vec::new();
            }
            if self.free.capacity() > MAX_FREE_CHUNKS * 2 {
                self.free.shrink_to(MAX_FREE_CHUNKS);
            }
        }
    }
    /// Maps the recorded chunks again, once the submission holding their copies is made.
    pub fn submitted(&mut self) {
        #[cfg(debug_assertions)]
        {
            self.stats.submissions += u64::from(std::mem::take(&mut self.stats.open));
        }
        for buf in self.recorded.drain(..) {
            let (tx, ready) = (self.tx.clone(), buf.clone());
            buf.map_async(wgpu::MapMode::Write, .., move |result| {
                // A failed mapping belongs to a lost device; its chunk cannot be reused.
                let _ = tx.send((ready, result.is_ok()));
            });
        }
    }
    #[cfg(debug_assertions)]
    pub fn retained(&mut self) -> (usize, usize) {
        self.reclaim();
        (self.free.len() + self.in_flight, self.ops.capacity())
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;

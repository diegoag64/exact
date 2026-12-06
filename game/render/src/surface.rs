mod args;
mod input;
mod look;
pub(crate) mod performance;
mod render;
mod textures;
mod xr;

use crate::{
    perf::{Perf, Stamp},
    Feed,
};
use exact_game::{Clock, Data, Game, Sim, World};
use exact_gpu::{
    wgpu, AssetError, Frame, InputEvent, Lifecycle, Restore, Surface, SurfaceError, Value,
};
use render::observer;

/// Optional presentation executor. The default `()` links no executor code.
/// Implementations must use a discarding output whenever `seekable` is true.
pub trait Executor: Default {
    /// This executor needs the host's audio session when using live time.
    fn wants_audio(&self) -> bool {
        false
    }
    /// Clock ownership reaches the executor before any input.
    fn clock(&mut self, _seekable: bool) {}
    /// Aggregate visibility and interruption state, outside simulation state.
    fn suspend(&mut self, _suspended: bool) {}
    /// Called once after the simulation advances, including zero-size frames.
    fn sync(&mut self, _world: &World, _generation: u64, _playing: bool, _seekable: bool) {}
    /// Sync presentation with access to payloads that game callbacks cannot observe.
    fn sync_sim<G: Game>(&mut self, sim: &Sim<G>, playing: bool, seekable: bool) {
        self.sync(sim.world(), sim.generation(), playing, seekable);
    }
    /// Snapshot newly constructed definitions before a carry replaces dynamic state.
    fn before_restore(&mut self, _world: &World, _mode: Restore) {}
    /// Overlay fresh definitions only for a development carry.
    fn after_restore(&mut self, _world: &mut World, _mode: Restore) {}
    /// Specialized entity inspection supplied only by the linked executor.
    fn inspect(_world: &World, _entity: exact_game::Entity, pose: bool) -> Result<String, String> {
        if pose {
            Err("pose inspection requires game.assets: true".into())
        } else {
            Ok(String::new())
        }
    }
    /// Called synchronously on key/pointer down, within the browser's gesture.
    fn unlock(&mut self) {}
    /// The audio output's state for a performance snapshot; `None` without one.
    fn audio_state(&self) -> Option<&'static str> {
        None
    }
}
impl Executor for () {}

use crate::renderer::RETIRED_BUDGET;

/// One simulation and its lazily created GPU renderer, for an exact canvas.
/// Model assets upload during delivery; pipeline variants compile when first drawn.
pub struct WorldSurface<G: Game, P: Executor = (), const ASSETS: bool = false, H: crate::Hooks = ()>
{
    sim: Option<Sim<G>>,
    development_edits: bool,
    pending_restore: Option<(Vec<u8>, Restore)>,
    placed: crate::placed::Placements,
    refusal: Option<SurfaceError>,
    presentation: P,
    hooks: H,
    hook_clock: crate::hooks::HookClock,
    hook_poses: crate::hooks::Poses,
    /// The game's stage at the last two ticks seen (the tick, the one
    /// before, and that tick's): a headset frame draws between them as the
    /// world's transforms are drawn, so a stage the hands move is smooth.
    xr_stages: Option<(u64, exact_game::XrStage, exact_game::XrStage)>,
    gpu_timing: Option<crate::hooks::gpu_timing::GpuTiming>,
    /// What the last `render` encoded, for timing once the module submits it.
    encoded: Option<u64>,
    render: Option<(crate::renderer::RendererWithAssets<ASSETS>, Feed)>,
    format: Option<wgpu::TextureFormat>,
    payloads: textures::Payloads,
    device: bool,
    device_assets_invalidated: bool,
    storage_limit: u32,
    perf: Perf,
    ready_work: Option<crate::world::assets::Work>,
    trace: Option<crate::trace::Trace>,
    error: Option<SurfaceError>,
    dirty: bool,
    output_opaque: bool,
    frame_ready: bool,
    assets_dirty: bool,
    // Model revision preparation last saw: a `Game::present` cosmetic has no host delivery.
    models_seen: u64,
    asset_check: Option<(exact_game::WorldId, u64, u64)>,
    reported: bool,
    generation: u64,
    picture: (u64, bool), // `Sim::picture_generation` seen; true until its first frame.
    seekable: bool,
    audio_requested: bool,
    hidden: bool,
    interrupted: bool,
    look: look::Look<ASSETS>,
    rung: Option<crate::quality::Rung>,
    /// Drawing stopped at rest (`Game::render_idle`); the next live frame wakes the clock.
    resting: bool,
    /// The last frame asked for no next one: the canvas draws again only on a change.
    still: bool,
    poll_input: bool,
    draw_demand: Option<&'static str>,
    trace_picture: Option<Box<crate::world::IdlePicture>>,
    idle_picture: Option<crate::world::IdlePicture>,
    /// The tick the world was first seen idle at, while it stays idle.
    idle_tick: Option<u64>,
    /// The scene samples the renderer was made with (`Game::samples`).
    samples: Option<u32>,
    /// This frame's timing facts (`Surface::timing`), for the hooks' `FrameView.time`.
    timing: exact_gpu::FrameTiming,
    scheduled_cap: std::cell::Cell<u32>,
    /// Delivered textures a live renderer prepares later (`prepare_now`).
    waiting: std::collections::BTreeMap<String, exact_game::asset::TextureData>,
    /// Models a live preparation left for a later frame.
    held_back: bool,
    /// Texture uploads off the presenting thread, under the live clock.
    #[cfg(not(target_arch = "wasm32"))]
    uploads: Option<crate::models::Uploads>,
    /// The format an immersive session draws in, while one does (`xr`).
    xr_format: Option<wgpu::TextureFormat>,
    /// A session that drew in another format ended: the next renderer made
    /// for a new format delivers its textures again.
    xr_left: bool,
    /// How the last stereo frame drew (`Surface::xr_stereo_mode`).
    xr_mode: &'static str,
    /// The last stereo frame stands over the real room (`Surface::xr_passthrough`).
    xr_see_through: bool,
    /// The last stereo frame left its windows clear (`Surface::xr_windows`).
    xr_windowed: bool,
    /// What the last stereo frame drew of its world (`Surface::xr_tween`).
    xr_tween: Option<(u64, f32)>,
    /// Stereo frames drawn, for the one-time state line (`xr_state_line`).
    xr_frames: u64,
}
impl<G: Game, P: Executor, const ASSETS: bool, H: crate::Hooks> WorldSurface<G, P, ASSETS, H> {
    /// The renderer's counts for the last frame drawn (draws, instances,
    /// cumulative direct and stereo frames).
    pub fn frame_stats(&self) -> crate::Stats {
        self.perf.stats
    }
    /// Bake-owned development capability; production modules refuse live edits.
    #[doc(hidden)]
    pub fn development_edits(mut self, allowed: bool) -> Self {
        self.development_edits = allowed;
        self
    }
    fn check_primitive_assets(&mut self) -> Result<(), SurfaceError> {
        if ASSETS {
            return Ok(());
        }
        let Some(sim) = &self.sim else { return Ok(()) };
        let world = sim.world();
        let revision = (
            world.id(),
            world.revision::<exact_game::Mesh>(),
            world.revision::<exact_game::Sprite>(),
        );
        if self.asset_check.as_ref() == Some(&revision) {
            return Ok(());
        }
        if let Some((_, sprite)) = world.query::<&exact_game::Sprite>().iter().next() {
            return Err(SurfaceError(format!(
                "Sprite `{}` requires game.assets: true",
                sprite.texture
            )));
        }
        let missing = |name: &str| {
            SurfaceError(format!(
                "asset `{name}`: this module has no model support; declare game.assets"
            ))
        };
        if let Some(&name) = H::TEXTURES.first() {
            return Err(missing(name));
        }
        if let Some(name) = G::ASSETS.iter().copied().find(|name| {
            Some(*name) != G::LEVEL.map(|level| level.name) && !name.ends_with(".sound")
        }) {
            return Err(missing(name));
        }
        for (_, mesh) in world.query::<&exact_game::Mesh>().iter() {
            if let exact_game::Mesh::Asset(name) = mesh {
                return Err(missing(name));
            }
        }
        self.asset_check = Some(revision);
        Ok(())
    }
    fn storage_fits(&mut self, device: &wgpu::Device) -> bool {
        if self.storage_limit == 0 {
            self.storage_limit = device.limits().max_storage_buffers_per_shader_stage;
        }
        let needed = if ASSETS {
            crate::STORAGE_BINDINGS
        } else {
            crate::SCENE_STORAGE_BINDINGS
        };
        if self.storage_limit < needed {
            self.error = Some(SurfaceError(format!(
                "renderer needs {needed} vertex storage buffers; device grants {}",
                self.storage_limit
            )));
            return false;
        }
        true
    }
    fn commit_restore(&mut self, bytes: &[u8], mode: Restore) -> Result<(), String> {
        let sim = self.sim.as_mut().ok_or("world has not been bound")?;
        self.presentation.before_restore(sim.world(), mode);
        sim.restore_bound(bytes).map_err(|e| e.to_string())?;
        self.presentation.after_restore(sim.world_mut(), mode);
        self.placed
            .attachments
            .diagnostics
            .borrow_mut()
            .restored(sim.world());
        self.dirty = true;
        self.error = None;
        self.reported = false;
        self.restart_perf();
        Ok(())
    }
    fn restart_perf(&mut self) {
        self.perf.restart();
        if let Some(budget) = &mut self.hook_clock.budget {
            budget.reset_counters();
        }
        self.gpu_timing = None;
        if let Some(metrics) = self
            .render
            .as_mut()
            .and_then(|(renderer, _)| renderer.hook_metrics.as_mut())
        {
            metrics.disarm();
        }
    }
    fn frame_cap(&self) -> u32 {
        let game = self
            .sim
            .as_ref()
            .map_or(0, |sim| G::max_fps(sim.world(), sim.args()));
        exact_gpu::lower_cap(game, self.hooks.max_fps())
    }
    fn finish_restore(&mut self) {
        if self.sim.as_ref().is_some_and(|s| !s.is_loading()) {
            if let Some((bytes, mode)) = self.pending_restore.take() {
                if let Err(error) = self.commit_restore(&bytes, mode) {
                    self.refusal = Some(SurfaceError(format!(
                        "restore refused: {}",
                        error.strip_prefix("restore refused: ").unwrap_or(&error)
                    )));
                }
            }
        }
    }
    /// Sticky capacity refusal; also drained through the GPU Surface error seam.
    pub fn error(&self) -> Option<&SurfaceError> {
        self.error.as_ref()
    }
    /// What keeps the surface from showing its settled picture: the agent's
    /// `readyReasons`, empty when it is ready.
    pub fn ready_reasons(&self) -> Vec<String> {
        let Some(sim) = &self.sim else {
            return vec!["not bound".into()];
        };
        let mut reasons: Vec<String> =
            if ASSETS || exact_game::asset::delivers_without_models::<G>() {
                sim.asset_failures().map(str::to_owned).collect()
            } else {
                Vec::new()
            };
        if let Some(error) = &self.error {
            reasons.push(format!("render error: {}", error.0));
        }
        if !self.device {
            reasons.push("no device".into());
        }
        if sim.is_loading() {
            reasons.push("declared content pending".into());
        }
        if ASSETS && !sim.device_assets_ready() {
            reasons.push("device assets pending".into());
        }
        if self.ready_work.is_none() {
            reasons.push("first draw pending".into());
        }
        if H::ENABLED && self.hooks.needs().contains(crate::Needs::PENDING) {
            reasons.push(self.hooks.pending_reason().to_string());
        }
        if let Some(error) = self.hooks.error() {
            reasons.push(format!("render hook: {error}"));
        }
        reasons
    }
    /// An offscreen fixture's settled picture: `frame` rendered until
    /// [`ready_reasons`](Self::ready_reasons) is empty, at most `frames`
    /// times, rather than a fixed count of warm-up frames. A render hook
    /// whose pipelines fail validation never becomes ready, so a surface
    /// still not ready says why.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn settle(
        &mut self,
        gpu: &exact_gpu::Gpu,
        frame: &Frame,
        frames: u32,
    ) -> Result<exact_gpu::fixture::Pixels, String> {
        for _ in 0..frames {
            let (pixels, _) = exact_gpu::fixture::render(gpu, self, frame)?;
            if self.ready_reasons().is_empty() {
                return Ok(pixels);
            }
        }
        Err(format!(
            "not ready after {frames} frames: {}",
            self.ready_reasons().join("; ")
        ))
    }
}
impl<G: Game, P: Executor, const ASSETS: bool, H: crate::Hooks> Surface
    for WorldSurface<G, P, ASSETS, H>
{
    fn render_scale(&self) -> f32 {
        self.raster_scale()
    }
    fn max_fps(&self) -> u32 {
        let cap = self.frame_cap();
        if H::ENABLED && H::ALLOWANCE > 0 {
            self.scheduled_cap.set(cap);
        }
        cap
    }
    fn timing(&mut self, timing: &exact_gpu::FrameTiming) {
        self.timing = *timing;
    }
    fn size(&mut self, width: f32, height: f32) -> bool {
        self.look.points = (width, height);
        let framed = self
            .sim
            .as_mut()
            .is_some_and(|sim| sim.viewport(width, height));
        self.dirty |= framed;
        framed
    }
    fn retier(&mut self) -> bool {
        self.retier_rung()
    }
    fn clock(&mut self, seekable: bool) {
        if self.seekable != seekable {
            self.perf.submitted_live = None;
            if let Some(budget) = &mut self.hook_clock.budget {
                budget.reset_clock();
            }
        }
        self.seekable = seekable;
        if let Some(report) = &mut self.perf.reporting {
            if report.clock(seekable) {
                self.gpu_timing.iter_mut().for_each(|t| t.restart_window());
            }
        }
        self.resting = false;
        self.idle_tick = None;
        self.presentation.clock(seekable);
    }
    fn lifecycle(&mut self, event: Lifecycle) {
        match event {
            Lifecycle::Hidden => self.hidden = true,
            Lifecycle::Visible => self.hidden = false,
            Lifecycle::Interrupted => self.interrupted = true,
            Lifecycle::Resumed => self.interrupted = false,
            Lifecycle::Activated => {
                self.presentation.unlock();
                return;
            }
            _ => return,
        }
        self.presentation.suspend(self.hidden || self.interrupted);
        if matches!(event, Lifecycle::Hidden | Lifecycle::Interrupted) {
            self.perf.submitted_live = None;
        }
        self.hook_clock.reset();
    }
    fn arguments(&self) -> Vec<(&'static str, Value)> {
        self.surface_arguments()
    }
    fn bind(&mut self, values: &[Value], at_ms: Option<f64>) -> Result<(), SurfaceError> {
        self.bind_arguments(values, at_ms)?;
        if H::ENABLED && H::ALLOWANCE > 0 {
            if let Some(now) = at_ms {
                self.hook_clock
                    .budget
                    .get_or_insert_with(Box::default)
                    .bind(now);
            }
        }
        Ok(())
    }
    fn assets(&mut self) -> exact_gpu::AssetChanges {
        if !ASSETS {
            if self.error.is_none() {
                self.error = self.check_primitive_assets().err();
            }
            if self.error.is_some() || !exact_game::asset::delivers_without_models::<G>() {
                return exact_gpu::AssetChanges::default();
            }
        }
        self.hold_surface_assets();
        let requests = self.sim.as_mut().map_or_else(Vec::new, Sim::take_assets);
        let retired = self
            .sim
            .as_mut()
            .map_or_else(Vec::new, Sim::take_retired_assets);
        if ASSETS && !retired.is_empty() {
            // A reference disappearing (including a restore) retires host flights,
            // not device residency. A later arrival must still compare its digest.
            for name in &retired {
                self.placed.attachments.model_digests.remove(name);
            }
            if let Some((renderer, _feed)) = &mut self.render {
                for name in &retired {
                    renderer.retire_texture(name);
                    if let Some(model) = renderer.models.loaded.get_mut(name) {
                        model.active = false;
                    }
                }
                renderer.models.revision += 1;
            }
            self.assets_dirty = true;
            self.dirty = true;
        }
        if !ASSETS {
            return exact_gpu::AssetChanges { requests, retired };
        }
        exact_gpu::AssetChanges {
            retired: self.payloads.retire(retired),
            requests: self.payloads.request(requests),
        }
    }
    fn accepts_asset_update(&self, name: &str) -> bool {
        !G::TABLES.is_empty() && name == exact_game::asset::TABLE_ASSET
    }
    fn asset(&mut self, file: &str, bytes: Result<&[u8], AssetError>) {
        if ASSETS || exact_game::asset::delivers_without_models::<G>() {
            let name = if ASSETS {
                self.payloads.authored(file).to_owned()
            } else {
                file.to_owned()
            };
            let name = name.as_str();
            if let Some(sim) = &mut self.sim {
                match bytes {
                    Ok(bytes) => {
                        let result = sim.deliver_asset(
                            name,
                            exact_game::asset::Content::decode::<ASSETS>(name, bytes),
                        );
                        let accepted = result.is_ok();
                        if name == exact_game::asset::TABLE_ASSET {
                            if let Err(error) = result {
                                self.refusal = Some(SurfaceError(error));
                            }
                        }
                        if ASSETS && accepted && name.ends_with(".model") {
                            if let Some((_, model)) =
                                sim.presentation_models().find(|(n, _)| *n == name)
                            {
                                let digest = crate::models::model_digest(model);
                                self.placed
                                    .attachments
                                    .model_digests
                                    .insert(name.into(), digest);
                            }
                        }
                    }
                    // A game without a bake's family payloads still has its RGBA8 file.
                    Err(AssetError::Missing) if ASSETS && self.payloads.missing(file) => {}
                    Err(AssetError::Missing) => sim.asset_failed(name, "missing file"),
                    Err(AssetError::Failed(reason)) => sim.asset_failed(name, &reason),
                }
            }
        }
        self.assets_dirty = true;
        self.finish_restore();
        self.dirty = true;
    }
    fn prepare_assets(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) {
        // A host prepares before it renders: the renderer this makes is timed
        // under the host's clock, and its time counts in the next drawn frame.
        // In an immersive session the renderer is the session's format's.
        let format = self.xr_format.unwrap_or(format);
        // Back from a session in another format: its renderer is made again.
        if std::mem::take(&mut self.xr_left) && self.format.is_some_and(|f| f != format) {
            self.redeliver_textures();
        }
        if self.perf.rendering {
            return self.prepare_now(device, queue, format);
        }
        let timing = crate::perf::PipelineTiming::start(!self.seekable || self.perf.armed());
        self.prepare_now(device, queue, format);
        drop(timing);
        self.perf.keep_pipeline_time(self.seekable);
    }
    fn carry(&mut self) -> Result<Option<Vec<u8>>, SurfaceError> {
        self.sim
            .as_ref()
            .map(|sim| sim.save().map_err(|e| SurfaceError(e.to_string())))
            .transpose()
    }
    fn restore(&mut self, bytes: &[u8], mode: Restore) -> Result<(), String> {
        if self.sim.as_ref().is_some_and(Sim::is_loading) {
            self.pending_restore = Some((bytes.to_vec(), mode));
            return Ok(());
        }
        self.commit_restore(bytes, mode)
    }

    fn preparing(&self) -> bool {
        crate::hooks::budget::preparing(self.hooks.needs(), self.seekable)
    }
    fn device_ready(&mut self, features: wgpu::Features, _: wgpu::Limits) {
        if ASSETS {
            let family_changed = self.payloads.choose(features);
            if let Some(sim) = &mut self.sim {
                sim.defer_assets(true);
                // Loss already invalidated residency. Bytes delivered during adapter
                // backoff belong to the replacement and must survive its attachment,
                // unless the replacement fetches another texture family.
                if family_changed {
                    sim.take_textures();
                    self.waiting.clear();
                }
                if family_changed || (!self.device && !self.device_assets_invalidated) {
                    sim.invalidate_device_assets();
                }
            }
        }
        self.device_assets_invalidated = false;
        self.device = true;
    }
    fn device_lost(&mut self) -> bool {
        self.hooks.device_lost();
        self.hook_clock.reset();
        self.gpu_timing = None;
        self.look.retiered();
        for child in &mut self.placed.children {
            child.texture = None;
        }
        self.device = false;
        self.render = None;
        self.ready_work = None;
        // The replacement device's textures are delivered again.
        self.waiting.clear();
        self.held_back = false;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.uploads = None;
        }
        self.format = None;
        self.storage_limit = 0;
        if ASSETS && !self.device_assets_invalidated {
            if let Some(sim) = &mut self.sim {
                sim.invalidate_device_assets();
                self.device_assets_invalidated = true;
            }
        }
        self.assets_dirty = true;
        self.dirty = true;
        true
    }
    fn take_error(&mut self) -> Option<SurfaceError> {
        if let Some(refusal) = self.refusal.take() {
            return Some(refusal);
        }
        if self.reported {
            return None;
        }
        self.reported = self.error.is_some();
        self.error.clone()
    }
    fn render(
        &mut self,
        frame: &Frame,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) -> bool {
        // Read before rendering: the host sized this frame with it and hooks may change it.
        let scale = self.raster_scale();
        // Pipeline time a frame leaves unread (it stopped before encoding)
        // counts in this canvas's next drawn frame.
        self.perf.measure_frame = !frame.seekable || self.perf.armed();
        let timing = crate::perf::PipelineTiming::start(self.perf.measure_frame);
        self.perf.live = !frame.seekable;
        self.perf.rendering = true;
        let target = (target, format);
        let wants = self.render_frame(frame, device, queue, encoder, target, scale, None);
        // Natively the module draws an incomplete frame again (gpu/src/frame.rs);
        // the web's host draws only what the surface asks for.
        self.still = !wants && (cfg!(target_arch = "wasm32") || self.frame_ready);
        self.idle_picture = if self.poll_input && self.still {
            self.render
                .as_ref()
                .zip(self.sim.as_ref())
                .map(|((_, feed), sim)| feed.idle_picture(sim.world()))
        } else {
            None
        };
        self.perf.rendering = false;
        if self.encoded.is_some() && self.perf.reporting.is_some() {
            let samples = self.samples.unwrap_or(1);
            let cap = self.frame_cap();
            if let Some(report) = &mut self.perf.reporting {
                report.encoded(frame, &self.timing, scale, samples, self.perf.stats, cap);
            }
        }
        drop(timing);
        self.perf.keep_pipeline_time(frame.seekable);
        wants
    }
    fn render_xr(
        &mut self,
        frame: &Frame,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        views: &[exact_gpu::XrView],
        format: wgpu::TextureFormat,
    ) -> Option<bool> {
        let first = &views.first()?.target;
        // A host that draws only immersive frames need not announce them.
        if self.xr_format.is_none() {
            self.immersive_format(Some(format));
        }
        self.perf.measure_frame = false;
        self.perf.live = !frame.seekable;
        self.perf.rendering = true;
        // Each eye records and submits its own commands (`xr::encode_eyes`).
        let mut unused = device.create_command_encoder(&Default::default());
        let scale = self.raster_scale();
        let wants = self.render_frame(
            frame,
            device,
            queue,
            &mut unused,
            (first, format),
            scale,
            Some(xr::Immersive::Eyes(views)),
        );
        self.still = !wants;
        self.perf.rendering = false;
        Some(wants)
    }
    fn render_xr_stereo(
        &mut self,
        frame: &Frame,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        stereo: &exact_gpu::XrStereo,
        format: wgpu::TextureFormat,
    ) -> Option<bool> {
        if self.xr_format.is_none() {
            self.immersive_format(Some(format));
        }
        let target = stereo.array_view(format);
        self.perf.measure_frame = false;
        self.perf.live = !frame.seekable;
        self.perf.rendering = true;
        // Both eyes in one multiview pass where the device has it, else each
        // on its own (`xr::encode_stereo`); either submits its own commands.
        let mut unused = device.create_command_encoder(&Default::default());
        let before = (self.perf.stats.stereo_frames, self.perf.stats.direct_frames);
        let scale = self.raster_scale();
        let wants = self.render_frame(
            frame,
            device,
            queue,
            &mut unused,
            (&target, format),
            scale,
            Some(xr::Immersive::Stereo(stereo)),
        );
        let after = &self.perf.stats;
        self.xr_mode = xr::stereo_mode(
            after.stereo_frames > before.0,
            after.direct_frames > before.1,
            after.samples,
        );
        // What the host composes: over the room only when this frame was
        // drawn for it (a frame that drew nothing, or through an HDR image,
        // is opaque).
        self.xr_see_through = stereo.passthrough
            && after.direct_frames > before.1
            && (self.render.as_ref()).is_some_and(|(renderer, _)| renderer.saw_through());
        self.xr_windowed = after.direct_frames > before.1
            && (self.render.as_ref()).is_some_and(|(renderer, _)| renderer.windowed());
        self.xr_tween = (self.sim.as_ref()).map(|sim| (sim.world().tick(), sim.alpha()));
        self.still = !wants;
        self.perf.rendering = false;
        self.xr_frames += 1;
        // A second before the state line, read back what the GPU cull keeps.
        if self.xr_frames + 72 <= xr::XR_STATE_FRAME && self.xr_frames < xr::XR_STATE_FRAME {
            if let Some((renderer, _)) = &mut self.render {
                if self.xr_frames + 72 == xr::XR_STATE_FRAME {
                    renderer.count_culled(true);
                }
                // Finish a read the last frame started.
                let _ = renderer.culled();
            }
        }
        // A measurement's `xr-state-every-5s` (`xr-debug`): the state line
        // again every five seconds after the first, its cull counted for the
        // second before it.
        let again = self.xr_frames > xr::XR_STATE_FRAME
            && exact_gpu::debug_switch("xr-state-every-5s");
        let until = (360 - (self.xr_frames - xr::XR_STATE_FRAME.min(self.xr_frames)) % 360) % 360;
        if again && until == 72 {
            if let Some((renderer, _)) = &mut self.render {
                renderer.count_culled(true);
                let _ = renderer.culled();
            }
        }
        // Once, three seconds in (assets delivered, the world running): what
        // the headset's world holds, so a state problem shows in the log
        // without a picture.
        if self.xr_frames == xr::XR_STATE_FRAME || (again && until == 0) {
            eprintln!("{}", self.xr_state_line());
            #[cfg(not(target_arch = "wasm32"))]
            if let Some((renderer, _)) = &self.render {
                eprintln!(
                    "xr cull: {}",
                    renderer.cull.debug_read(
                        &renderer.device,
                        &renderer.queue,
                        &renderer.slot_list
                    )
                );
            }
            if let Some((renderer, _)) = &mut self.render {
                renderer.count_culled(false);
            }
        }
        Some(wants)
    }
    fn xr_stereo_mode(&self) -> &'static str {
        self.xr_mode
    }
    fn xr_passthrough(&self) -> bool {
        self.xr_see_through
    }
    fn xr_windows(&self) -> bool {
        self.xr_windowed
    }
    fn xr_tween(&self) -> Option<(u64, f32)> {
        self.xr_tween
    }
    fn xr_focus(&self) -> Option<[f32; 3]> {
        let sim = self.sim.as_ref()?;
        Some(G::xr_stage(sim.world(), sim.args()).position.to_array())
    }
    fn immersive(&mut self, format: Option<wgpu::TextureFormat>) {
        self.immersive_format(format);
    }
    fn frame_ready(&self) -> bool {
        self.frame_ready
    }
    // A restarted or restored world is a new picture: its canvas's
    // `presented` waits for a frame of it.
    fn generation(&self) -> u64 {
        self.sim.as_ref().map_or(0, Sim::generation)
    }
    fn submitted(&mut self) {
        self.frame_submitted();
    }
    fn advance(&mut self, frame: &Frame, _: &wgpu::Device, _: &wgpu::Queue) {
        self.advance_frame(frame);
    }
    fn children_mode(&self) -> exact_gpu::ChildrenMode {
        if self.sim.as_ref().is_some_and(|sim| {
            sim.world()
                .query::<&exact_game::Placed>()
                .iter()
                .next()
                .is_some()
        }) {
            exact_gpu::ChildrenMode::Each
        } else {
            exact_gpu::ChildrenMode::Overlay
        }
    }
    fn child(
        &mut self,
        index: usize,
        name: &str,
        texture: Option<&wgpu::TextureView>,
        frame: [f32; 4],
    ) {
        self.placed.child(index, name, texture, frame);
        self.dirty = true;
    }
    fn placement(&self, index: usize) -> Option<exact_gpu::Placement> {
        self.placed.placement(index)
    }
    fn srgb_target(&self) -> bool {
        matches!(G::SAMPLES, exact_game::SceneSamples::One)
    }
    fn high_dynamic_range(&self) -> bool {
        G::HIGH_DYNAMIC_RANGE
    }
    fn opaque(&self) -> bool {
        self.output_opaque
    }
    fn wants_input(&self) -> bool {
        true
    }
    fn wants_pads(&self) -> bool {
        self.sim.as_ref().is_some_and(Sim::reads_pads)
    }
    fn input(&mut self, event: &InputEvent) {
        self.queue_input(event);
    }
    fn finish_draw_trace(&mut self, traced: bool) -> Option<u64> {
        self.remember_traced_picture(traced);
        self.sim
            .as_mut()
            .and_then(Sim::take_consumed_sensor_samples)
    }
    fn draw_reasons(&self, input_poll: bool, record: &mut dyn FnMut(&str)) {
        self.describe_draw(input_poll, record);
    }
    fn poll_input_before_draw(&mut self) {
        self.poll_input = true;
    }
    fn input_pending(&self) -> bool {
        self.sim().is_some_and(|s| {
            self.poll_input && self.still && !G::paused(s.args()) && s.input_pending()
        })
    }
    fn redraw_for_input(&mut self, now_ms: f64, period_ms: f64) -> std::task::Poll<bool> {
        self.tick_resting_input(now_ms, period_ms)
    }
    fn set_performance_reporting(&mut self, enabled: bool) {
        // A reader's timing goes with it; the agent's starts the next window fresh.
        if !enabled && !self.perf.armed() {
            self.gpu_timing = None;
        }
        self.gpu_timing.iter_mut().for_each(|t| t.restart_window());
        if enabled {
            self.perf
                .reporting
                .get_or_insert_with(Default::default)
                .clock(self.seekable);
        } else {
            self.perf.reporting = None;
        }
    }
    fn take_performance(&mut self, now_ms: f64) -> Option<String> {
        if self.perf.reporting.as_mut()?.clock(self.seekable) {
            self.gpu_timing.iter_mut().for_each(|t| t.restart_window());
        }
        let gpu = match (&mut self.gpu_timing, &self.render) {
            (Some(timing), Some((r, _))) => timing.snapshot(&r.device, &r.queue),
            _ => None,
        };
        let live = performance::Live {
            thermal: self.timing.thermal_state,
            quality: self.rung.map(|rung| rung.level.keyword()),
            max_fps: self.frame_cap(),
            idle: self.still,
            audio: performance::audio(self.presentation.audio_state(), self.interrupted),
            memory: (self.render.as_ref())
                .map(|(renderer, _)| (renderer.texture_bytes(), renderer.mesh_buffer_bytes())),
            gpu,
        };
        self.perf.reporting.as_mut()?.take(now_ms, &live)
    }
    fn published(&mut self) -> Option<String> {
        self.sim.as_mut().and_then(Sim::take_published)
    }
    fn messages(&mut self) -> Vec<String> {
        let mut messages = self.sim.as_mut().map_or_else(Vec::new, Sim::take_messages);
        if !self.seekable && !self.audio_requested && self.presentation.wants_audio() {
            messages.push("exact:audio".into());
            self.audio_requested = true;
        }
        messages
    }
    fn agent(&mut self, request: &str) -> Option<String> {
        self.reported = false;
        if let Some(reply) = self.look(request) {
            return Some(reply);
        }
        let sim = self.sim.as_mut()?;
        match crate::trace::request(request) {
            Ok(Some(crate::trace::Request::Arm { entity, frames })) => {
                return Some(
                    match crate::trace::Trace::new(sim.world(), &entity, frames) {
                        Ok(trace) => {
                            self.trace = Some(trace);
                            "{\"trace\":\"armed\"}".into()
                        }
                        Err(e) => {
                            format!("{{\"error\":{}}}", exact_game::json::to_string(&e).unwrap())
                        }
                    },
                );
            }
            Ok(Some(crate::trace::Request::Read)) => {
                return Some(
                    self.trace
                        .take()
                        .map_or_else(|| "{\"error\":\"trace is not armed\"}".into(), |t| t.read()),
                );
            }
            Ok(Some(crate::trace::Request::Stop)) => {
                self.trace = None;
                return Some("{\"trace\":\"stopped\"}".into());
            }
            Err(e) => {
                return Some(format!(
                    "{{\"error\":{}}}",
                    exact_game::json::to_string(&e.to_string()).unwrap()
                ))
            }
            Ok(None) => {}
        }
        let measure = (self.seekable && self.perf.armed()).then_some(Clock::Seekable);
        let mut reply = sim.agent_observed(
            request,
            observer(
                &mut self.render,
                &mut self.placed,
                &mut self.perf,
                &mut self.trace,
                &mut self.error,
                &mut self.hook_poses,
                measure,
                None,
            ),
            P::inspect,
        );
        self.look.tell_into(request, &mut reply);
        if H::ENABLED {
            #[derive(Default, exact_game::Data)]
            struct Operation {
                op: String,
            }
            if exact_game::json::from_str::<Operation>(request).is_ok_and(|q| q.op == "tree")
                && reply.ends_with('}')
            {
                reply.pop();
                reply.push_str(&format!(
                    ",\"renderHooks\":{}}}",
                    crate::hooks::metrics::stages(self.hooks.needs())
                ));
            }
        }
        if self.render.is_none() {
            if let Err(error) = if ASSETS {
                self.placed.feed(sim.world())
            } else {
                self.placed.feed_primitive(sim.world())
            } {
                self.error = Some(SurfaceError(error.to_string()));
            }
            #[derive(Default, exact_game::Data)]
            struct Size {
                width: f32,
                height: f32,
            }
            if let Ok(size) = exact_game::json::from_str::<Size>(request) {
                if self.error.is_none() && size.width > 0. && size.height > 0. {
                    self.placed
                        .headless(exact_game::Vec2::new(size.width, size.height), sim.alpha());
                }
            }
        }
        self.placed.status(sim.world(), request, &mut reply);
        // Engine world-state replies have this fixed suffix. Parse the reply using
        // its own Data decoder to distinguish state from tree/error/entity replies.
        let state = world_state(&reply);
        if state {
            let perf_request = crate::perf::PerfRequest::parse(request).ok();
            if let Some(r) = &perf_request {
                if r.perf || r.perf_reset {
                    crate::perf::measure_spans(sim, r.perf_reset);
                }
                // A reader's timing keeps no samples to report percentiles
                // from: arming or resetting perf replaces it at the next frame.
                if (r.perf || r.perf_reset) && self.gpu_timing.as_ref().is_some_and(|t| !t.armed())
                {
                    self.gpu_timing = None;
                }
                if r.perf_reset {
                    self.perf.reset();
                    if let Some(budget) = &mut self.hook_clock.budget {
                        budget.reset_counters();
                    }
                    if let Some(timing) = &mut self.gpu_timing {
                        timing.reset();
                    }
                } else if r.perf {
                    self.perf.arm();
                }
                if r.perf || r.perf_reset {
                    if let Some(metrics) = self
                        .render
                        .as_mut()
                        .and_then(|(r, _)| r.hook_metrics.as_mut())
                    {
                        metrics.arm(r.perf_reset);
                    }
                }
            }
            let (span_since, trace_export, reset) = perf_request
                .map_or((None, false, false), |r| {
                    (r.span_since, r.trace_export, r.perf_reset)
                });
            reply.truncate(reply.len() - 2);
            reply.push_str(if self.device {
                ",\"device\":true"
            } else {
                ",\"device\":false"
            });
            let rung = self::render::frame_rung(
                self.rung,
                self.xr_format.is_some(),
                G::quality(sim.args()),
            );
            // Immersive frames leave the hooks out, their scale included.
            let hook = (self.hooks.render_scale()).filter(|_| self.xr_format.is_none());
            let game = G::render_scale(sim.args());
            crate::quality::row(rung, G::samples(sim.args()), game, hook, &mut reply);
            self.perf.append(&mut reply);
            reply.pop();
            reply.push_str(",\"tickSpans\":");
            reply.push_str(&sim.spans_json(span_since));
            reply.push('}');
            let trace_events = trace_export.then(|| sim.trace_events_json());
            let work = self
                .render
                .as_ref()
                .map_or_else(Default::default, |(r, _)| r.residency_work());
            let reasons = self.ready_reasons();
            let ready = reasons.is_empty();
            // Which payload family this device fetches, and what is resident.
            let textures = if ASSETS {
                let resident = self
                    .render
                    .as_ref()
                    .map_or_else(|| "null".into(), |(r, _)| r.texture_summary());
                format!(
                    ",\"textureFamily\":\"{}\",\"textures\":{resident}",
                    self.payloads.family.label()
                )
            } else {
                String::new()
            };
            // Whether forward shading runs in half precision (SHADER_F16).
            let half = self
                .render
                .as_ref()
                .map_or_else(|| "null".into(), |(r, _)| r.pipelines.half.to_string());
            // Whether culled draws start at their region (INDIRECT_FIRST_INSTANCE).
            let first_instance = self
                .render
                .as_ref()
                .map_or_else(|| "null".into(), |(r, _)| r.cull.first_instance.to_string());
            reply.push_str(&format!(",\"ready\":{ready},\"readyReasons\":{},\"gpu\":{{\"shaderF16\":{half},\"firstInstance\":{first_instance},\"storageBindings\":{},\"requiredStorageBindings\":{},\"beforeReady\":{},\"afterReady\":{}{textures},\"bufferScope\":\"model instances, skin and quad buffers; excludes vertex/index, primitive pages and slots\"}}",
                exact_game::json::to_string(&reasons).unwrap(), self.storage_limit, if ASSETS { crate::STORAGE_BINDINGS } else { crate::SCENE_STORAGE_BINDINGS },
                self.ready_work.unwrap_or(work).json(),
                self.ready_work.map_or_else(Default::default, |before| work.since(before)).json()));
            if H::ENABLED {
                crate::hooks::metrics::append_state(
                    self.render
                        .as_ref()
                        .and_then(|(r, _)| r.hook_metrics.as_deref()),
                    &mut reply,
                    &self.hooks,
                    self.hook_clock.budget.as_deref(),
                    reset,
                );
            }
            // Only the agent's armed timing is the agent's to report.
            if let Some(timing) = self.gpu_timing.as_mut().filter(|t| t.armed()) {
                if let Some((renderer, _)) = &self.render {
                    timing.poll(&renderer.device, &renderer.queue);
                }
                timing.append(&mut reply);
            }
            if let Some(events) = trace_events {
                let timing = self.gpu_timing.as_ref().filter(|t| t.armed());
                render::append_trace(&mut reply, events, timing);
            }
            reply.push_str("}}");
        }
        if let Some(error) = &self.error {
            reply.pop();
            reply.push_str(",\"renderError\":");
            reply.push_str(&exact_game::json::to_string(&error.0).unwrap());
            reply.push('}');
        }
        Some(reply)
    }
}
fn world_state(reply: &str) -> bool {
    use exact_game::Reader;
    let mut reader = exact_game::json::Decoder::new(reply);
    let parse = || -> Result<bool, exact_game::DataError> {
        reader.begin_struct()?;
        while let Some(field) = reader.field()? {
            if field == "world" {
                reader.begin_struct()?;
                while let Some(field) = reader.field()? {
                    if field == "hash" {
                        return Ok(true);
                    }
                    reader.skip()?;
                }
            } else {
                reader.skip()?;
            }
        }
        Ok(false)
    };
    // The input is produced by Sim, so malformed replies are never spliced.
    let mut parse = parse;
    parse().unwrap_or(false)
}

#[cfg(test)]
#[path = "surface_tests/lifecycle.rs"]
mod lifecycle_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "surface_tests.rs"]
mod tests;

#[cfg(test)]
mod budget_tests {
    use super::*;

    struct Empty;
    impl Game for Empty {
        type Args = ();
        const ID: &'static str = "budgeted-clock";
        fn setup(_: &mut World, _: &()) {}
        fn tick(_: &mut World, _: &exact_game::Input, _: &()) {}
    }

    #[derive(Default)]
    struct Hook;
    impl crate::Hooks for Hook {
        const ALLOWANCE: u32 = 64;
    }

    #[test]
    fn preparation_budget_starts_at_the_timed_bind() {
        let mut surface = WorldSurface::<Empty, (), false, Hook>::default();
        surface.bind(&[], Some(0.)).unwrap();
        surface.clock(true);
        let mut time = crate::HookTime::default();
        let budget = surface.hook_clock.budget.get_or_insert_with(Box::default);
        budget.frame(&mut time, 16., 64, None, None);
        assert_eq!(time.allowance, 64);
    }

    #[test]
    fn preparation_budget_restore_clears_overshoots() {
        let mut surface = WorldSurface::<Empty, (), false, Hook>::default();
        surface.bind(&[], None).unwrap();
        let save = surface.carry().unwrap().unwrap();
        let budget = surface.hook_clock.budget.get_or_insert_with(Box::default);
        budget.record(-2.);
        surface.restore(&save, Restore::Carry).unwrap();
        let mut json = String::new();
        surface.hook_clock.budget.unwrap().append(&mut json, 64);
        assert_eq!(json, r#"{"allowance":64,"overFrames":0,"overMs":0}"#);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "surface_tests/residency.rs"]
mod residency_tests;

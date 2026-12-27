//! One GPU of this machine, and a page drawn on it into bytes.
use exact_canonical::{CANONICAL_WGSL, Quad, Renderer, vertex_layout};
use exact_gpu_device::*;

#[path = "../../../../gpu/measurements/readback.rs"]
mod readback;

#[cfg(target_os = "macos")]
fn open() -> (exact_gpu_metal::MetalDevice, ShaderKey) {
    let target = exact_gpu_metal::target();
    let math = exact_gpu_manifest::MetalMathMode::Safe;
    let shader =
        exact_gpu_bake::bake_metal(CANONICAL_WGSL, &[vertex_layout()], target, math).unwrap();
    let mut device = exact_gpu_metal::MetalDevice::new(Capabilities::default()).unwrap();
    let key = shader.reflection.key;
    device.register_shaders(vec![shader]).unwrap();
    (device, key)
}

#[cfg(target_os = "linux")]
fn open() -> (exact_gpu_vulkan::VulkanDevice, ShaderKey) {
    let validator = std::env::var_os("EXACT_SPIRV_VAL").unwrap_or_else(|| "spirv-val".into());
    let validator = exact_gpu_bake::SpirvValidator::open(validator).unwrap();
    let shader =
        exact_gpu_bake::bake_vulkan(CANONICAL_WGSL, &[&[vertex_layout()]], &validator).unwrap();
    let key = shader.reflection.key;
    let bundle = exact_gpu_manifest::encode_vulkan_manifest(&[shader]).unwrap();
    // The executor admits only the bundle whose digest it was built with.
    let digest = exact_gpu_manifest::sha256(&bundle)
        .map(|b| format!("{b:02x}"))
        .concat();
    assert_eq!(
        include_str!("../vulkan.sha256").trim(),
        digest,
        "the shader changed; fix: write the digest on the right to canonical/checks/tests/vulkan.sha256"
    );
    let mut device = exact_gpu_vulkan::VulkanDevice::for_readback(Capabilities::default()).unwrap();
    eprintln!("drawing on {}", device.name());
    device.register_manifest(&bundle).unwrap();
    (device, key)
}

#[cfg(target_os = "macos")]
type Gpu = exact_gpu_metal::MetalDevice;
#[cfg(target_os = "linux")]
type Gpu = exact_gpu_vulkan::VulkanDevice;

pub struct Screen {
    device: Gpu,
    renderer: Renderer,
    /// Numbers textures and submissions, which are never used twice.
    next: u32,
}

impl Screen {
    pub fn open() -> Self {
        let (device, key) = open();
        Self {
            device,
            renderer: Renderer::new(key, Format::Rgba8Unorm, 1),
            next: 1,
        }
    }

    /// The page's pixels, as rows of red, green, blue and alpha.
    pub fn draw(&mut self, width: u32, height: u32, page: [u8; 3], quads: &[Quad]) -> Vec<u8> {
        let (texture, view) = (Handle::new(self.next, 1), Handle::new(self.next, 1));
        let size = Size { width, height };
        let mut frame = Frame {
            bytes: vec![],
            commands: vec![
                Command::CreateTexture(
                    texture,
                    TextureDesc {
                        size,
                        format: Format::Rgba8Unorm,
                        usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC,
                        samples: SampleCount::One,
                        layers: 0,
                    },
                ),
                Command::CreateTextureView(view, texture),
            ],
        };
        let mut submit = |frame: &Frame| {
            let id = SubmissionId(self.next.into());
            self.next += 1;
            readback::run(&mut self.device, id, frame)
        };
        submit(&frame);
        frame = self.renderer.draw(view, size, page, quads);
        frame
            .commands
            .push(Command::ReadTexture { texture, into: 1 });
        submit(&frame)
    }
}

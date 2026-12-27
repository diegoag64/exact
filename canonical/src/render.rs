use crate::Quad;
use exact_gpu_device::*;

pub const CANONICAL_WGSL: &str = include_str!("canonical.wgsl");

const STRIDE: u32 = 116;
const UNIFORM: u64 = 16;

pub fn vertex_layout() -> VertexLayout {
    let format = |location| match location {
        7 => VertexFormat::Unorm8x4,
        _ => VertexFormat::Float32x4,
    };
    VertexLayout {
        stride: u64::from(STRIDE),
        step: VertexStep::Instance,
        attributes: (0..8)
            .map(|location| VertexAttribute {
                format: format(location),
                offset: u64::from(location) * 16,
                location,
            })
            .collect(),
    }
}

impl Quad {
    fn write(&self, out: &mut Vec<u8>) {
        for part in [
            self.outer.edges,
            self.outer.corners.x,
            self.outer.corners.y,
            self.hole.edges,
            self.hole.corners.x,
            self.hole.corners.y,
            self.clip,
        ] {
            out.extend(part.iter().flat_map(|value| value.to_le_bytes()));
        }
        out.extend(self.colour);
    }
}

/// Draws quads into a texture view of one format. It owns the handles of each kind from
/// `first_handle` up, and submits nothing: the host submits the frames in order.
pub struct Renderer {
    key: ShaderKey,
    format: Format,
    first_handle: u32,
    /// The instance buffer's handle and how many quads it holds. A larger list takes a new
    /// buffer, because a destroyed handle cannot be used again.
    buffer: Option<(u32, u32)>,
    ready: bool,
}

fn append(frame: &mut Frame, bytes: &[u8]) -> ByteRange {
    let offset = frame.bytes.len() as u32;
    frame.bytes.extend_from_slice(bytes);
    ByteRange {
        offset,
        length: bytes.len() as u32,
    }
}

impl Renderer {
    /// `key` names [`CANONICAL_WGSL`] baked for the device.
    pub fn new(key: ShaderKey, format: Format, first_handle: u32) -> Self {
        Self {
            key,
            format,
            first_handle,
            buffer: None,
            ready: false,
        }
    }

    fn handle<K>(&self) -> Handle<K> {
        Handle::new(self.first_handle, 1)
    }

    /// The frame that clears `target` to `page`, an opaque colour, and draws `quads` over it.
    pub fn draw(
        &mut self,
        target: Handle<TextureView>,
        size: Size,
        page: [u8; 3],
        quads: &[Quad],
    ) -> Frame {
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        if !self.ready {
            self.create(&mut frame);
            self.ready = true;
        }
        let mut viewport = [0; UNIFORM as usize];
        viewport[..4].copy_from_slice(&(size.width as f32).to_le_bytes());
        viewport[4..8].copy_from_slice(&(size.height as f32).to_le_bytes());
        let bytes = append(&mut frame, &viewport);
        frame.commands.push(Command::WriteBuffer {
            buffer: self.handle(),
            offset: 0,
            bytes,
        });

        let count = quads.len() as u32;
        let instances = (count > 0).then(|| {
            let buffer = self.instances(&mut frame, count);
            let mut data = Vec::with_capacity(quads.len() * STRIDE as usize);
            quads.iter().for_each(|quad| quad.write(&mut data));
            let bytes = append(&mut frame, &data);
            frame.commands.push(Command::WriteBuffer {
                buffer,
                offset: 0,
                bytes,
            });
            buffer
        });

        let [red, green, blue] = page.map(|channel| Scalar::new(f32::from(channel) / 255.));
        frame.commands.push(Command::BeginRenderPass(PassDesc {
            colors: vec![ColorAttachment {
                view: target,
                resolve: None,
                load: ColorLoad::Clear([red, green, blue, Scalar::new(1.)]),
                store: Store::Store,
            }],
            depth: None,
            reads: vec![],
            pass: 0,
        }));
        if let Some(buffer) = instances {
            frame.commands.extend([
                Command::SetPipeline(self.handle()),
                Command::SetBindGroup(0, self.handle()),
                Command::SetVertexBuffer(0, buffer, 0, u64::from(count * STRIDE)),
                Command::Draw(
                    Span { start: 0, end: 4 },
                    Span {
                        start: 0,
                        end: count,
                    },
                ),
            ]);
        }
        frame.commands.push(Command::EndRenderPass);
        frame
    }

    /// The instance buffer, replaced by one twice as large as needed when it is too small.
    fn instances(&mut self, frame: &mut Frame, count: u32) -> Handle<Buffer> {
        if let Some((index, holds)) = self.buffer {
            if holds >= count {
                return Handle::new(index, 1);
            }
            frame
                .commands
                .push(Command::Destroy(Kind::Buffer, Handle::new(index, 1)));
        }
        // The uniform buffer has the first handle.
        let index = self.buffer.map_or(self.first_handle, |(index, _)| index) + 1;
        let holds = count.next_power_of_two().max(64);
        self.buffer = Some((index, holds));
        frame.commands.push(Command::CreateBuffer(
            Handle::new(index, 1),
            BufferDesc {
                size: u64::from(holds) * u64::from(STRIDE),
                usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
            },
        ));
        Handle::new(index, 1)
    }

    fn create(&self, frame: &mut Frame) {
        let vertex_entry = append(frame, b"vs_main");
        let fragment_entry = Some(append(frame, b"fs_main"));
        let over = BlendComponent {
            src: BlendFactor::One,
            dst: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOp::Add,
        };
        frame.commands.extend([
            Command::CreateBuffer(
                self.handle(),
                BufferDesc {
                    size: UNIFORM,
                    usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
                },
            ),
            Command::CreateBakedShaderModule(self.handle(), self.key, Capabilities::default()),
            Command::CreateBindGroupLayout(
                self.handle(),
                vec![BindingLayout {
                    binding: 0,
                    visibility: Stages::Vertex,
                    kind: BindingKind::Uniform,
                }],
            ),
            Command::CreatePipelineLayout(self.handle(), vec![self.handle()]),
            Command::CreateBindGroup(
                self.handle(),
                self.handle(),
                vec![Binding {
                    binding: 0,
                    resource: BindingResource::Buffer(self.handle(), 0, UNIFORM),
                }],
            ),
            Command::CreateRenderPipeline(
                self.handle(),
                PipelineDesc {
                    layout: self.handle(),
                    shader: self.handle(),
                    vertex_entry,
                    fragment_entry,
                    vertices: vec![vertex_layout()],
                    targets: vec![ColorTarget {
                        format: self.format,
                        blend: Some(BlendState {
                            color: over.clone(),
                            alpha: over,
                        }),
                        write_mask: 15,
                    }],
                    depth: None,
                    topology: Topology::TriangleStrip,
                    strip_index: None,
                    samples: SampleCount::One,
                    cull: Cull::None,
                    front: FrontFace::Ccw,
                },
            ),
        ]);
    }
}

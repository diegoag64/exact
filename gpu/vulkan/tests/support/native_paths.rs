//! Readbacks of the native paths that the reference executor refuses: texture heaps, block
//! copies and mesh pipelines.
use super::*;
use crate::{MeshProgram, MeshStage};

#[path = "mesh_words.rs"]
mod mesh_words;

fn h<K>(i: u32) -> Handle<K> {
    Handle::new(i, 1)
}

fn push(bytes: &mut Vec<u8>, data: &[u8]) -> ByteRange {
    let offset = bytes.len() as u32;
    bytes.extend_from_slice(data);
    ByteRange {
        offset,
        length: data.len() as u32,
    }
}

/// Runs a shader that replaces each of `points` by a texel of the textures it binds, and
/// returns the texels. One texture is bound as a volume and four as a heap. The frame first
/// creates each texture and runs `fill`.
fn read_points(
    caps: Capabilities,
    (wgsl, shader): (&str, BakedVulkanShader),
    textures: &[TextureDesc],
    points: &[[u32; 4]],
    fill: impl FnOnce(&mut Frame),
) -> Vec<[u8; 4]> {
    let (kind, resource) = match textures.len() {
        1 => (BindingKind::Texture3d, BindingResource::Texture(h(0))),
        _ => (
            BindingKind::TextureHeap,
            BindingResource::TextureHeap([h(0), h(1), h(2), h(3)]),
        ),
    };
    let mut frame = Frame {
        commands: vec![],
        bytes: vec![],
    };
    for (i, desc) in (0..).zip(textures) {
        frame.commands.extend([
            Command::CreateTexture(h(i), desc.clone()),
            Command::CreateTextureView(h(i), h(i)),
        ]);
    }
    fill(&mut frame);
    let source = push(&mut frame.bytes, wgsl.as_bytes());
    let entry = push(&mut frame.bytes, b"main");
    let input: Vec<u8> = points
        .as_flattened()
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let size = input.len() as u64;
    let bytes = push(&mut frame.bytes, &input);
    frame.commands.extend([
        Command::CreateBuffer(
            h(0),
            BufferDesc {
                size,
                usage: BufferUsage::STORAGE | BufferUsage::COPY_DST | BufferUsage::COPY_SRC,
            },
        ),
        Command::WriteBuffer {
            buffer: h(0),
            offset: 0,
            bytes,
        },
        Command::CreateShaderModule(h(0), source, Capabilities::default()),
        Command::CreateBindGroupLayout(
            h(0),
            [kind, BindingKind::StorageReadWrite]
                .into_iter()
                .zip(0..)
                .map(|(kind, binding)| BindingLayout {
                    binding,
                    visibility: Stages::Compute,
                    kind,
                })
                .collect(),
        ),
        Command::CreateBindGroup(
            h(0),
            h(0),
            vec![
                Binding {
                    binding: 0,
                    resource,
                },
                Binding {
                    binding: 1,
                    resource: BindingResource::Buffer(h(0), 0, size),
                },
            ],
        ),
        Command::CreatePipelineLayout(h(0), vec![h(0)]),
        Command::CreateComputePipeline(
            h(0),
            ComputePipelineDesc {
                layout: h(0),
                shader: h(0),
                entry,
            },
        ),
        Command::BeginComputePass(ComputePassDesc {
            reads: (0..textures.len() as u32).map(h).collect(),
            writes: vec![],
            pass: 0,
        }),
        Command::SetComputePipeline(h(0)),
        Command::SetComputeBindGroup(0, h(0)),
        Command::DispatchWorkgroups(points.len().div_ceil(64) as u32, 1, 1),
        Command::EndComputePass,
        Command::ReadBuffer {
            buffer: h(0),
            offset: 0,
            size,
            into: 1,
        },
    ]);
    let mut d = native(caps);
    d.register(vec![shader.clone()]).unwrap();
    d.submit(SubmissionId(1), &rewrite(&frame, &[(wgsl, shader)]));
    let deadline = Instant::now() + Duration::from_secs(30);
    let texels = 'read: loop {
        for reply in d.poll() {
            match reply.body {
                ReplyBody::BufferReadback { bytes, .. } => break 'read bytes,
                ReplyBody::Refused(r) => panic!("{r:?}"),
                _ => {}
            }
        }
        assert!(Instant::now() < deadline, "no readback of the points");
        std::thread::sleep(Duration::from_micros(100));
    };
    assert_clean(d, "points");
    texels
        .as_chunks::<16>()
        .0
        .iter()
        .map(|texel| {
            std::array::from_fn(|i| {
                let v = f32::from_le_bytes(texel.as_chunks::<4>().0[i]);
                (v * 255.).round() as u8
            })
        })
        .collect()
}

fn texture(width: u32, height: u32, format: Format) -> TextureDesc {
    TextureDesc {
        size: Size { width, height },
        format,
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
        samples: SampleCount::One,
        layers: 1,
    }
}

#[test]
#[ignore = "requires a Vulkan driver with sampled image indexing"]
fn a_texture_heap_reads_each_view_at_its_index() {
    let colors = [
        [10, 20, 30, 40],
        [50, 60, 70, 80],
        [90, 100, 110, 120],
        [130, 140, 150, 160],
    ];
    let order = [2, 0, 3, 1, 1, 3];
    let read = read_points(
        Capabilities::default(),
        baked_heap(),
        &std::array::from_fn::<_, 4, _>(|_| texture(1, 1, Format::Rgba8Unorm)),
        &order.map(|i| [i, 0, 0, 0]),
        |frame| {
            for (i, color) in (0..).zip(&colors) {
                let bytes = push(&mut frame.bytes, color);
                let area = Rect {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                };
                let write = Command::WriteTexture(h(i), area, bytes, 4, 0);
                frame.commands.push(write);
            }
        },
    );
    assert_eq!(read, order.map(|i| colors[i as usize]));
}

/// A BC4 block, or one half of a BC5 block, of one value.
fn flat(value: u8) -> [u8; 8] {
    [value, value, 0, 0, 0, 0, 0, 0]
}

#[test]
#[ignore = "requires a Vulkan driver with BC textures"]
fn block_copies_place_every_block() {
    // Two rows of 256 bytes, the least a block copy accepts.
    let bc4: Vec<[u8; 4]> = (0..64).map(|i| [5 + 3 * i, 0, 0, 255]).collect();
    let bc5: Vec<[u8; 4]> = (0..32).map(|i| [250 - 7 * i, 3 + 5 * i, 0, 255]).collect();
    let blocks4: Vec<u8> = bc4.iter().flat_map(|t| flat(t[0])).collect();
    let blocks5: Vec<u8> = bc5
        .iter()
        .flat_map(|t| [flat(t[0]), flat(t[1])])
        .flatten()
        .collect();
    let textures = [(128, Format::Bc4RUnorm), (64, Format::Bc5RgUnorm)]
        .map(|(width, format)| texture(width, 8, format));
    // The last texel of each block.
    let texels = |heap: u32, columns: u32| {
        (0..2 * columns).map(move |i| [heap, i % columns * 4 + 3, i / columns * 4 + 3, 0])
    };
    let points: Vec<_> = texels(0, 32).chain(texels(1, 16)).collect();
    let read = read_points(
        Capabilities::TEXTURE_COMPRESSION_BC,
        baked_heap(),
        &[textures.clone(), textures].concat(),
        &points,
        |frame| {
            for (i, blocks) in (0..4).zip([&blocks4, &blocks5].into_iter().cycle()) {
                let source = h(i + 1);
                let bytes = push(&mut frame.bytes, blocks);
                frame.commands.extend([
                    Command::CreateBuffer(
                        source,
                        BufferDesc {
                            size: blocks.len() as u64,
                            usage: BufferUsage::COPY_SRC | BufferUsage::COPY_DST,
                        },
                    ),
                    Command::WriteBuffer {
                        buffer: source,
                        offset: 0,
                        bytes,
                    },
                    Command::CopyBlocks {
                        source,
                        target: h(i),
                    },
                ]);
            }
        },
    );
    assert_eq!(read, [bc4, bc5].concat());
}

#[test]
#[ignore = "requires a Vulkan driver"]
fn a_volume_reads_each_slice_and_is_held_to_the_device_limits() {
    let volume = |layers| TextureDesc {
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING | TextureUsage::VOLUME,
        layers,
        ..texture(1, 1, Format::Rgba8Unorm)
    };
    let slices = [[10, 20, 30, 40], [50, 60, 70, 80], [90, 100, 110, 120]];
    let read = read_points(
        Capabilities::default(),
        baked_volume(),
        &[volume(3)],
        &[[0, 0, 2, 0], [0, 0, 0, 0], [0, 0, 1, 0]],
        |frame| {
            for (z, color) in (0..).zip(&slices) {
                let bytes = push(&mut frame.bytes, color);
                let area = Rect {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                };
                let write = Command::WriteTexture(h(0), area, bytes, 4, z);
                frame.commands.push(write);
            }
        },
    );
    assert_eq!(read, [slices[2], slices[0], slices[1]]);

    let mut d = native(Capabilities::default());
    let deepest = d.cx.properties.limits.max_image_dimension3_d;
    let frame = Frame {
        commands: vec![Command::CreateTexture(h(0), volume(deepest + 1))],
        bytes: vec![],
    };
    d.submit(SubmissionId(1), &frame);
    let replies = d.poll();
    assert!(
        matches!(&replies[..], [Reply { body: ReplyBody::Refused(r), .. }]
            if r.reason.contains("image limit")),
        "{replies:?}"
    );
    assert_clean(d, "volume limits");
}

/// Draws two triangles, a red one and then a green one: six vertices on the portable path,
/// or a mesh workgroup for each up to `grid`.
fn triangles(d: VulkanDevice, grid: u32) -> Vec<u8> {
    draw_triangles(d, grid, Command::DrawIndirect(h(0), 0))
        .into_iter()
        .find_map(|r| match r.body {
            ReplyBody::Readback { bytes, .. } => Some(bytes),
            _ => None,
        })
        .expect("the picture")
}

fn draw_triangles(mut d: VulkanDevice, grid: u32, draw: Command) -> Vec<Reply> {
    let (wgsl, shader) = baked_triangles();
    let mut bytes = vec![];
    let source = push(&mut bytes, wgsl.as_bytes());
    let vertex_entry = push(&mut bytes, b"mesh_triangles");
    let fragment_entry = push(&mut bytes, b"fs");
    let arguments: Vec<u8> = [6, 1, 0, 0, grid, 1, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let size = arguments.len() as u64;
    let arguments = push(&mut bytes, &arguments);
    let format = Format::Rgba8Unorm;
    let frame = Frame {
        commands: vec![
            Command::CreateTexture(
                h(0),
                TextureDesc {
                    size: Size {
                        width: 16,
                        height: 16,
                    },
                    format,
                    usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC,
                    samples: SampleCount::One,
                    layers: 0,
                },
            ),
            Command::CreateTextureView(h(0), h(0)),
            Command::CreateBuffer(
                h(0),
                BufferDesc {
                    size,
                    usage: BufferUsage::INDIRECT | BufferUsage::COPY_DST,
                },
            ),
            Command::WriteBuffer {
                buffer: h(0),
                offset: 0,
                bytes: arguments,
            },
            Command::CreateShaderModule(h(0), source, Capabilities::default()),
            Command::CreatePipelineLayout(h(0), vec![]),
            Command::CreateRenderPipeline(
                h(0),
                PipelineDesc {
                    layout: h(0),
                    shader: h(0),
                    vertex_entry,
                    fragment_entry: Some(fragment_entry),
                    vertices: vec![],
                    targets: vec![ColorTarget {
                        format,
                        blend: None,
                        write_mask: 15,
                    }],
                    depth: None,
                    topology: Topology::TriangleList,
                    strip_index: None,
                    samples: SampleCount::One,
                    cull: Cull::Back,
                    front: FrontFace::Ccw,
                },
            ),
            Command::BeginRenderPass(PassDesc {
                colors: vec![ColorAttachment {
                    view: h(0),
                    resolve: None,
                    load: ColorLoad::Clear([0., 0., 1., 1.].map(Scalar::new)),
                    store: Store::Store,
                }],
                depth: None,
                reads: vec![],
                pass: 0,
            }),
            Command::SetPipeline(h(0)),
            draw.clone(),
            Command::EndRenderPass,
            Command::ReadTexture {
                texture: h(0),
                into: 0,
            },
        ],
        bytes,
    };
    d.register(vec![shader.clone()]).unwrap();
    let id = SubmissionId(1);
    let frame = rewrite(&frame, &[(wgsl, shader)]);
    let replies = if matches!(draw, Command::DrawIndirect(_, 0)) {
        replay(&mut d, id, &frame)
    } else {
        d.submit(id, &frame);
        d.poll()
    };
    assert_clean(d, "mesh triangles");
    replies
}

#[test]
#[ignore = "requires a Vulkan driver with mesh shaders"]
fn a_mesh_draw_matches_the_portable_draw() {
    fn module(words: &[u32]) -> &'static [u8] {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        bytes.leak()
    }
    let program: &'static MeshProgram = Box::leak(Box::new(MeshProgram {
        vertex: "mesh_triangles",
        compute: None,
        task: None,
        mesh: MeshStage {
            spirv: module(mesh_words::MESH),
            local: [1; 3],
            grid: [2, 1, 1],
        },
        fragment: Some(module(mesh_words::FRAGMENT)),
        storage: None,
        grid_offset: 16,
        output_vertices: 3,
        output_primitives: 1,
        output_bytes: 96,
        payload_bytes: 0,
    }));
    let mesh = || {
        let validation = std::env::var_os("EXACT_VULKAN_VALIDATION").is_some();
        let adapter = VulkanAdapter::configured::<crate::presentation_mode::Plain>(
            validation,
            true,
            Capabilities::INDIRECT_FIRST_INSTANCE,
            None,
        )
        .unwrap();
        // Both modules pass `spirv-val`, and every grid submitted here is at most two.
        let d = adapter.select_mesh(program).unwrap().open().unwrap();
        assert!(d.mesh_enabled(), "NOT RUN: mesh shaders unavailable");
        d
    };
    let portable = triangles(native(Capabilities::INDIRECT_FIRST_INSTANCE), 0);
    let count = |picture: &[u8], color: [u8; 4]| {
        let texels = picture.as_chunks::<4>().0;
        texels.iter().filter(|t| **t == color).count()
    };
    let (red, green) = ([255, 0, 0, 255], [0, 255, 0, 255]);
    assert!(count(&portable, red) > 0 && count(&portable, green) > 0);
    assert!(triangles(mesh(), 2) == portable, "two mesh workgroups");
    let one = triangles(mesh(), 1);
    assert_eq!(count(&one, red), count(&portable, red));
    assert_eq!(count(&one, green), 0, "the grid gives the work");
    let vertices = Command::Draw(Span { start: 0, end: 6 }, Span { start: 0, end: 1 });
    for (draw, reason) in [
        (vertices, "mesh pipeline requires DrawIndirect"),
        // The arguments fit here, and the grid after them does not.
        (
            Command::DrawIndirect(h(0), 4),
            "mesh grid outside indirect buffer",
        ),
    ] {
        let replies = draw_triangles(mesh(), 2, draw);
        assert!(
            matches!(&replies[..], [Reply { body: ReplyBody::Refused(r), .. }]
                if r.command_index == 9 && r.reason == reason),
            "{replies:?}"
        );
    }
}

/// A shader whose SPIR-V needs a feature the device lacks is refused before the driver sees it.
#[test]
#[ignore = "requires a Vulkan driver"]
fn a_shader_beyond_the_device_features_is_refused_at_registration() {
    crate::model::select(Some(crate::model::Model::Minimum11));
    let mut d = native(Capabilities::default());
    crate::model::select(None);
    for (shader, feature) in [
        (baked_heap().1, "texture heap"),
        (baked_extended().1, "storage texture format"),
    ] {
        let refusal = d.register(vec![shader]).expect_err(feature);
        assert!(refusal.contains(feature), "{refusal}");
    }
    assert_clean(d, "refused registration");
}

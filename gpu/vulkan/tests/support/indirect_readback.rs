//! Compare indirect arguments with the same draw supplied inline on each executor.
use super::*;
use exact_gpu_device::Command::*;

fn draw(
    work: &Frame,
    native_draw: bool,
    shaders: &[(&str, BakedVulkanShader)],
    caps: Capabilities,
) -> Vec<u8> {
    let frame = rewrite(work, shaders);
    let key = frame
        .commands
        .iter()
        .find_map(|c| match c {
            CreateBakedShaderModule(_, k, _) => Some(*k),
            _ => None,
        })
        .unwrap();
    let (text, shader) = shaders
        .iter()
        .find(|(_, s)| s.reflection.key == key)
        .unwrap();
    let replies = if native_draw {
        let mut d = native(caps);
        d.register(vec![shader.clone()]).unwrap();
        let replies = replay(&mut d, SubmissionId(1), &frame);
        let mut messages = validation_messages(d);
        // Vulkan 1.2 promoted the extension that counted draws enable.
        messages.retain(|m| {
            !(m.contains("deprecated-extension") && m.contains("VK_KHR_draw_indirect_count"))
        });
        assert!(messages.is_empty(), "{}", messages.join("\n"));
        replies
    } else {
        let mut d = oracle(caps);
        d.register_shaders(vec![source(text, shader)]).unwrap();
        replay(&mut d, SubmissionId(1), &frame)
    };
    replies
        .into_iter()
        .find_map(|r| match r.body {
            ReplyBody::Readback { bytes, .. } => Some(bytes),
            _ => None,
        })
        .unwrap()
}

/// Whether a generated frame draws with indirect arguments.
pub(super) fn draws_indirect(name: &str) -> bool {
    name.starts_with("vertex ") && name.contains("indirect")
}

/// A generated vertex frame's indirect draw with its arguments inline: three vertices, one
/// instance, each from zero.
pub(super) fn inline(indirect: &Frame) -> Frame {
    let mut direct = indirect.clone();
    let args = direct
        .commands
        .iter_mut()
        .find(|c| matches!(c, DrawIndirect(..) | DrawIndexedIndirect(..)))
        .unwrap();
    let v = Span { start: 0, end: 3 };
    let i = Span { start: 0, end: 1 };
    *args = if matches!(args, DrawIndexedIndirect(..)) {
        DrawIndexed(v, 0, i)
    } else {
        Draw(v, i)
    };
    direct
}

#[test]
#[ignore = "requires sized robust index fetch and indirect first instance"]
fn indirect_arguments_match_the_equivalent_direct_draw() {
    // A device that cannot draw the fixtures compares nothing, which is not a pass.
    let d = VulkanDevice::new(Capabilities::INDIRECT_FIRST_INSTANCE)
        .unwrap_or_else(|reason| panic!("NOT RUN: indirect draws unavailable: {reason}"));
    let p = d.profile();
    assert!(
        p.robustness2 && p.maintenance5,
        "NOT RUN: sized robust index fetch unavailable (robustness2 and maintenance5): {p:?}"
    );
    same_adapter(&d, &oracle(Capabilities::INDIRECT_FIRST_INSTANCE));
    let shaders = baked();
    let mut failures = vec![];
    let mut compare = |name: &str, indirect: &Frame, direct: &Frame| {
        let mut baseline = None;
        for (label, native) in [("Vulkan", true), ("wgpu", false)] {
            let expected = draw(
                direct,
                native,
                &shaders,
                Capabilities::INDIRECT_FIRST_INSTANCE,
            );
            if let Some(ref other) = baseline {
                assert_eq!(&expected, other, "direct {name}");
            } else {
                baseline = Some(expected.clone());
            }
            let actual = draw(
                indirect,
                native,
                &shaders,
                Capabilities::INDIRECT_FIRST_INSTANCE,
            );
            assert_eq!(actual.len(), expected.len());
            let count = std::iter::zip(actual.as_chunks::<4>().0, expected.as_chunks::<4>().0)
                .filter(|(a, b)| a != b)
                .count();
            let delta = std::array::from_fn::<_, 4, _>(|i| {
                actual
                    .iter()
                    .zip(&expected)
                    .skip(i)
                    .step_by(4)
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap()
            });
            eprintln!(
                "{label} {name}: {count}/{} pixels differ, max RGBA {delta:?}",
                actual.len() / 4
            );
            if count > 0 {
                failures.push(format!("{label} {name}"));
            }
        }
    };
    let strip = fixtures::cases()
        .into_iter()
        .find(|c| c.name == "indexed indirect strip")
        .unwrap();
    let mut direct = strip.frames[0].clone();
    *direct
        .commands
        .iter_mut()
        .find(|c| matches!(c, DrawIndexedIndirect(..)))
        .unwrap() = strip.direct.unwrap();
    compare(strip.name, &strip.frames[0], &direct);
    let mut indirect = strip.frames[0].clone();
    for frame in [&mut indirect, &mut direct] {
        for cmd in &mut frame.commands {
            if let CreateTexture(_, desc) = cmd {
                desc.size = Size {
                    width: 1,
                    height: 1,
                };
            }
        }
    }
    compare("one-pixel indexed indirect strip", &indirect, &direct);
    // A control: the corpus's instanced quads, whose instance-step slot bounds the instance
    // count, drawn with the instance arguments of the cases below (one instance from zero).
    let quads = fixtures::cases()
        .into_iter()
        .find(|c| c.name == "indirect first instance")
        .unwrap();
    let mut indirect = quads.frames[0].clone();
    let words = |args: [u32; 4]| {
        args.into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<u8>>()
    };
    let at = indirect
        .bytes
        .windows(16)
        .rposition(|w| w == words([6, 50, 0, 50]))
        .unwrap();
    indirect.bytes[at..at + 16].copy_from_slice(&words([6, 1, 0, 0]));
    let mut direct = indirect.clone();
    *direct
        .commands
        .iter_mut()
        .find(|c| matches!(c, DrawIndirect(..)))
        .unwrap() = Draw(Span { start: 0, end: 6 }, Span { start: 0, end: 1 });
    compare(
        "instanced quads, one instance from zero",
        &indirect,
        &direct,
    );
    for g in device_frames::frames()
        .into_iter()
        .filter(|g| draws_indirect(&g.name))
    {
        compare(&g.name, &g.frame, &inline(&g.frame));
    }
    assert!(failures.is_empty(), "{failures:?}");
}

/// The named fixture with its indirect draw replaced by a counted one. The buffer holds
/// `records`, then the count.
fn counted(name: &str, records: &[&[u32]], count: u32, max: u32) -> Frame {
    let mut frame = fixtures::cases()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap()
        .frames
        .remove(0);
    let data: Vec<u8> = records
        .concat()
        .into_iter()
        .chain([count])
        .flat_map(u32::to_le_bytes)
        .collect();
    let range = ByteRange {
        offset: frame.bytes.len() as u32,
        length: data.len() as u32,
    };
    let size = data.len() as u64;
    frame.bytes.extend(data);
    let mut args = None;
    for c in &mut frame.commands {
        *c = match c {
            DrawIndirect(h, 0) => MultiDrawIndirectCount(*h, 0, *h, size - 4, max),
            DrawIndexedIndirect(h, 0) => MultiDrawIndexedIndirectCount(*h, 0, *h, size - 4, max),
            _ => continue,
        };
        if let MultiDrawIndirectCount(h, ..) | MultiDrawIndexedIndirectCount(h, ..) = c {
            args = Some(*h);
        }
    }
    let args = args.expect("the fixture draws with indirect arguments");
    for c in &mut frame.commands {
        match c {
            CreateBuffer(h, desc) if *h == args => desc.size = size,
            WriteBuffer { buffer, bytes, .. } if *buffer == args => *bytes = range,
            _ => {}
        }
    }
    frame
}

#[test]
#[ignore = "requires counted indirect draws"]
fn counted_draws_stop_at_the_count_and_at_the_maximum() {
    let caps = Capabilities::INDIRECT_FIRST_INSTANCE | Capabilities::MULTI_DRAW_INDIRECT_COUNT;
    VulkanDevice::new(caps)
        .unwrap_or_else(|reason| panic!("NOT RUN: counted draws unavailable: {reason}"));
    let shaders = baked();
    let quads: [&[u32]; 3] = [&[6, 25, 0, 50], &[6, 25, 0, 75], &[6, 50, 0, 0]];
    let strip: [&[u32]; 2] = [&[0; 5], &[4, 1, 1, u32::MAX, 0]];
    for (name, records, drawn) in [
        ("indirect first instance", &quads[..], 2),
        ("indexed indirect strip", &strip[..], 2),
    ] {
        let case = fixtures::cases()
            .into_iter()
            .find(|c| c.name == name)
            .unwrap();
        let all = records.len() as u32;
        for native in [true, false] {
            let picture = |frame: &Frame| draw(frame, native, &shaders, caps);
            let expected = picture(&case.frames[0]);
            let run = |count, max| picture(&counted(name, records, count, max));
            assert!(run(drawn, all) == expected, "{name}: the count");
            assert!(run(u32::MAX, drawn) == expected, "{name}: the maximum");
            assert!(run(drawn - 1, all) != expected, "{name}: a lower count");
            assert!(run(drawn, drawn - 1) != expected, "{name}: a lower maximum");
        }
    }
}

//! Optional inspection of the exact inputs to the platform compilers.
use crate::reflect::Shader;
use naga::{AddressSpace, proc::Layouter};
use std::{fs, path::Path};

pub(crate) fn metal(shader: &Shader, index: usize, source: &str) -> Result<(), String> {
    let Some(dir) = std::env::var_os("EXACT_SHADER_DUMP") else {
        return Ok(());
    };
    write(
        Path::new(&dir),
        shader,
        index,
        "metal",
        source.as_bytes(),
        source.lines().count(),
    )
}

fn write(
    dir: &Path,
    shader: &Shader,
    index: usize,
    extension: &str,
    bytes: &[u8],
    units: usize,
) -> Result<(), String> {
    let entry = &shader.reflection.entries[index];
    let mut layout = Layouter::default();
    layout
        .update(shader.module.to_ctx())
        .map_err(|e| e.to_string())?;
    let usage = shader.info.get_entry_point(index);
    let scratch: u64 = shader
        .module
        .global_variables
        .iter()
        .filter(|(h, v)| v.space == AddressSpace::WorkGroup && !usage[*h].is_empty())
        .map(|(_, v)| u64::from(layout[v.ty].size))
        .sum();
    let [x, y, z] = shader.workgroup_sizes[index];
    let hash = exact_gpu_manifest::sha256(bytes);
    let digest = hash.map(|b| format!("{b:02x}")).concat();
    let file = dir.join(format!("{}-{digest}.{extension}", entry.name));
    let unit = if extension == "metal" {
        "lines"
    } else {
        "instructions"
    };
    let stats = format!(
        "entry={} stage={:?} bytes={} {unit}={units} bindings={} workgroup={x}x{y}x{z} wgsl_workgroup_bytes={scratch}\n",
        entry.name,
        entry.stage,
        bytes.len(),
        entry.bindings.len()
    );
    fs::create_dir_all(dir)
        .and_then(|()| fs::write(&file, bytes))
        .and_then(|()| fs::write(file.with_extension(format!("{extension}.stats")), stats))
        .map_err(|e| format!("dump shader {}: {e}", file.display()))
}

#[cfg(feature = "vulkan")]
pub(crate) fn spirv(shader: &Shader, index: usize, words: &[u32]) -> Result<(), String> {
    let Some(dir) = std::env::var_os("EXACT_SHADER_DUMP") else {
        return Ok(());
    };
    let mut instructions = 0;
    let mut at = 5;
    while at < words.len() {
        let size = (words[at] >> 16) as usize;
        if size == 0 || size > words.len() - at {
            return Err("invalid SPIR-V instruction length".into());
        }
        instructions += 1;
        at += size;
    }
    let bytes: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    write(Path::new(&dir), shader, index, "spv", &bytes, instructions)
}

#[test]
fn statistics_only_count_reachable_storage() {
    let shader = Shader::parse(
        "var<workgroup> x: array<u32, 8>;
        @compute @workgroup_size(8) fn a(){x[0]=1;}
        @compute @workgroup_size(1) fn b(){}",
    )
    .unwrap();
    let dir = std::env::temp_dir().join(format!("exact-dump-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for i in 0..2 {
        write(&dir, &shader, i, "metal", b"test", 1).unwrap();
    }
    let files = fs::read_dir(&dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(files.len(), 4);
    for path in files {
        if path.extension().unwrap() == "stats" {
            let stats = fs::read_to_string(path).unwrap();
            let size = if stats.starts_with("entry=a ") { 32 } else { 0 };
            assert!(stats.contains(&format!("wgsl_workgroup_bytes={size}")));
        } else {
            assert_eq!(fs::read(path).unwrap(), b"test");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

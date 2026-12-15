#![no_main]
use bleshy_geometry::{RepairOptions, repair_mesh};
use bleshy_math::Vec3;
use bleshy_mesh::RenderMesh;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() < 16 {
        return;
    }
    let vcount = (data[0] as usize % 32).max(1);
    let mut rm = RenderMesh::empty();
    for chunk in data[1..].chunks_exact(12).take(vcount) {
        let x = f32::from_le_bytes(chunk[0..4].try_into().unwrap());
        let y = f32::from_le_bytes(chunk[4..8].try_into().unwrap());
        let z = f32::from_le_bytes(chunk[8..12].try_into().unwrap());
        rm.positions.push(Vec3::new(x, y, z));
    }
    for &b in data.iter().rev().take(96) {
        rm.indices.push(b as u32 % (rm.positions.len() as u32 + 2));
    }
    let _ = repair_mesh(&mut rm, &RepairOptions::default());
});

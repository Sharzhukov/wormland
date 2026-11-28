use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use worms3d_shared::voxel::{
    VoxelWorld, CHUNK_SIZE, GRID_X, GRID_Z, MAT_AIR, VOXEL_SIZE,
};

/// Строит 3D-меш чанка `(cx, cy, cz)` с отсечением невидимых граней (Face Culling),
/// угловым воксельным затенением (Ambient Occlusion) и цветами выбранного биома!
pub fn build_chunk_mesh(world: &VoxelWorld, cx: usize, cy: usize, cz: usize) -> Option<Mesh> {
    let base_vx = (cx * CHUNK_SIZE) as i32;
    let base_vy = (cy * CHUNK_SIZE) as i32;
    let base_vz = (cz * CHUNK_SIZE) as i32;

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    let half_x = (GRID_X as f32) * 0.5;
    let half_z = (GRID_Z as f32) * 0.5;

    // 6 направлений граней куба: (нормаль, 4 угловых вершины грани [0..1]^3, множитель освещённости грани)
    let faces: [([i32; 3], [f32; 3], [[f32; 3]; 4], f32); 6] = [
        // +Y (верхняя грань острова / моста)
        (
            [0, 1, 0],
            [0.0, 1.0, 0.0],
            [
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            1.04,
        ),
        // -Y (нижний свод моста / карниза)
        (
            [0, -1, 0],
            [0.0, -1.0, 0.0],
            [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            0.58,
        ),
        // +X
        (
            [1, 0, 0],
            [1.0, 0.0, 0.0],
            [
                [1.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, 1.0, 1.0],
            ],
            0.86,
        ),
        // -X
        (
            [-1, 0, 0],
            [-1.0, 0.0, 0.0],
            [
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 1.0, 1.0],
                [0.0, 1.0, 0.0],
            ],
            0.78,
        ),
        // +Z
        (
            [0, 0, 1],
            [0.0, 0.0, 1.0],
            [
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
            0.90,
        ),
        // -Z
        (
            [0, 0, -1],
            [0.0, 0.0, -1.0],
            [
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0, 1.0, 0.0],
            ],
            0.74,
        ),
    ];

    for ly in 0..CHUNK_SIZE as i32 {
        let vy = base_vy + ly;
        for lz in 0..CHUNK_SIZE as i32 {
            let vz = base_vz + lz;
            for lx in 0..CHUNK_SIZE as i32 {
                let vx = base_vx + lx;
                let mat = world.get(vx, vy, vz);
                if mat == MAT_AIR {
                    continue;
                }

                let base_rgb = world.biome.voxel_color(mat);
                // Микро-вариация оттенка соседних вокселей делает острова и мосты живыми и объёмными!
                let h = (((vx as u32).wrapping_mul(73_856_093)
                    ^ (vy as u32).wrapping_mul(19_349_663)
                    ^ (vz as u32).wrapping_mul(83_492_791))
                    & 0xFF) as f32
                    / 255.0;
                let micro = 0.93 + h * 0.14;

                let wx0 = (vx as f32 - half_x) * VOXEL_SIZE;
                let wy0 = (vy as f32) * VOXEL_SIZE;
                let wz0 = (vz as f32 - half_z) * VOXEL_SIZE;

                for &(ndir, fnorm, corners, dir_shade) in &faces {
                    if world.is_solid(vx + ndir[0], vy + ndir[1], vz + ndir[2]) {
                        continue;
                    }

                    let v_start = positions.len() as u32;
                    for c in corners {
                        positions.push([
                            wx0 + c[0] * VOXEL_SIZE,
                            wy0 + c[1] * VOXEL_SIZE,
                            wz0 + c[2] * VOXEL_SIZE,
                        ]);
                        normals.push(fnorm);

                        // Лёгкое вершинное AO на стыках уступов
                        let ao = vertex_ao(world, vx, vy, vz, ndir, c);
                        let shade = dir_shade * micro * ao;
                        colors.push([
                            (base_rgb[0] * shade).clamp(0.0, 1.4),
                            (base_rgb[1] * shade).clamp(0.0, 1.4),
                            (base_rgb[2] * shade).clamp(0.0, 1.4),
                            1.0,
                        ]);
                    }

                    indices.extend_from_slice(&[
                        v_start,
                        v_start + 1,
                        v_start + 2,
                        v_start,
                        v_start + 2,
                        v_start + 3,
                    ]);
                }
            }
        }
    }

    if positions.is_empty() {
        return None;
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    Some(mesh)
}

#[inline]
fn vertex_ao(
    world: &VoxelWorld,
    vx: i32,
    vy: i32,
    vz: i32,
    ndir: [i32; 3],
    corner: [f32; 3],
) -> f32 {
    let sx = if corner[0] > 0.5 { 1 } else { -1 };
    let sy = if corner[1] > 0.5 { 1 } else { -1 };
    let sz = if corner[2] > 0.5 { 1 } else { -1 };

    let mut occ = 0;
    if ndir[1] != 0 {
        if world.is_solid(vx + sx, vy + ndir[1], vz) {
            occ += 1;
        }
        if world.is_solid(vx, vy + ndir[1], vz + sz) {
            occ += 1;
        }
        if world.is_solid(vx + sx, vy + ndir[1], vz + sz) {
            occ += 1;
        }
    } else if ndir[0] != 0 {
        if world.is_solid(vx + ndir[0], vy + sy, vz) {
            occ += 1;
        }
        if world.is_solid(vx + ndir[0], vy, vz + sz) {
            occ += 1;
        }
    } else {
        if world.is_solid(vx + sx, vy, vz + ndir[2]) {
            occ += 1;
        }
        if world.is_solid(vx, vy + sy, vz + ndir[2]) {
            occ += 1;
        }
    }

    match occ {
        0 => 1.0,
        1 => 0.86,
        2 => 0.73,
        _ => 0.62,
    }
}

/// Строит многосегментную 3D-поверхность моря / лавы / снега / песка с волновым рельефом и пенными гребнями
pub fn build_wavy_liquid_mesh(
    size: f32,
    subdivs: usize,
    time_sec: f32,
    base_rgb: [f32; 3],
    crest_rgb: [f32; 3],
) -> Mesh {
    let verts_per_side = subdivs + 1;
    let mut positions = Vec::with_capacity(verts_per_side * verts_per_side);
    let mut normals = Vec::with_capacity(verts_per_side * verts_per_side);
    let mut colors = Vec::with_capacity(verts_per_side * verts_per_side);
    let mut indices = Vec::with_capacity(subdivs * subdivs * 6);

    let half = size * 0.5;
    let step = size / (subdivs as f32);

    for iz in 0..verts_per_side {
        let wz = -half + (iz as f32) * step;
        for ix in 0..verts_per_side {
            let wx = -half + (ix as f32) * step;
            let w1 = (wx * 0.14 + time_sec * 1.65).sin() * (wz * 0.12 + time_sec * 1.25).cos();
            let w2 = ((wx + wz) * 0.22 - time_sec * 2.1).sin() * 0.5;
            let wy = (w1 + w2) * 0.22;

            let crest_t = ((wy + 0.33) / 0.66).clamp(0.0, 1.0);
            let r = base_rgb[0] + (crest_rgb[0] - base_rgb[0]) * crest_t;
            let g = base_rgb[1] + (crest_rgb[1] - base_rgb[1]) * crest_t;
            let b = base_rgb[2] + (crest_rgb[2] - base_rgb[2]) * crest_t;

            positions.push([wx, wy, wz]);
            normals.push([
                -(wx * 0.14 + time_sec * 1.65).cos() * 0.08,
                0.99,
                -(wz * 0.12 + time_sec * 1.25).sin() * 0.08,
            ]);
            colors.push([r, g, b, 1.0]);
        }
    }

    for iz in 0..subdivs {
        for ix in 0..subdivs {
            let row0 = (iz * verts_per_side + ix) as u32;
            let row1 = ((iz + 1) * verts_per_side + ix) as u32;
            indices.extend_from_slice(&[row0, row1, row0 + 1, row0 + 1, row1, row1 + 1]);
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

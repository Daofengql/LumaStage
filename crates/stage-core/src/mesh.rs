use crate::skeleton::Skeleton;
use glam::Vec3;
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

pub struct MorphTargetData {
    pub name: String,
    pub pos_deltas: Vec<Vec3>,
    pub norm_deltas: Vec<Vec3>,
}

pub struct PrimitiveData {
    pub mesh_name: String,
    pub mat_name: String,
    pub base_color: [u8; 4],
    pub base_image: Option<usize>,
    pub double_sided: bool,
    pub base_positions: Vec<Vec3>,
    pub base_normals: Vec<Vec3>,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub morph_targets: Vec<MorphTargetData>,
    pub morph_weights_prev: Vec<f32>,
    pub morph_dirty: bool,
}

pub struct LoadedModel {
    pub materials: HashMap<String, crate::MatSpec>,
    pub textures: HashMap<String, Vec<u8>>,
    pub images: HashMap<usize, Vec<u8>>,
    pub primitives: Vec<PrimitiveData>,
    pub skeleton: Skeleton,
    pub morph_name_to_idx: HashMap<String, usize>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

impl LoadedModel {
    pub fn apply_morphs(&mut self, weights: &HashMap<String, f32>) {
        for prim in &mut self.primitives {
            if prim.morph_targets.is_empty() {
                continue;
            }
            let mut changed = false;
            for (ti, mt) in prim.morph_targets.iter().enumerate() {
                let w = weights
                    .get(&mt.name)
                    .copied()
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0);
                if (w - prim.morph_weights_prev[ti]).abs() > 1e-4 {
                    prim.morph_weights_prev[ti] = w;
                    changed = true;
                }
            }
            if !changed {
                continue;
            }
            let n = prim.base_positions.len();
            for i in 0..n {
                let mut p = prim.base_positions[i];
                let mut nm = prim.base_normals[i];
                for (ti, mt) in prim.morph_targets.iter().enumerate() {
                    let w = prim.morph_weights_prev[ti];
                    if w > 1e-4 {
                        p += mt.pos_deltas[i] * w;
                        nm += mt.norm_deltas[i] * w;
                    }
                }
                prim.vertices[i].pos = p.to_array();
                prim.vertices[i].normal = nm.normalize_or_zero().to_array();
            }
            prim.morph_dirty = true;
        }
    }
}

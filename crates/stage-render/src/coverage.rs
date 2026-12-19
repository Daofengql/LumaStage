//! Conservative projected bounds for foreground post-processing. Skinning is
//! a convex combination of transformed positions. Bound each nonzero influence
//! separately, including the entire legal morph range, once at load time.
use glam::{Mat4, Vec3};
use stage_core::LoadedModel;

#[derive(Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        }
    }
}
impl Bounds {
    fn add(&mut self, min: Vec3, max: Vec3) {
        self.min = self.min.min(min);
        self.max = self.max.max(max);
    }
}

pub(crate) struct Coverage {
    joints: Vec<(usize, Vec3, Vec3)>,
    unskinned: Bounds,
}

#[derive(Clone, Copy)]
pub(crate) struct Rect(pub u32, pub u32, pub u32, pub u32);

impl Coverage {
    pub fn new(model: &LoadedModel) -> Self {
        let mut bounds = vec![Bounds::default(); model.skeleton.joint_bones.len()];
        let mut unskinned = Bounds::default();
        for p in &model.primitives {
            for (i, v) in p.vertices.iter().enumerate() {
                let mut min = p.base_positions[i];
                let mut max = min;
                for mt in &p.morph_targets {
                    let d = mt.pos_deltas[i];
                    min += d.min(Vec3::ZERO);
                    max += d.max(Vec3::ZERO);
                }
                if v.weights == [0.; 4] {
                    unskinned.add(min, max);
                } else {
                    for (j, w) in v.joints.into_iter().zip(v.weights) {
                        if w > 0. {
                            bounds[j as usize].add(min, max);
                        }
                    }
                }
            }
        }
        let joints = bounds
            .into_iter()
            .enumerate()
            .filter(|(_, b)| b.min.x <= b.max.x)
            .map(|(i, b)| (i, (b.min + b.max) * 0.5, (b.max - b.min) * 0.5))
            .collect();
        Self { joints, unskinned }
    }

    pub fn rect(&self, skin: &[Mat4], vp: Mat4, w: u32, h: u32, pad: u32) -> Rect {
        let mut bbox = self.unskinned;
        for &(i, c, r) in &self.joints {
            let m = skin[i];
            let c = m.transform_point3(c);
            let e = (m.x_axis.abs() * r.x + m.y_axis.abs() * r.y + m.z_axis.abs() * r.z).truncate();
            bbox.add(c - e, c + e);
        }
        let mut projected = Bounds::default();
        let full = Rect(0, 0, w, h);
        for x in [bbox.min.x, bbox.max.x] {
            for y in [bbox.min.y, bbox.max.y] {
                for z in [bbox.min.z, bbox.max.z] {
                    let clip = vp * Vec3::new(x, y, z).extend(1.);
                    if clip.w < 1e-4 || !clip.is_finite() {
                        return full;
                    }
                    let p = clip.truncate() / clip.w;
                    projected.add(p, p);
                }
            }
        }
        let range = |lo: f32, hi: f32, n: u32| {
            let pixel = |v: f32| (v * 0.5 + 0.5) * n as f32;
            let a = (pixel(lo).floor() as u32).saturating_sub(pad).min(n - 1);
            let b = (pixel(hi).ceil() as u32).saturating_add(pad).min(n);
            (a, b.saturating_sub(a).max(1))
        };
        let (x, width) = range(projected.min.x, projected.max.x, w);
        let (y, height) = range(-projected.max.y, -projected.min.y, h);
        Rect(x, y, width, height)
    }
}

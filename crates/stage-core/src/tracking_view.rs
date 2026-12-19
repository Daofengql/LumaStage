//! Retarget screen measurements onto a 3D skeleton using the actual output view.
//! Coordinates are in square pixels, +X right and +Y up. No dependency on wgpu.
use crate::{skeleton::swing_arc, Skeleton};
use glam::{Mat4, Quat, Vec2, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct TrackingView {
    right: Vec3,
    up: Vec3,
    back: Vec3,
    eye: Option<Vec3>,
    clip: Mat4,
}

impl TrackingView {
    /// Orthographic views have parallel rays and no finite eye.
    pub fn new(view: Mat4, clip: Mat4, aspect: f32, eye: Option<Vec3>) -> Self {
        let axes = view.transpose();
        let right = axes.x_axis.truncate();
        let up = axes.y_axis.truncate();
        // NDC is not pixel space. Correct for both the lens and the output
        // viewport (which can differ from the intermediate render texture).
        let sx = (clip * right.extend(0.)).x * aspect;
        let sy = (clip * up.extend(0.)).y;
        Self {
            right: right * (sy / sx),
            up,
            back: axes.z_axis.truncate(),
            eye,
            clip,
        }
    }

    pub(crate) fn offset(&self, v: [f32; 2]) -> Vec3 {
        self.right * v[0] + self.up * v[1]
    }

    pub(crate) fn roll(&self, angle: f32) -> Quat {
        Quat::from_axis_angle(self.back, angle)
    }

    pub(crate) fn in_front(&self, p: Vec3) -> bool {
        let clip = self.clip * p.extend(1.);
        clip.is_finite() && clip.w > 0. && clip.z >= 0.
    }

    pub(crate) fn toward_eye(&self, p: Vec3) -> Vec3 {
        self.eye
            .map_or(self.back, |eye| (eye - p).normalize_or(self.back))
    }

    pub(crate) fn toward_camera(&self) -> Vec3 {
        self.back
    }

    // Move toward the lens along the local projection ray. Unlike changing
    // world Z this retains the requested screen point in a panned close-up.
    pub(crate) fn at_depth(&self, p: Vec3, depth: f32) -> Vec3 {
        let ray = self.toward_eye(p);
        let target = p + ray * (depth / ray.dot(self.back).max(0.1));
        if self.in_front(target) {
            target
        } else {
            p
        }
    }

    pub(crate) fn palm_rotation(&self, p: Vec3, q: Quat, dir: Option<[f32; 2]>) -> Option<Quat> {
        if !self.in_front(p) || !q.is_finite() {
            return None;
        }
        let basis = glam::Mat3::from_cols(self.right.try_normalize()?, self.up, self.back);
        let ray = self.toward_eye(p);
        let mut world = (swing_arc(self.back, ray) * Quat::from_mat3(&basis) * q).normalize();
        // The metric hand fit provides depth and twist. Its projected
        // azimuth may differ from the more precise image landmarks.
        if let Some(dir) = dir {
            let along = world * Vec3::Y;
            let observed = along.reject_from_normalized(ray);
            if observed.length_squared() > 0.025 {
                let desired = self
                    .offset(dir)
                    .reject_from_normalized(ray)
                    .try_normalize()?;
                let angle = ray
                    .dot(observed.cross(desired))
                    .atan2(observed.dot(desired));
                world = (Quat::from_axis_angle(ray, angle) * world).normalize();
            }
        }
        world.is_finite().then_some(world)
    }

    /// Inverse projection for a direction, with bone length fixed. At a pivot P,
    /// all vectors a*D + b*(eye-P), a>0, project along the same pixel direction
    /// D provided both ends are in front of the near plane. Preserve the existing
    /// component along that ray, including depth inherited from earlier joints.
    pub(crate) fn align(&self, sk: &mut Skeleton, id: usize, tip: usize, dir: [f32; 2]) {
        self.align_vector(sk, id, sk.world_pos(tip) - sk.world_pos(id), dir);
    }

    pub(crate) fn align_vector(
        &self,
        sk: &mut Skeleton,
        id: usize,
        vector: Vec3,
        dir: [f32; 2],
    ) -> bool {
        let p = sk.world_pos(id);
        if !self.in_front(p) || !Vec2::from_array(dir).is_finite() {
            return false;
        }
        // Solve in the parent's coordinates. Using the entire linear transform
        // also handles scaled parents and intermediate unmapped helpers.
        let parent = sk.bones[id]
            .parent
            .map_or(Mat4::IDENTITY, |i| sk.bones[i].world_mat);
        let inverse = parent.inverse();
        let v = inverse.transform_vector3(vector);
        let Some(current) = v.try_normalize() else {
            return false;
        };
        let Some(ray) = inverse
            .transform_vector3(self.eye.map_or(self.back, |eye| eye - p))
            .try_normalize()
        else {
            return false;
        };
        let plane = inverse.transform_vector3(self.offset(dir));
        let Some(tangent) = (plane - ray * plane.dot(ray)).try_normalize() else {
            return false;
        };
        // A segment pointing straight at the camera has an undefined azimuth.
        // Keep a visible transverse component without stretching the skeleton.
        let radial = current.dot(ray);
        let z = radial.clamp(-0.94, 0.94);
        let mut target = ray * z + tangent * (1. - z * z).sqrt();
        if !self.in_front(p + parent.transform_vector3(target * v.length())) {
            // Equal camera depth is always safe for a visible pivot.
            let Some(flat) = plane.try_normalize() else {
                return false;
            };
            target = flat;
        }
        // Screen points do not measure twist. Swing the shortest way, even
        // when the initial direction is almost along the viewing ray. Rotating
        // around that ray would spin the wrist or sole through a half-turn.
        let swing = if current.dot(target) > -0.9999 {
            swing_arc(current, target)
        } else {
            // The antipodal arc has no unique axis. Pick the image plane for
            // this half-turn and then finish the small out-of-plane correction.
            let across = ray
                .cross(current)
                .try_normalize()
                .unwrap_or_else(|| current.any_orthonormal_vector());
            swing_arc(across, target) * swing_arc(current, across)
        };
        let local = (swing * sk.bones[id].local_rot).normalize();
        if local.is_finite() {
            sk.bones[id].local_rot = local;
            sk.update_subtree(id);
            return true;
        }
        false
    }
}

#[cfg(test)]
impl Default for TrackingView {
    fn default() -> Self {
        let clip = Mat4::orthographic_rh(-1., 1., -1., 1., -100., 100.);
        Self::new(Mat4::IDENTITY, clip, 1., None)
    }
}

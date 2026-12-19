//! Retarget screen measurements onto a 3D skeleton using the actual output view.
//! Coordinates are in square pixels, +X right and +Y up. No dependency on wgpu.
use crate::Skeleton;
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

    fn in_front(&self, p: Vec3) -> bool {
        let clip = self.clip * p.extend(1.);
        clip.is_finite() && clip.w > 0. && clip.z >= 0.
    }

    /// Inverse projection for a direction, with bone length fixed. At a pivot P,
    /// all vectors a*D + b*(eye-P), a>0, project along the same pixel direction
    /// D provided both ends are in front of the near plane. Preserve the existing
    /// component along that ray, including depth inherited from earlier joints.
    pub(crate) fn align(&self, sk: &mut Skeleton, id: usize, tip: usize, dir: [f32; 2]) {
        let p = sk.world_pos(id);
        if !self.in_front(p) || !Vec2::from_array(dir).is_finite() {
            return;
        }
        // Solve in the parent's coordinates. Using the entire linear transform
        // also handles scaled parents and intermediate unmapped helpers.
        let parent = sk.bones[id]
            .parent
            .map_or(Mat4::IDENTITY, |i| sk.bones[i].world_mat);
        let inverse = parent.inverse();
        let v = inverse.transform_vector3(sk.world_pos(tip) - p);
        let Some(current) = v.try_normalize() else {
            return;
        };
        let Some(ray) = inverse
            .transform_vector3(self.eye.map_or(self.back, |eye| eye - p))
            .try_normalize()
        else {
            return;
        };
        let plane = inverse.transform_vector3(self.offset(dir));
        let Some(tangent) = (plane - ray * plane.dot(ray)).try_normalize() else {
            return;
        };
        // A segment pointing straight at the camera has an undefined azimuth.
        // Keep a visible transverse component without stretching the skeleton.
        let radial = current.dot(ray);
        let z = radial.clamp(-0.94, 0.94);
        let mut target = ray * z + tangent * (1. - z * z).sqrt();
        if !self.in_front(p + parent.transform_vector3(target * v.length())) {
            // Equal camera depth is always safe for a visible pivot.
            let Some(flat) = plane.try_normalize() else {
                return;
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
        }
    }
}

// Unlike a thresholded shortest-arc approximation, preserve tiny movements
// close to parallel. Callers split antipodal turns into two unambiguous arcs.
fn swing_arc(from: Vec3, to: Vec3) -> Quat {
    let cross = from.cross(to);
    Quat::from_xyzw(
        cross.x,
        cross.y,
        cross.z,
        (from + to).length_squared() * 0.5,
    )
    .normalize()
}

#[cfg(test)]
impl Default for TrackingView {
    fn default() -> Self {
        let clip = Mat4::orthographic_rh(-1., 1., -1., 1., -100., 100.);
        Self::new(Mat4::IDENTITY, clip, 1., None)
    }
}

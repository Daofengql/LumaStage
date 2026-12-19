use glam::{Mat4, Vec3};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BgMode {
    Transparent = 0,
    GreenScreen = 1,
    BlueScreen = 2,
    StudioDark = 3,
}

impl BgMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Transparent => "transparent",
            Self::GreenScreen => "green",
            Self::BlueScreen => "blue",
            Self::StudioDark => "studio",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "green" => Self::GreenScreen,
            "blue" => Self::BlueScreen,
            "studio" => Self::StudioDark,
            _ => Self::Transparent,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LightSettings {
    pub key_intensity: f32,
    pub fill_intensity: f32,
    pub rim_intensity: f32,
    pub ibl_intensity: f32,
    pub emission_mult: f32,
    pub exposure: f32,
    pub bloom_strength: f32,
    pub bloom_threshold: f32,
    pub bg_mode: BgMode,
    /// Mesh names hidden by avatar manifest toggles.
    pub hidden_meshes: std::collections::HashSet<String>,
}

impl Default for LightSettings {
    fn default() -> Self {
        Self {
            key_intensity: 1.65,
            fill_intensity: 0.34,
            rim_intensity: 0.48,
            ibl_intensity: 0.46,
            emission_mult: 1.00,
            exposure: 0.90,
            bloom_strength: 0.26,
            bloom_threshold: 1.75,
            bg_mode: BgMode::Transparent,
            hidden_meshes: std::collections::HashSet::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CameraState {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_y_deg: f32,
    pub orthographic: bool,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 1.24, 0.0),
            yaw: 0.0,
            pitch: 0.05,
            distance: 4.15,
            fov_y_deg: 36.0,
            orthographic: false,
        }
    }
}

impl CameraState {
    pub fn preset(c: &stage_core::CameraPresetDef) -> Self {
        Self {
            target: c.target.into(),
            distance: c.distance,
            yaw: c.yaw,
            pitch: c.pitch,
            fov_y_deg: c.fov_y_deg,
            orthographic: false,
        }
    }
    pub fn fit(model: &stage_core::LoadedModel, aspect: f32) -> Self {
        let extent = (model.bounds_max - model.bounds_min) * 0.5;
        let target = (model.bounds_max + model.bounds_min) * 0.5;
        let distance = (extent.y.max(extent.x / aspect.max(0.0001)) * 1.10
            / (18f32.to_radians().tan())
            + extent.z)
            .max(0.1);
        Self {
            target,
            distance,
            yaw: 0.,
            pitch: 0.,
            fov_y_deg: 36.,
            orthographic: false,
        }
    }

    // Keep the height at the target plane identical when switching projections.
    pub fn view_height(&self) -> f32 {
        2. * self.distance * (self.fov_y_deg.to_radians() * 0.5).tan()
    }
    pub fn set_height(&mut self, height: f32) {
        self.distance =
            (height / (2. * (self.fov_y_deg.to_radians() * 0.5).tan())).clamp(0.001, 10000.);
    }
    pub fn pos(&self) -> Vec3 {
        let cp = self.pitch.cos();
        let offset =
            Vec3::new(self.yaw.sin() * cp, self.pitch.sin(), self.yaw.cos() * cp) * self.distance;
        self.target + offset
    }

    pub fn view_proj(&self, aspect: f32) -> (Mat4, Mat4, Vec3) {
        let eye = self.pos();
        let view = Mat4::look_at_rh(eye, self.target, Vec3::Y);
        let far = (self.distance * 10.).max(40.);
        let proj = if self.orthographic {
            let y = self.view_height() * 0.5;
            let x = y * aspect.max(0.0001);
            Mat4::orthographic_rh(-x, x, -y, y, -far, far)
        } else {
            Mat4::perspective_rh(
                self.fov_y_deg.to_radians(),
                aspect.max(0.0001),
                (self.distance * 0.01).min(0.05),
                far,
            )
        };
        (view, proj * view, eye)
    }

    pub fn tracking_view(&self, size: (u32, u32)) -> stage_core::TrackingView {
        let aspect = size.0.max(1) as f32 / size.1.max(1) as f32;
        let (view, clip, eye) = self.view_proj(aspect);
        stage_core::TrackingView::new(view, clip, aspect, (!self.orthographic).then_some(eye))
    }

    /// Screen-plane camera pan scaled by orbit distance.
    pub fn pan(&mut self, dx_px: f32, dy_px: f32, height: u32) {
        let forward = (self.target - self.pos()).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = self.view_height() / height.max(1) as f32;
        self.target -= right * (dx_px * scale);
        self.target += up * (dy_px * scale);
    }
}

/// The diagonal field of view refers to the entire displayed rectangle.
/// Centre trims are optical shifts in degrees, not rotations of the skeleton.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EyeLens {
    pub diagonal_deg: f32,
    pub right_deg: f32,
    pub up_deg: f32,
}
impl Default for EyeLens {
    fn default() -> Self {
        Self {
            diagonal_deg: 46.,
            right_deg: 0.,
            up_deg: 0.,
        }
    }
}
impl EyeLens {
    pub fn valid(self) -> bool {
        (20.0..=140.).contains(&self.diagonal_deg)
            && self.right_deg.abs() <= 15.
            && self.up_deg.abs() <= 15.
    }
    fn projection(self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.0001);
        let tan_y = (self.diagonal_deg.to_radians() * 0.5).tan() / aspect.hypot(1.);
        let mut proj = Mat4::perspective_rh(2. * tan_y.atan(), aspect, 0.015, 100.);
        proj.z_axis.x = -self.right_deg.to_radians().tan() / (tan_y * aspect);
        proj.z_axis.y = -self.up_deg.to_radians().tan() / tan_y;
        proj
    }
}

/// The stage can orbit around a target. A head-mounted view instead follows
/// a full 3D basis, including roll and pitches straight down or up.
#[derive(Clone, Copy)]
pub enum Viewpoint<'a> {
    Stage(&'a CameraState),
    FirstPerson {
        eyes: stage_core::first_person::EyePose,
        lens: EyeLens,
    },
}
impl<'a> From<&'a CameraState> for Viewpoint<'a> {
    fn from(cam: &'a CameraState) -> Self {
        Self::Stage(cam)
    }
}

impl Viewpoint<'_> {
    pub fn matrices(self, aspect: f32) -> (Mat4, Mat4, [f32; 4]) {
        match self {
            Self::Stage(cam) => {
                let (v, vp, pos) = cam.view_proj(aspect);
                let eye = if cam.orthographic {
                    (pos - cam.target).normalize().extend(0.)
                } else {
                    pos.extend(1.)
                };
                (v, vp, eye.to_array())
            }
            Self::FirstPerson { eyes, lens } => {
                let v = Mat4::look_to_rh(eyes.position, eyes.forward, eyes.up);
                let proj = lens.projection(aspect);
                (v, proj * v, eyes.position.extend(1.).to_array())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_diagonal_and_principal_point_are_preserved() {
        for aspect in [0.75f32, 1., 16. / 9., 2.21] {
            let lens = EyeLens::default();
            let vp = lens.projection(aspect);
            let corner = vp
                .inverse()
                .project_point3(Vec3::new(1., 1., 0.5))
                .normalize();
            assert!(
                (corner.angle_between(Vec3::NEG_Z).to_degrees() * 2. - lens.diagonal_deg).abs()
                    < 1e-3
            );
            let lens = EyeLens {
                right_deg: 2.,
                up_deg: -1.,
                ..lens
            };
            let projected = lens.projection(aspect).project_point3(Vec3::NEG_Z);
            assert!(projected.x > 0. && projected.y < 0.);
        }
    }
    #[test]
    fn eyes_are_level_at_neutral_and_track_roll_even_looking_down() {
        use stage_core::first_person::EyePose;
        for rot in [
            glam::Quat::IDENTITY,
            glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
                * glam::Quat::from_rotation_z(0.7),
        ] {
            let eyes = EyePose {
                position: Vec3::new(0.1, 1.58, 0.2),
                forward: rot * Vec3::Z,
                up: rot * Vec3::Y,
            };
            let (view, clip, _) = Viewpoint::FirstPerson {
                eyes,
                lens: EyeLens::default(),
            }
            .matrices(1.6);
            assert!(view.transform_point3(eyes.position).length() < 1e-5);
            let center = eyes.position + eyes.forward;
            assert!(clip.project_point3(center).truncate().length() < 1e-5);
            assert!(clip.project_point3(center + eyes.up * 0.1).y > 0.);
            // Avatar's anatomical right is -X when facing model +Z.
            assert!(clip.project_point3(center - rot * Vec3::X * 0.1).x > 0.);
        }
    }
    #[test]
    fn pan_tracks_pointer_in_screen_space() {
        let mut cam = CameraState::default();
        let origin = cam.target;
        cam.pan(72., 96., 960);
        let clip = cam.view_proj(0.75).1 * origin.extend(1.);
        assert!((clip.x / clip.w - 0.2).abs() < 1e-4);
        assert!((clip.y / clip.w + 0.2).abs() < 1e-4);
    }

    #[test]
    fn orthographic_keeps_target_scale_and_has_parallel_rays() {
        let mut c = CameraState::default();
        let point = c.target + Vec3::X * 0.3;
        let along = (c.pos() - c.target).normalize();
        let project = |cam: &CameraState, pos: Vec3| cam.view_proj(1.).1.project_point3(pos).x;
        let original = project(&c, point);
        assert!(project(&c, point + along) > original);
        c.orthographic = true;
        assert!((project(&c, point) - original).abs() < 1e-5);
        assert!((project(&c, point + along) - original).abs() < 1e-5);
        c.set_height(2.);
        assert!((c.view_height() - 2.).abs() < 1e-5);
        assert!((project(&c, point) - 0.3).abs() < 1e-5);
        c.pan(50., 0., 500);
        assert!((project(&c, point) - 0.5).abs() < 1e-5);
    }
}

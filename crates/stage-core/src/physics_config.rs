use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColliderKind {
    Sphere,
    Capsule,
    Plane,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColliderConfig {
    pub id: String,
    pub bone: Option<String>,
    pub child_bone: Option<String>,
    pub shape: ColliderKind,
    pub radius: f32,
    #[serde(default)]
    pub height: f32,
    #[serde(default)]
    pub offset: [f32; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysBoneConfig {
    pub label: String,
    pub root_bone: String,
    pub pull: f32,
    pub spring: f32,
    pub gravity: f32,
    pub immobile: f32,
    pub stiffness: f32,
    pub max_angle_deg: f32,
    /// Radius curve sampled at t = [0.0, 0.5, 1.0] (VRChat semantics: absolute meters).
    pub radius_curve: [f32; 3],
    #[serde(default)]
    pub ignore_bones: Vec<String>,
    #[serde(default)]
    pub colliders: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintConfig {
    pub target: String,
    pub source: String,
    pub weight: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsConfig {
    pub version: u32,
    pub colliders: Vec<ColliderConfig>,
    pub phys_bones: Vec<PhysBoneConfig>,
    pub constraints: Vec<ConstraintConfig>,
}

impl PhysicsConfig {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let s = serde_json::to_string_pretty(self)?;
        std::fs::write(path, s)?;
        Ok(())
    }
}
impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            version: 1,
            colliders: vec![],
            phys_bones: vec![],
            constraints: vec![],
        }
    }
}

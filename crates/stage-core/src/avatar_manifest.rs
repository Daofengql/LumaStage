use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Generic Avatar Package Manifest (`manifest.json`).
/// Allows any glTF/GLB model to declare toggles, expressions, camera presets, and rig bindings
/// without hardcoding OC-specific names inside the engine or UI.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AvatarManifest {
    pub schema_version: u32,
    pub name: String,
    pub id: String,
    pub version: String,
    pub author: String,
    pub preview: Option<String>,
    pub materials: Option<String>,
    pub model: String,
    pub textures_dir: String,
    pub physics: Option<String>,
    pub toggles: Vec<AvatarToggleDef>,
    pub expressions: Vec<AvatarExpressionDef>,
    pub camera_presets: Vec<CameraPresetDef>,
    pub rig: RigMapping,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AvatarToggleDef {
    pub id: String,
    pub label: String,
    pub match_meshes: Vec<String>,
    #[serde(default = "default_true")]
    pub default: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AvatarExpressionDef {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub morphs: HashMap<String, f32>,
    #[serde(default)]
    pub jaw_deg: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CameraPresetDef {
    pub id: String,
    pub label: String,
    pub target: [f32; 3],
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub pitch: f32,
    pub distance: f32,
    #[serde(default = "default_fov")]
    pub fov_y_deg: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RigMapping {
    pub spine_bone: Option<String>,
    pub chest_bone: Option<String>,
    pub neck_bone: Option<String>,
    pub head_bone: Option<String>,
    pub jaw_bone: Option<String>,
    pub jaw_max_deg: f32,
    pub eye_l_bone: Option<String>,
    pub eye_r_bone: Option<String>,
    pub tail_bone: Option<String>,
    pub morph_blink: String,
    pub morph_blink_l: String,
    pub morph_blink_r: String,
    pub morph_smile: String,
    pub morph_brow_up: String,
    pub morph_brow_angry: String,
    pub morph_snarl: String,
}

fn default_true() -> bool {
    true
}
fn default_fov() -> f32 {
    36.0
}

impl Default for RigMapping {
    fn default() -> Self {
        Self {
            spine_bone: None,
            chest_bone: None,
            neck_bone: None,
            head_bone: None,
            jaw_bone: None,
            jaw_max_deg: 24.0,
            eye_l_bone: None,
            eye_r_bone: None,
            tail_bone: None,
            morph_blink: String::new(),
            morph_blink_l: String::new(),
            morph_blink_r: String::new(),
            morph_smile: String::new(),
            morph_brow_up: String::new(),
            morph_brow_angry: String::new(),
            morph_snarl: String::new(),
        }
    }
}

impl Default for AvatarManifest {
    fn default() -> Self {
        Self {
            schema_version: 1,
            name: String::new(),
            id: String::new(),
            version: "1.0.0".into(),
            author: String::new(),
            preview: None,
            model: "model.glb".into(),
            textures_dir: "textures".into(),
            physics: None,
            materials: None,
            toggles: vec![],
            expressions: vec![],
            camera_presets: vec![],
            rig: RigMapping::default(),
        }
    }
}
impl AvatarManifest {
    /// Returns true if the given mesh name should be hidden according to current toggle states.
    pub fn is_mesh_hidden(&self, mesh_name: &str, toggle_states: &HashMap<String, bool>) -> bool {
        for t in &self.toggles {
            let visible = toggle_states.get(&t.id).copied().unwrap_or(t.default);
            if !visible
                && t.match_meshes
                    .iter()
                    .any(|m| mesh_name.contains(m.as_str()))
            {
                return true;
            }
        }
        false
    }
}

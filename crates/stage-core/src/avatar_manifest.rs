use serde::{Deserialize, Serialize};
use std::collections::HashMap;

fn jaw_angle<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
    f32::deserialize(d).map(Some)
}

/// Generic Avatar Package Manifest (`manifest.json`).
/// Allows any glTF/GLB model to declare toggles, expressions, camera presets, and rig bindings
/// without hardcoding OC-specific names inside the engine or UI.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarManifest {
    pub schema_version: u32,
    pub kind: ModelKind,
    pub license: Option<String>,
    #[serde(default)]
    pub views: Views,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_person: Option<crate::first_person::FirstPersonDef>,
    #[serde(default)]
    pub actions: Vec<crate::actions::Clip>,
    #[serde(default)]
    pub pet: Pet,
    /// Namespaced metadata, never executable.
    #[serde(default)]
    pub extensions: std::collections::BTreeMap<String, serde_json::Value>,
    pub name: String,
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    pub preview: Option<String>,
    pub materials: Option<String>,
    pub model: String,
    #[serde(default = "texture_folder")]
    pub textures_dir: String,
    pub physics: Option<String>,
    #[serde(default)]
    pub toggles: Vec<AvatarToggleDef>,
    #[serde(default)]
    pub expressions: Vec<AvatarExpressionDef>,
    #[serde(default)]
    pub camera_presets: Vec<CameraPresetDef>,
    #[serde(default)]
    pub rig: RigMapping,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarToggleDef {
    pub id: String,
    pub label: String,
    pub meshes: Vec<String>,
    /// Alternate meshes that are only eligible for rendering while this switch is off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_meshes: Vec<String>,
    /// Switches sharing a group may all be off, but only one may be on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusive_group: Option<String>,
    #[serde(default = "default_true")]
    pub default: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locks_jaw: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarExpressionDef {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub morphs: HashMap<String, f32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "jaw_angle"
    )]
    pub jaw_deg: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
pub struct TorsoBinding {
    pub bone: String,
    pub weight: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RigMapping {
    pub humanoid: std::collections::BTreeMap<crate::body::Joint, String>,
    pub torso: Vec<TorsoBinding>,
    pub face: Vec<FaceBinding>,
    pub jaw_max_deg: f32,
}
impl Default for RigMapping {
    fn default() -> Self {
        Self {
            humanoid: Default::default(),
            torso: vec![],
            face: vec![],
            jaw_max_deg: 24.,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Blink,
    BlinkLeft,
    BlinkRight,
    JawOpen,
    Smile,
    Snarl,
    BrowUp,
    BrowUpLeft,
    BrowUpRight,
    BrowDown,
    BrowDownLeft,
    BrowDownRight,
    LookLeft,
    LookRight,
    LookUp,
    LookDown,
    TurnLeft,
    TurnRight,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceBinding {
    pub channel: Channel,
    pub morph: String,
    #[serde(default = "one")]
    pub gain: f32,
}
fn one() -> f32 {
    1.
}
fn default_true() -> bool {
    true
}
fn default_fov() -> f32 {
    36.
}
fn texture_folder() -> String {
    "textures".into()
}

impl Default for AvatarManifest {
    fn default() -> Self {
        Self {
            schema_version: 2,
            kind: ModelKind::Glb,
            license: None,
            views: Views::default(),
            first_person: None,
            actions: vec![],
            pet: Pet::default(),
            extensions: Default::default(),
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
    /// One transition for restored profiles, the console and external control.
    /// Changes take precedence over saved values, then defaults. Within a single
    /// source the first enabled switch in declaration order claims the group.
    pub fn resolve_toggles(
        &self,
        saved: &HashMap<String, bool>,
        changes: &HashMap<String, bool>,
    ) -> HashMap<String, bool> {
        let mut result = HashMap::with_capacity(self.toggles.len());
        let mut active = std::collections::HashSet::new();
        for source in [Some(changes), Some(saved), None] {
            for t in &self.toggles {
                if result.contains_key(&t.id) {
                    continue;
                }
                let enabled = match source {
                    Some(map) => match map.get(&t.id) {
                        Some(&value) => value,
                        None => continue,
                    },
                    None => t.default,
                };
                let on = enabled && t.exclusive_group.as_ref().is_none_or(|g| active.insert(g));
                result.insert(t.id.clone(), on);
            }
        }
        result
    }

    /// Returns true if the given mesh name should be hidden according to current toggle states.
    pub fn is_mesh_hidden(&self, mesh_name: &str, toggle_states: &HashMap<String, bool>) -> bool {
        self.toggles.iter().any(|t| {
            let enabled = toggle_states.get(&t.id).copied().unwrap_or(t.default);
            let hidden = if enabled { &t.off_meshes } else { &t.meshes };
            hidden.iter().any(|m| mesh_name == m)
        })
    }
    /// Returns true if any currently active toggle locks the jaw and mouth-open channels.
    pub fn is_jaw_locked(&self, toggle_states: &HashMap<String, bool>) -> bool {
        self.toggles
            .iter()
            .any(|t| t.locks_jaw && toggle_states.get(&t.id).copied().unwrap_or(t.default))
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelKind {
    #[default]
    Glb,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Views {
    pub bust: Option<String>,
    pub full_body: Option<String>,
    #[serde(default)]
    pub pet: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pet {
    pub tap_action: Option<String>,
    pub idle_actions: Vec<String>,
    pub interval_s: f32,
}
impl Default for Pet {
    fn default() -> Self {
        Self {
            tap_action: None,
            idle_actions: vec![],
            interval_s: 24.,
        }
    }
}

#[cfg(test)]
mod toggle_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exclusive_groups_allow_none_and_resolve_commands_and_saved_conflicts() {
        let m = AvatarManifest {
            toggles: serde_json::from_value(json!([
                {"id":"a","label":"A","meshes":["a"],"off_meshes":["base"],"exclusive_group":"g","locks_jaw":true},
                {"id":"b","label":"B","meshes":["b"],"default":false,"exclusive_group":"g","locks_jaw":true},
                {"id":"c","label":"C","meshes":["c"],"exclusive_group":"h"},
                {"id":"d","label":"D","meshes":["d"],"default":false,"exclusive_group":"h"},
                {"id":"free","label":"Free","meshes":["f"]}
            ])).unwrap(),
            ..Default::default()
        };
        let none = HashMap::new();
        let mut s = m.resolve_toggles(&none, &none);
        assert!(s["a"] && !s["b"] && s["c"] && !s["d"] && s["free"]);
        let enable_b = HashMap::from([("b".into(), true)]);
        s = m.resolve_toggles(&s, &enable_b);
        assert!(!s["a"] && s["b"] && m.is_jaw_locked(&s));
        assert!(!m.is_mesh_hidden("base", &s));
        assert_eq!(s, m.resolve_toggles(&enable_b, &none));
        s = m.resolve_toggles(
            &s,
            &HashMap::from([("b".into(), false), ("d".into(), true)]),
        );
        assert!(!s["a"] && !s["b"] && !s["c"] && s["d"] && !m.is_jaw_locked(&s));
        let both = HashMap::from([
            ("b".into(), true),
            ("a".into(), true),
            ("stale".into(), true),
        ]);
        s = m.resolve_toggles(&s, &both);
        assert!(s["a"] && !s["b"] && s["d"] && s["free"] && !s.contains_key("stale"));
        let restored = m.resolve_toggles(&both, &none);
        assert!(restored["a"] && !restored["b"] && !restored.contains_key("stale"));
    }

    #[test]
    fn switch_swaps_whole_sets_and_respects_other_gates() {
        let m = AvatarManifest {
            toggles: serde_json::from_value(json!([
                {"id":"cover","label":"Cover","meshes":["cover","tuft"],
                 "off_meshes":["base","hair"],"locks_jaw":true},
                {"id":"hair","label":"Hair","meshes":["hair"]},
                {"id":"band","label":"Band","meshes":["band"],"default":false,"locks_jaw":true}
            ]))
            .unwrap(),
            ..Default::default()
        };
        let mut states = HashMap::new();
        assert!(m.is_jaw_locked(&states));
        assert!(!m.is_mesh_hidden("tuft", &states));
        assert!(m.is_mesh_hidden("hair", &states));
        for state in [false, true, false] {
            states.insert("cover".into(), state);
            for part in ["cover", "tuft"] {
                assert_eq!(m.is_mesh_hidden(part, &states), !state);
            }
            for part in ["base", "hair"] {
                assert_eq!(m.is_mesh_hidden(part, &states), state);
            }
            assert_eq!(m.is_jaw_locked(&states), state);
            assert!(!m.is_mesh_hidden("unrelated", &states));
        }
        states.insert("hair".into(), false);
        states.insert("band".into(), true);
        assert!(m.is_mesh_hidden("hair", &states));
        assert!(!m.is_mesh_hidden("base", &states));
        assert!(m.is_jaw_locked(&states));
        assert!(serde_json::to_value(&m.toggles[1])
            .unwrap()
            .get("off_meshes")
            .is_none());
    }
}

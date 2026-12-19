use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MatSpec {
    pub name: String,
    pub prefix: String,
    pub backface_prefix: Option<String>,
    pub matcap: Option<String>,
    pub em_strength: f32,
    pub bump_scale: f32,
    pub refl_str: f32,
    pub spec_str: f32,
    pub coat_str: f32,
    pub coat_smooth: f32,
    pub matcap_add: f32,
    pub double_sided: bool,
    pub is_fur: bool,
    pub is_palette: bool,
    /// If Some(r), skip ORM texture and use metallic=0, roughness=r.
    pub direct_roughness: Option<f32>,
}

impl Default for MatSpec {
    fn default() -> Self {
        Self {
            name: String::new(),
            prefix: String::new(),
            backface_prefix: None,
            matcap: None,
            em_strength: 0.,
            bump_scale: 1.,
            refl_str: 0.4,
            spec_str: 0.4,
            coat_str: 0.,
            coat_smooth: 0.,
            matcap_add: 0.,
            double_sided: false,
            is_fur: false,
            is_palette: false,
            direct_roughness: None,
        }
    }
}

impl MatSpec {
    pub fn has_emission(&self, model: &crate::LoadedModel) -> bool {
        self.em_strength > 0.001
            && model
                .textures
                .contains_key(&format!("{}_em.png", self.prefix))
    }
}

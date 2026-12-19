use crate::{gltf_loader::load_glb_model, AvatarManifest, LoadedModel, MatSpec, PhysicsConfig};
use anyhow::{ensure, Context, Result};
use serde::de::DeserializeOwned;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Cursor, Read},
    path::Path,
};
use zip::ZipArchive;

pub struct AvatarPackage {
    pub manifest: AvatarManifest,
    pub model: LoadedModel,
    pub physics: PhysicsConfig,
}

// Archive names never become filesystem paths. Even texture lookup stays in memory.
fn safe_path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 240
        && !s.contains(['\\', ':', '\0'])
        && s.split('/').all(|p| !matches!(p, "" | "." | ".."))
}

fn read(z: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>> {
    ensure!(safe_path(name), "无效的包内路径");
    let mut f = z
        .by_name(name)
        .with_context(|| format!("包内缺少 {name}"))?;
    ensure!(
        f.is_file() && !f.is_symlink() && f.size() <= limit,
        "文件无效或过大 {name}"
    );
    let mut bytes = Vec::new();
    (&mut f).take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == f.size(), "文件大小不匹配");
    Ok(bytes)
}
fn json<T: DeserializeOwned>(z: &mut ZipArchive<File>, name: &str) -> Result<T> {
    crate::strict_json::parse(&read(z, name, 2 << 20)?)
        .and_then(serde_json::from_value)
        .with_context(|| format!("无效配置 {name}"))
}
fn validate(m: &AvatarManifest) -> Result<()> {
    use crate::actions::valid_id;
    ensure!(m.schema_version == 2, "仅支持 .avatar 2");
    ensure!(valid_id(&m.id), "无效模型 ID");
    ensure!(
        !m.name.trim().is_empty()
            && m.name.len() <= 160
            && m.author.len() <= 256
            && m.license
                .as_ref()
                .is_none_or(|l| !l.trim().is_empty() && l.len() <= 512),
        "模型名称、作者或授权声明无效"
    );
    let parts = m.version.split('.').collect::<Vec<_>>();
    ensure!(
        parts.len() == 3
            && parts.iter().all(|n| !n.is_empty()
                && n.len() <= 9
                && n.bytes().all(|b| b.is_ascii_digit())
                && (n.len() == 1 || !n.starts_with('0'))),
        "version 应为主.次.修订"
    );
    ensure!(
        m.extensions.len() <= 32
            && m.extensions
                .keys()
                .all(|k| k.len() <= 128 && k.contains('.') && k.split('.').all(valid_id)),
        "extensions 需要分域名称"
    );
    ensure!(
        safe_path(&m.model)
            && safe_path(&m.textures_dir)
            && m.preview
                .as_ref()
                .is_none_or(|v| v.ends_with(".png") && safe_path(v))
            && [&m.materials, &m.physics]
                .into_iter()
                .flatten()
                .all(|v| v.ends_with(".json") && safe_path(v)),
        "包路径或文件类型无效"
    );
    ensure!(m.model.ends_with(".glb"), "glb 格式需要 .glb 主资源");
    ensure!(
        (0.0..=90.).contains(&m.rig.jaw_max_deg)
            && m.rig.face.len() <= 256
            && m.rig.torso.len() <= 32,
        "骨架参数超限"
    );
    ensure!(
        (3.0..=600.).contains(&m.pet.interval_s) && m.pet.idle_actions.len() <= 64,
        "桌宠动作配置无效"
    );
    for id in [&m.views.bust, &m.views.full_body, &m.views.pet]
        .into_iter()
        .flatten()
    {
        ensure!(
            m.camera_presets.iter().any(|c| &c.id == id),
            "views 引用了未知镜头 {id}"
        );
    }
    for label in m
        .toggles
        .iter()
        .map(|v| &v.label)
        .chain(m.expressions.iter().map(|v| &v.label))
        .chain(m.camera_presets.iter().map(|v| &v.label))
    {
        ensure!(
            !label.trim().is_empty() && label.len() <= 160,
            "控件标签无效"
        );
    }
    for ids in [
        m.toggles.iter().map(|x| &x.id).collect::<Vec<_>>(),
        m.expressions.iter().map(|x| &x.id).collect(),
        m.camera_presets.iter().map(|x| &x.id).collect(),
    ] {
        ensure!(
            ids.len() <= 256
                && ids.iter().all(|s| valid_id(s))
                && ids.iter().collect::<HashSet<_>>().len() == ids.len(),
            "控件 ID 为空、重复或过多"
        );
    }
    let mut active_groups = HashSet::new();
    for t in &m.toggles {
        if let Some(group) = &t.exclusive_group {
            ensure!(valid_id(group), "开关 {} 的互斥组 ID 无效", t.id);
            ensure!(
                !t.default || active_groups.insert(group),
                "互斥组 {group} 有多个默认开启的开关"
            );
        }
    }
    for c in &m.camera_presets {
        ensure!(
            (1.0..=150.).contains(&c.fov_y_deg)
                && (0.01..=10000.).contains(&c.distance)
                && c.pitch.abs() < 1.57
                && c.yaw.abs() <= 6.284
                && c.target.iter().all(|v| v.abs() <= 10000.),
            "镜头参数无效"
        );
    }
    Ok(())
}
fn open(path: &Path) -> Result<(ZipArchive<File>, AvatarManifest)> {
    let f = File::open(path)?;
    ensure!(f.metadata()?.len() <= 512 << 20, "模型包超过 512 MiB");
    let mut z = ZipArchive::new(f).context("无法读取 avatar 包")?;
    ensure!(
        z.len() <= 2048 && z.file_names().all(|n| safe_path(n.trim_end_matches('/'))),
        "压缩包路径或文件数异常"
    );
    let mut paths = HashSet::new();
    ensure!(
        z.file_names()
            .all(|n| paths.insert(n.trim_end_matches('/').to_lowercase())),
        "文件名大小写冲突"
    );
    let mut total = 0u64;
    for i in 0..z.len() {
        let item = z.by_index_raw(i)?;
        ensure!(
            !item.is_symlink()
                && matches!(
                    item.compression(),
                    zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
                ),
            "仅支持普通的 Store 或 Deflate 条目"
        );
        total = total.saturating_add(item.size());
        ensure!(total <= 768 << 20, "解压后超过 768 MiB");
    }
    let raw: serde_json::Value = json(&mut z, "manifest.json")?;
    ensure!(
        raw.get("schema_version").and_then(|v| v.as_u64()) == Some(2),
        "仅支持全新 .avatar v2，请使用 schema_version = 2"
    );
    let m: AvatarManifest = serde_json::from_value(raw).context("manifest.json 字段无效")?;
    validate(&m)?;
    Ok((z, m))
}
pub fn describe(path: &Path) -> Result<(AvatarManifest, Vec<u8>)> {
    let (mut z, m) = open(path)?;
    let preview = match &m.preview {
        Some(name) => read(&mut z, name, 512 << 10)?,
        None => vec![],
    };
    if m.preview.is_some() {
        ensure!(
            image::guess_format(&preview)? == image::ImageFormat::Png,
            "预览图需要 PNG"
        );
        let (w, h) = image_size(&preview)?;
        ensure!(w <= 1024 && h <= 1024, "预览图尺寸过大");
    }
    Ok((m, preview))
}
pub(crate) fn image_size(bytes: &[u8]) -> Result<(u32, u32)> {
    Ok(image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_dimensions()?)
}
pub(crate) fn add_image<K: std::hash::Hash + Eq>(
    images: &mut HashMap<K, Vec<u8>>,
    key: K,
    data: &[u8],
) -> Result<()> {
    let (w, h) = image_size(data)?;
    ensure!(
        w <= 8192 && h <= 8192 && w > 0 && h > 0 && images.len() < 256,
        "纹理尺寸或数量超限"
    );
    let used = images.values().map(Vec::len).sum::<usize>();
    ensure!(used + data.len() <= 256 << 20, "贴图文件总量超限");
    images.insert(key, data.to_owned());
    Ok(())
}
impl AvatarPackage {
    pub fn inspect(&self) -> Result<serde_json::Value> {
        let rig = crate::RigAnimState::new(&self.model, &self.manifest)?;
        let mut morphs = self.model.morph_name_to_idx.keys().collect::<Vec<_>>();
        morphs.sort();
        let meshes = self
            .model
            .primitives
            .iter()
            .map(|p| &p.mesh_name)
            .collect::<std::collections::BTreeSet<_>>();
        // Include the actual axes and rest geometry so a device bridge can
        // calibrate without guessing bone names or parsing the source GLB.
        let sk = &self.model.skeleton;
        let mut bind_pose = std::collections::BTreeMap::new();
        for (&role, &id) in &rig.body.indices {
            let bone = &sk.bones[id];
            let mut cursor = bone.parent;
            let mut parent_role = None;
            while let Some(p) = cursor {
                if let Some((&key, _)) = rig.body.indices.iter().find(|(_, i)| **i == p) {
                    parent_role = Some(key);
                    break;
                }
                cursor = sk.bones[p].parent;
            }
            bind_pose.insert(
                role,
                serde_json::json!({
                    "bone": bone.name,
                    "parent_role": parent_role,
                    "parent_bone": bone.parent.map(|p| &sk.bones[p].name),
                    "local_rotation": bone.rest_local_rot.to_array(),
                    "world_rotation": sk.world_rot(id).to_array(),
                    "world_position": sk.world_pos(id).to_array(),
                }),
            );
        }
        Ok(serde_json::json!({
            "bind_pose": bind_pose,
            "screen_root_unit_m": rig.body.screen_root_unit_m(),
            "capabilities": rig.capabilities(self),
            "first_person":rig.first_person.as_ref().map(|fp| serde_json::json!({
                "position_m":fp.rest.position.to_array(), "forward":fp.rest.forward.to_array(),
                "up":fp.rest.up.to_array()
            })),
            "name":self.manifest.name,"license":self.manifest.license,"author":self.manifest.author,
            "schema_version":self.manifest.schema_version,
            "rig":self.manifest.rig, "camera_presets":self.manifest.camera_presets,
            "expressions":self.manifest.expressions.iter().map(|e|&e.id).collect::<Vec<_>>(),
            "toggles":self.manifest.toggles.iter().map(|e|&e.id).collect::<Vec<_>>(),
            "physics":{"chains":self.physics.phys_bones.len(),"colliders":self.physics.colliders.len(),"constraints":self.physics.constraints.len()},
            "pet":self.manifest.pet,
            "id":self.manifest.id,"version":self.manifest.version,"kind":self.manifest.kind,
            "joints":rig.body.indices.keys().collect::<Vec<_>>(),"segments":rig.body.segments(),
            "bones":self.model.skeleton.bones.iter().map(|b| &b.name).collect::<Vec<_>>(),
            "torso_joints":rig.torso_joints(),"morphs":morphs,"meshes":meshes,
            "actions":rig.actions.clips.iter().map(|c|&c.id).collect::<Vec<_>>(),
            "views":self.manifest.views,"face_bindings":self.manifest.rig.face.len(),
        }))
    }
    pub fn load(path: &Path) -> Result<Self> {
        let (mut z, manifest) = open(path)?;
        if let Some(preview) = &manifest.preview {
            let bytes = read(&mut z, preview, 512 << 10)?;
            ensure!(
                image::guess_format(&bytes)? == image::ImageFormat::Png,
                "预览图需要 PNG"
            );
            let (w, h) = image_size(&bytes)?;
            ensure!(w <= 1024 && h <= 1024, "预览图尺寸过大");
            image::load_from_memory(&bytes).context("预览图数据损坏")?;
        }
        let physics: PhysicsConfig = match &manifest.physics {
            Some(p) => json(&mut z, p)?,
            None => PhysicsConfig::default(),
        };
        ensure!(
            physics.version == 1
                && physics.phys_bones.len() <= 512
                && physics.colliders.len() <= 512
                && physics.constraints.len() <= 512,
            "物理配置异常"
        );
        let mut model = {
            let bytes = read(&mut z, &manifest.model, 256 << 20)?;
            std::panic::catch_unwind(|| load_glb_model(&bytes))
                .map_err(|_| anyhow::anyhow!("GLB 数据损坏"))??
        };
        if let Some(p) = &manifest.materials {
            let specs: Vec<MatSpec> = json(&mut z, p)?;
            for s in specs {
                ensure!(
                    !s.name.is_empty() && model.materials.insert(s.name.clone(), s).is_none(),
                    "材质名称重复或为空"
                );
            }
        }
        let prefix = format!("{}/", manifest.textures_dir);
        let names: Vec<_> = z
            .file_names()
            .filter(|n| n.starts_with(&prefix) && n.ends_with(".png"))
            .map(str::to_owned)
            .collect();
        for name in names {
            let data = read(&mut z, &name, 64 << 20)?;
            ensure!(
                image::guess_format(&data)? == image::ImageFormat::Png,
                "贴图需要 PNG {name}"
            );
            add_image(&mut model.textures, name[prefix.len()..].to_string(), &data)?;
        }
        let mut pixels = 0u64;
        for data in model.images.values().chain(model.textures.values()) {
            let (w, h) = image_size(data)?;
            pixels += u64::from(w) * u64::from(h);
            ensure!(pixels <= 160_000_000, "纹理总像素过大");
            image::load_from_memory(data).context("贴图解码失败")?;
        }
        crate::validation::references(&manifest, &model, &physics)?;
        Ok(Self {
            manifest,
            model,
            physics,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths() {
        for p in ["../a", "C:/file", "/etc", "a\\b", "", "a//b", "a/../b"] {
            assert!(!safe_path(p))
        }
        assert!(safe_path("textures/金.png"));
    }
    #[test]
    fn only_explicit_v2_contract() {
        let m = serde_json::json!({"schema_version":2,"id":"demo","name":"Demo","kind":"glb","version":"1.0.0","model":"demo.glb"});
        assert!(validate(&serde_json::from_value(m.clone()).unwrap()).is_ok());
        let mut old = m.clone();
        old["rig"] = serde_json::json!({"head_bone":"old"});
        assert!(serde_json::from_value::<AvatarManifest>(old).is_err());
    }
    #[test]
    fn schema() {
        let mut m = AvatarManifest {
            id: "demo".into(),
            name: "Demo".into(),
            ..Default::default()
        };
        assert!(validate(&m).is_ok());
        m.id = "../xx".into();
        assert!(validate(&m).is_err());
        m.id = "demo".into();
        m.schema_version = 1;
        assert!(validate(&m).is_err());
    }
}

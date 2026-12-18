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
    serde_json::from_slice(&read(z, name, 2 << 20)?).with_context(|| format!("无效配置 {name}"))
}
fn validate(m: &AvatarManifest) -> Result<()> {
    ensure!(m.schema_version == 1, "不支持的包版本");
    ensure!(
        !m.id.is_empty()
            && m.id.len() <= 64
            && m.id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'),
        "无效模型 ID"
    );
    ensure!(
        !m.name.trim().is_empty()
            && m.name.len() <= 160
            && safe_path(&m.model)
            && safe_path(&m.textures_dir),
        "模型名称或路径无效"
    );
    for ids in [
        m.toggles.iter().map(|x| &x.id).collect::<Vec<_>>(),
        m.expressions.iter().map(|x| &x.id).collect(),
        m.camera_presets.iter().map(|x| &x.id).collect(),
    ] {
        ensure!(
            ids.len() <= 256
                && ids.iter().all(|s| !s.is_empty())
                && ids.iter().collect::<HashSet<_>>().len() == ids.len(),
            "控件 ID 为空、重复或过多"
        );
    }
    for c in &m.camera_presets {
        ensure!(
            (1.0..=150.).contains(&c.fov_y_deg)
                && (0.01..=10000.).contains(&c.distance)
                && c.pitch.abs() < 1.57,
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
    let mut total = 0u64;
    for i in 0..z.len() {
        total = total.saturating_add(z.by_index_raw(i)?.size());
        ensure!(total <= 768 << 20, "解压后超过 768 MiB");
    }
    let raw: serde_json::Value = json(&mut z, "manifest.json")?;
    ensure!(
        raw.get("schema_version").and_then(|v| v.as_u64()) == Some(1),
        "需要 schema_version = 1"
    );
    let m: AvatarManifest = serde_json::from_value(raw)?;
    validate(&m)?;
    Ok((z, m))
}
pub fn describe(path: &Path) -> Result<(AvatarManifest, Vec<u8>)> {
    let (mut z, m) = open(path)?;
    let preview = match &m.preview {
        Some(name) => read(&mut z, name, 512 << 10)?,
        None => vec![],
    };
    if !preview.is_empty() {
        let (w, h) = image_size(&preview)?;
        ensure!(w <= 1024 && h <= 1024, "预览图尺寸过大");
    }
    Ok((m, preview))
}
fn image_size(bytes: &[u8]) -> Result<(u32, u32)> {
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
    pub fn load(path: &Path) -> Result<Self> {
        let (mut z, manifest) = open(path)?;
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
        let bytes = read(&mut z, &manifest.model, 256 << 20)?;
        let mut model = std::panic::catch_unwind(|| load_glb_model(&bytes))
            .map_err(|_| anyhow::anyhow!("GLB 数据损坏"))??;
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
            add_image(&mut model.textures, name[prefix.len()..].to_string(), &data)?;
        }
        let mut pixels = 0u64;
        for data in model.images.values().chain(model.textures.values()) {
            let (w, h) = image_size(data)?;
            pixels += u64::from(w) * u64::from(h);
            ensure!(pixels <= 160_000_000, "纹理总像素过大");
        }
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
        m.schema_version = 2;
        assert!(validate(&m).is_err());
    }
}

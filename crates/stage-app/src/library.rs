use crate::settings_window::{app_data_dir, log_line};
use anyhow::{ensure, Result};

#[derive(Debug)]
pub enum ImportError {
    Duplicate,
    WrongFile,
    Install,
}
impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Duplicate => "角色库里已经有这个角色。请直接在角色库中选择。",
            Self::WrongFile => "请选择后缀为 .avatar 的角色文件。",
            Self::Install => "无法添加角色。请确认磁盘有足够空间，角色文件夹可以保存文件。",
        })
    }
}
impl std::error::Error for ImportError {}

pub fn open_error(error: &anyhow::Error) -> String {
    if let Some(reason) = error.downcast_ref::<ImportError>() {
        return reason.to_string();
    }
    if let Some(io) = error.downcast_ref::<std::io::Error>() {
        match io.kind() {
            std::io::ErrorKind::NotFound => return "找不到角色文件，请刷新角色库后重试。".into(),
            std::io::ErrorKind::PermissionDenied => {
                return "无法读取角色文件，请检查文件权限。".into()
            }
            _ => {}
        }
    }
    "无法打开角色，请确认文件完整且适用于当前版本。".into()
}
use serde::Serialize;
use stage_core::package::describe;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Clone)]
pub struct Entry {
    pub id: String,
    pub name: String,
    bust: bool,
    full_body: bool,
    first_person: bool,
    version: String,
    author: String,
    preview: String,
    #[serde(skip)]
    pub path: PathBuf,
}
impl Entry {
    pub fn read(path: PathBuf) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("avatar")),
            ImportError::WrongFile
        );
        let (m, preview) = describe(&path)?;
        use stage_core::body::Joint::{LeftEye, RightEye};
        let has = |j| m.rig.humanoid.contains_key(&j);
        let first_person = stage_core::fitting::BodyFit::torso_mapped(has)
            && (m
                .first_person
                .as_ref()
                .is_some_and(|fp| fp.eye_offset_m.is_some())
                || (has(LeftEye) && has(RightEye)));
        Ok(Self {
            id: m.id,
            name: m.name,
            bust: m.views.bust.is_some(),
            full_body: m.views.full_body.is_some(),
            first_person,
            version: m.version,
            author: m.author,
            preview: base64::encode(preview),
            path,
        })
    }
    pub fn install(&mut self) -> Result<()> {
        let dest = user_models().join(format!("pack-{}.avatar", self.id));
        if self.path.canonicalize().ok() != dest.canonicalize().ok() {
            ensure!(!dest.exists(), ImportError::Duplicate);
            let tmp = dest.with_extension("tmp");
            use anyhow::Context;
            fs::copy(&self.path, &tmp).context(ImportError::Install)?;
            fs::rename(tmp, &dest).context(ImportError::Install)?;
        }
        self.path = dest;
        Ok(())
    }
}
pub fn user_models() -> PathBuf {
    let path = app_data_dir().join("models");
    let _ = fs::create_dir_all(&path);
    path
}
pub fn profile(id: &str) -> PathBuf {
    app_data_dir()
        .join("profiles")
        .join(format!("avatar-{id}.json"))
}
pub fn active() -> PathBuf {
    app_data_dir().join("active.txt")
}
pub fn scan() -> Vec<Entry> {
    let mut entries = std::collections::BTreeMap::new();
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().unwrap_or_else(|| Path::new("."));
    let bundled = dir.join("models");
    let mut dirs = Vec::new();
    if dir.parent().is_some_and(|d| d.ends_with("target")) {
        dirs.push(dir.join("../../release/models"));
    }
    // Bundled packages override the development fallback. A user-installed
    // package with the same id always takes precedence over both.
    dirs.push(bundled);
    dirs.push(user_models());
    for d in dirs {
        for item in fs::read_dir(d).into_iter().flatten().flatten() {
            let path = item.path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("avatar"))
            {
                continue;
            }
            match Entry::read(path) {
                Ok(e) => {
                    entries.insert(e.id.clone(), e);
                }
                Err(e) => log_line(&format!("跳过无效模型包 {e:#}")),
            }
        }
    }
    entries.into_values().collect()
}

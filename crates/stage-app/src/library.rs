use crate::settings_window::{app_data_dir, log_line};
use anyhow::{ensure, Result};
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
            "请选择 .avatar 文件"
        );
        let (m, preview) = describe(&path)?;
        Ok(Self {
            id: m.id,
            name: m.name,
            version: m.version,
            author: m.author,
            preview: base64::encode(preview),
            path,
        })
    }
    pub fn install(&mut self) -> Result<()> {
        let dest = user_models().join(format!("pack-{}.avatar", self.id));
        if self.path.canonicalize().ok() != dest.canonicalize().ok() {
            ensure!(
                !dest.exists(),
                "此 ID 已导入。要更新模型，请在用户模型目录替换对应的 .avatar 文件，再刷新模型库。"
            );
            let tmp = dest.with_extension("tmp");
            fs::copy(&self.path, &tmp)?;
            fs::rename(tmp, &dest)?;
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
    let mut dirs = vec![bundled];
    if dir.parent().is_some_and(|d| d.ends_with("target")) {
        dirs.push(dir.join("../../release/models"));
    }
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

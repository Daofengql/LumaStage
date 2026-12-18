# .avatar v1

资源包是使用 Store 或 Deflate 的 ZIP 文件，扩展名为 `.avatar`。包根目录直接放 `manifest.json` 和 GLB。所有 JSON 使用 UTF-8，包内相对路径用正斜杠。包不加载脚本，也不需要解压到磁盘。

## 最小包

创建目录 `demo`，放入 `model.glb` 和以下 `manifest.json`。

```json
{
  "schema_version": 1,
  "id": "sample-01",
  "name": "示例模型",
  "version": "1.0.0",
  "author": "Studio",
  "model": "model.glb"
}
```

```powershell
python scripts/package.py .\demo .\sample.avatar
```

也可以直接选中目录里的文件压缩成 ZIP，再改扩展名。模型 ID 为 1–64 位小写英文字母、数字、短横线或下划线。模型升级保留 ID，独立角色使用新 ID。无指定镜头时按模型包围盒自动适配，无物理文件时使用空配置。

## 可选内容

```text
manifest.json
model.glb
preview.png
textures/
materials.json
physics.json
```

下面是可合并到清单的字段，文件项需要有对应的文件。

```json
{
  "preview": "preview.png",
  "textures_dir": "textures",
  "materials": "materials.json",
  "physics": "physics.json",
  "toggles": [
    {"id":"hat","label":"帽子","match_meshes":["HatMesh"],"default":true}
  ],
  "expressions": [
    {"id":"happy","label":"开心","morphs":{"MouthSmile":0.9},"jaw_deg":3}
  ],
  "camera_presets": [
    {"id":"portrait","label":"半身","target":[0,1.4,0],"distance":2.4,"yaw":0,"pitch":0.03,"fov_y_deg":34}
  ],
  "rig": {
    "head_bone":"Skull","neck_bone":"NeckJoint","jaw_bone":"LowerJaw",
    "jaw_max_deg":22,"morph_smile":"MouthSmile","morph_blink":"CloseEyes"
  }
}
```

- 每类控件使用独立、不重复的 ID。开关按网格名称子串匹配。任一匹配开关关闭时隐藏对应网格和投影。
- 预设表情驱动命名的形变目标及下颌。形变目标读取 GLB 的 mesh.extras.targetNames，未命名时使用 Target_0、Target_1 等。骨骼和形变映射可省略，未配置的通道不绑定。完整字段见 [RigMapping](crates/stage-core/src/avatar_manifest.rs)。
- 镜头的 yaw、pitch 用弧度，垂直视场角用度。第一个镜头用作初始与复位镜头。建议模型采用 Y 轴向上、米为单位、面向 +Z。
- 材质按 GLB 材质名匹配。无覆盖时读取内嵌的基础色贴图或基础色因子。自定义材质可指定贴图前缀，分别使用 `_bc.png`、`_n.png`、`_orm.png`、`_em.png`。支持背面前缀、MatCap、反射、清漆等参数。参考 [材质字段](crates/stage-core/src/materials.rs)。
- 物理 JSON 包含 version、colliders、phys_bones 和 constraints。参考 [物理配置字段](crates/stage-core/src/physics_config.rs)。
- v1 支持静态或单蒙皮 GLB 三角网格、最多 256 个蒙皮关节。模型缓冲与 GLB 引用的图像须内嵌。当前没有通用动画片段播放器、完整 glTF 扩展或 VRM、Live2D 直接导入。
- 包上限 512 MiB，解压总量上限 768 MiB，最多 2048 个条目。GLB 上限 256 MiB，单个 JSON 上限 2 MiB。预览建议使用 320 × 320 PNG，上限 1024 × 1024 且不超过 512 KiB。单张纹理最长边 8192，总像素不超过 1.6 亿。

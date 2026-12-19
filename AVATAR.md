# LumaStage 角色资源包规范 2

**运行时仅接受 `schema_version: 2`。** 扩展名为 `.avatar`，内容是自包含的 ZIP，根目录必须有 UTF-8 的 `manifest.json`。引擎只解释数据，不加载包内程序。包描述角色拥有哪些关节、形变、镜头和动作。输入设备、追踪算法、校准、窗口位置和用户偏好留在引擎侧。

## 从一个能运行的示例开始

| 用途 | 可直接复制的源目录 | 核心能力 |
|---|---|---|
| 3D 胸像直播 | [nova-studio](examples/avatars/nova-studio/manifest.json) | 脊柱与头颈、眼睑与口型、胸像镜头 |
| 全身追踪与设备接入 | [nova-motion](examples/avatars/nova-motion/manifest.json) | 髋部、脊轴、四肢、动作与材质 |
| 全身追踪与斜侧取景 | [orbit-step](examples/avatars/orbit-step/manifest.json) | 另一套三维骨架比例、脚尖、斜侧面镜头与表情 |

这些原创示例按 CC0-1.0 提供。复制一个目录后先换独立的 `id`，再替换模型和映射。只有重新生成示例美术才需要 Pillow 和 `scripts/make_samples.py`。

```powershell
python scripts/package.py examples/avatars/orbit-step target/step.avatar
& .\release\LumaStage.exe --validate .\target\step.avatar --report .\target\step.json | Out-Host
& .\release\LumaStage.exe --model .\target\step.avatar --verify-dir .\target\step-check | Out-Host
```

打包器用 Python 3.10+ 标准库，按引用收集文件，固定 ZIP 排序和时间，拒绝重复 JSON 键。默认写到 `release/models/<id>.avatar`。先打临时包，调用 `release/LumaStage.exe` 校验，通过后替换目标。开发时用 `--engine target/debug/LumaStage.exe`。仅在缺少运行时时使用 `--archive-only`，此时不保证可加载。正式分发前必须跑运行时校验。校验命令和离屏渲染都不会安装角色。

## 清单与版本

[主清单 Schema](schemas/manifest-v2.schema.json) 使用 JSON Schema Draft 2020-12。未声明字段会被拒绝。JSON 数组按声明顺序解释，对象键必须唯一，嵌套映射也会检查重复键。模型版本与包格式版本分别管理。将来如需破坏性修改，会使用新的 `schema_version`。工具私有元数据放入 `extensions`，不参与求解。

下面的最小清单可用于仅展示静态几何的包，根目录还需放置有效的 `model.glb`。

```json
{
  "schema_version": 2,
  "kind": "glb",
  "id": "example-displays",
  "version": "1.0.0",
  "name": "展示角色",
  "model": "model.glb"
}
```

| 字段 | 规则 |
|---|---|
| `schema_version`、`kind` | 必填。整数 2，主模型类型固定为 `glb` |
| `id`、`version`、`name`、`model` | 必填。稳定 ID、三段十进制版本、非空显示名、包内主文件路径 |
| `author`、`license` | 可选，分别最多 256、512 字节。建议填写 SPDX 标识或许可说明 |
| `preview` | 可选，PNG，最多 512 KiB，每边不超过 1024 px |
| `first_person` | 可选。指定[第一视角绑定](#第一视角绑定)和网格可见性 |
| `rig` | 关节、躯干、面部和下颌绑定。缺省为空 |
| `camera_presets`、`views` | 镜头数据和用途映射 |
| `expressions`、`toggles` | 预设表情和可见性开关 |
| `actions`、`pet` | 自定义短动作和桌宠行为 |
| `materials`、`textures_dir`、`physics` | 可选。第一项和第三项分别指向材质和物理 JSON，纹理目录默认 `textures` |
| `extensions` | 最多 32 个键，如 `studio.example`。至少两段，各段满足 ID 规则，整个键最多 128 字节 |

ID 只允许 1–64 个小写 ASCII 字母、数字、下划线和短横线。各类控件分别使用独立、唯一的 ID。以 `@` 开头的 ID 由引擎保留。版本每段 1–9 位，不允许多余前导零。显示名和控件标签最多 160 个 UTF-8 字节。JSON Schema 的字符串长度按字符计，运行时还检查字节预算、数值和跨文件引用。以 `--validate` 结果为准。

路径相对于 ZIP 根目录，区分大小写，只用 `/`。不接受空段、点段、父目录、驱动器号、反斜杠、绝对路径和大小写冲突。路径最多 240 个 UTF-8 字节。只允许普通 Store 或 Deflate 条目，不允许符号链接。单包上限 512 MiB、2048 项、展开合计 768 MiB。每个 JSON 最多 2 MiB。贴图边长最多 8192 px，独立 PNG 文件最多 64 MiB。内嵌图像和外置纹理各最多 256 份、256 MiB，所有图像合计最多 1.6 亿像素。

## 坐标和关节

世界坐标为右手系。正面取景时 X 向画面右，Y 向上，Z 朝相机，1 单位为 1 米。左右一律取角色自身的左右。角色正对相机时，左臂在画面右侧。预览镜像只影响显示。相机和实时输入角度使用弧度，名字中有 `deg` 或 `degrees` 的量使用度。四元数按 `[x,y,z,w]` 排列。导出时应用比例，保持关节可逆，推荐骨架等比缩放。

```json
{
  "humanoid": {"spine":"back_a","chest":"back_b","neck":"n","head":"h"},
  "torso": [{"bone":"back_a","weight":1},{"bone":"back_b","weight":2}],
  "face": [
    {"channel":"blink_left","morph":"lid_L"},
    {"channel":"blink_right","morph":"lid_R"},
    {"channel":"jaw_open","morph":"open","gain":0.85}
  ],
  "jaw_max_deg":24
}
```

上面是 `rig` 的值。映射只使用包内真实、唯一、能影响蒙皮的骨骼名，禁止一根骨骼同时占据两个标准角色。允许中间辅助骨、缺省角色和独立根。同一条解剖链的远端不能成为近端的祖先。无关分支不受清单顺序限制，求解按模型实际的父子层级进行。引擎不按文件名或建模软件骨名猜测绑定。

| 标准角色 | 说明 |
|---|---|
| `hips`、`spine`、`chest`、`neck`、`head` | 髋部位移、骨盆和脊轴。无髋部时忽略根位移 |
| `jaw`、`left_eye`、`right_eye`、`tail` | 下颌、眼球和尾部。也可通过形变表达嘴眼 |
| `left_` 或 `right_` 加 `shoulder`、`upper_arm`、`lower_arm`、`hand` | 锁骨、上臂、前臂和手 |
| 同样前缀加 `upper_leg`、`lower_leg`、`foot`、`toes` | 大腿、小腿、脚和脚尖 |
| 例如 `left_index_proximal` | 左右各五指 `thumb/index/middle/ring/little`，各有 `proximal/intermediate/distal` 三节，供设备驱动 |

完整的 55 个角色见主清单 Schema 中的 `$defs.role`。画面方向需要相邻的起点和终点均有映射，起点是终点的祖先且位置不重合。手臂按肩 → 上臂 → 前臂 → 手，腿按大腿 → 小腿 → 脚 → 脚尖。仅有上臂映射时仍可接收旋转，无法从一个点确定肢段方向。胸像可只声明脊轴和表情。未声明的能力不会报错，声明了却找不到目标会拒绝整个包。

`torso` 是单独的肩髋转向分配链，最多 32 节，按父到子列出，权重每项 0.0001–1000，引擎按总和归一化。可以与 `spine`、`chest` 共用骨骼，也可以使用额外辅助骨。没有此链时，摄像头侧倾与转身仅供预览，设备仍能直接驱动关节。提供头部角度时会补偿躯干给头部带来的旋转。只有身体或表情权重时，头部保留父骨继承和关节驱动。

## 面部、表情与部件

`rig.face` 最多 256 个绑定。每项有 `channel`、`morph` 和可选 `gain`，增益 0–4，默认 1。相同通道可驱动多个目标，多个通道驱动同一目标时取最大值，重复的通道与目标组合无效。形变按同名目标作用于所有图元。权重限制在 0–1。

| 语义 | 通道 |
|---|---|
| 眨眼 | `blink`、`blink_left`、`blink_right` |
| 嘴鼻 | `jaw_open`、`smile`、`snarl` |
| 眉毛 | `brow_up`、`brow_up_left`、`brow_up_right`、`brow_down`、`brow_down_left`、`brow_down_right` |
| 视线 | `look_left`、`look_right`、`look_up`、`look_down` |
| 头部转向形变 | `turn_left`、`turn_right` |

双侧合并通道取两边平均值。左、下分别取负方向幅值，右、上取正方向幅值。下颌骨可同时由 `jaw_max_deg` 控制，范围 0–90°，默认 24°。使用嘴型形变时可将下颌角设为 0。

```json
{
  "expressions":[{"id":"wink","label":"单眼眨眼","morphs":{"lid_L":1}}],
  "toggles":[{"id":"hat","label":"帽子","meshes":["hat","ribbon"],"default":true}]
}
```

每类最多 256 项。表情只覆盖列出的目标，其他通道继续追踪。每项最多 256 个形变，可选 `jaw_deg` 需要在角色中映射 `jaw`。省略时继续使用实时张嘴角度，显式填 0 会取消实时张嘴角度。允许 −90° 到 90° 的正负角度，按世界 X 轴旋转。该字段不接受 null。开关精确匹配 GLB 网格名，每个绑定 1–256 项。多个开关关联同一网格时，任一关闭即隐藏。

## 镜头、动作和桌宠

```json
{
  "camera_presets":[
    {"id":"wide","label":"全身","target":[0,1,0],"distance":3.5},
    {"id":"close","label":"胸像","target":[0,1.4,0],"distance":1.95}
  ],
  "views":{"bust":"close","full_body":"wide","pet":"wide"},
  "actions":[{
    "id":"hello","label":"问好","duration":1,
    "tracks":[{"kind":"rotation","bone":"h","keys":[
      {"t":0,"degrees":[0,0,0]},
      {"t":0.5,"degrees":[0,0,12]},
      {"t":1,"degrees":[0,0,0]}
    ]}]
  }],
  "pet":{"tap_action":"hello","idle_actions":["@tilt","hello"],"interval_s":24}
}
```

- 镜头最多 256 个。`target` 为世界中心，`distance` 为距离 0.01–10000，`yaw`、`pitch` 默认 0，绝对值分别不超过 6.284、严格小于 1.57。`fov_y_deg` 默认 36，范围 1–150。正交高度等于两倍距离乘以半视角的正切。
- 初次使用或复位选择第一个镜头，缺省时按模型包围盒适配。`views` 引用已有镜头。桌宠依次选择 `pet`、`full_body`、自动适配。切换取景不会启停摄像头。
- 绑定头或颈可用 `@nod`、`@tilt`。具备任一侧的上臂、前臂和手可用 `@wave`。挥手从当前姿势开始，优先选右手，动作结束时释放手臂。只有实际可用的内置动作可以被包引用。
- 自定义动作最多 64 个，每个 0.1–30 秒、1–64 条轨道。每轨 2–512 个关键帧，整个包最多 16384 帧。时间从 0 严格递增到 `duration`，禁止重复目标。单次只播放一个动作，首尾淡入淡出。重播或播放另一动作会重新计时。
- `rotation` 的 `degrees:[x,y,z]` 每轴 ±180°，按 YXZ 生成四元数，球面插值后叠加在当前局部旋转上。`morph` 使用 `morph` 目标名和 `{"t":0,"weight":0}` 格式的权重帧。两类轨道均使用平滑插值。
- 桌宠点击播放 `tap_action`，缺省选第一个可用动作。空闲轮播 `idle_actions`，最多 64 项，默认空。间隔 3–600 秒，默认 24 秒。拖动、有效实时输入、关闭待机时停止自动动作，手动动作可与实时姿态叠加。桌宠状态和大小在本机保存。

## 一套骨架，两种追踪方式

所有角色使用 3D 模型。二维全身追踪描述的是输入和约束空间。包内无需重复提供另一套模型、关节或动作。摄像头追踪、外接设备和桌宠共享骨架、蒙皮、形变、深度遮挡、光照和物理。

- 二维输入以当前舞台镜头的画面为准。引擎按实际输出窗口的宽高比求解，摄像头画幅和内部渲染分辨率可以不同。旋转、平移、缩放、切换正交或透视镜头，以及进入桌宠，都会使用当帧的镜头重新计算。
- 每个已绑定的肢段用起点和终点的投影方向对齐输入。正交使用平行的视线，透视使用从肢段起点指向镜头的射线。保留沿该射线的分量，在接近重合时留出可见的投影。只旋转关节，保留骨骼局部位移、比例和原有层级。推荐骨骼使用等比缩放，以保持世界空间的骨长。
- 位置跟随需要 `hips`。以绑定姿势中髋部到左右上臂起点中点的距离为一个单位。缺少成对的上臂时依次使用颈部、胸部，没有有效参照时按 0.5 米处理。水平和垂直分量沿当前镜头的右轴和上轴移动。校验报告中的 `package.screen_root_unit_m` 给出一个单位对应的米数。未绑定髋部时为 null。
- 三维设备通过 [控制协议](CONTROL.md) 发送绑定或世界空间的四元数和世界位移。镜头仅影响这些三维动作的显示。角色也可只接收躯干或部分关节。清单内的镜头名称、姿态和追踪范围彼此独立。

## 第一视角绑定

全身角色可在清单顶层提供 `first_person`。下例使用「星芽 · 动捕」的眼位，制作其他角色时需从该角色的绑定姿势测得。

```json
{
  "eye_offset_m": [0, 0.257, 0.323],
  "forward": [0, 0, 1],
  "up": [0, 1, 0],
  "hide_meshes": [],
  "keep_meshes": []
}
```

- 第一视角需要 `rig.humanoid` 映射 `head`、`hips`、`left_upper_arm`、`right_upper_arm`。肩关节与髋部中心需要形成稳定的三角形。绑定完整的左右臂、腕、腿、踝可分别拟合四肢。只有胸像、只有镜头预设或未绑定的展示模型不能开启。
- `eye_offset_m` 是绑定姿势中，双眼中心减去头骨原点的向量。使用模型世界轴，单位米，分量在 ±10 以内。省略时取 `left_eye` 和 `right_eye` 两骨骼的绑定中点。已绑定双眼与头部的包可省略整个对象。显式声明但无法找到眼位或头部会导致校验失败。
- `forward` 和 `up` 同样按绑定空间填写，默认分别是 +Z 和 +Y。两者必须非零且不能平行。视线依据头部相对绑定姿势的变化求出，眼球转动不会移动镜头。角色包提供初始眼位，佩戴者校准和三维设备负责最终尺度和位置。
- 引擎默认隐藏头部、下颌、眼球及其下级骨骼影响的面。三角形中任一顶点的这些权重之和达到 0.5 即隐藏该三角形，头身合并的网格可保留身体部分。用 `hide_meshes` 额外隐藏遮挡镜头的发片或饰物，`keep_meshes` 让指定网格免于自动过滤。两个列表各最多 256 项，按网格名精确匹配，禁止重复、交叉和未知名称。舞台部件开关仍有效。
- 佩戴者拟合只调整当帧的蒙皮。针对头身比例差别较大的角色，建议实际检查领口、袖口、手掌、鞋尖以及脖子附近的过渡。打包时无需为不同身高复制模型。设备标定数据保存在本机。

运行 `--validate` 查看 `package.first_person` 中的绑定眼位和方向。支持第一视角时，`--verify-dir` 输出 `13_eyes_hands.png` 到 `16_eyes_rotation.png`，分别检查举手、低头、平视和仅有旋转输入时的画面。报告 `verify_audit.json` 的 `first_person` 列出拟合后的眼位、关节中心与模拟目标的距离（米）、投影落在画面内的手脚位置（像素）。投影落入画面仍可能被其他部件遮住，需要结合图像检查。

## 3D GLB、材质和物理

`kind: "glb"` 使用带 BIN 块的 glTF 2.0 GLB。只装载内嵌缓冲和图像，使用三角网格、第一套 UV、每顶点最多四个关节权重。蒙皮图元必须有 `JOINTS_0` 与 `WEIGHTS_0`，索引必须有效，正总权重会归一化。静态展示允许无蒙皮。多蒙皮共享关节时逆绑定矩阵应一致。建议导出基础 glTF，烘焙不受支持的材质、约束和压缩扩展。必需扩展会被拒绝。

- 总计最多 8192 个节点、256 组蒙皮、256 个不同的蒙皮关节、4096 个图元、400 万顶点、1600 万索引、1200 万个形变顶点。主文件不超过 256 MiB。网格名称缺省时使用节点名。形变名取 `mesh.extras.targetNames`，缺省时使用从 0 开始的 `Target_0` 等名称。请以报告里的实际名称为准。
- [材质配置](schemas/materials-v1.schema.json) 是数组，按材质 `name` 覆盖。缺省使用 GLB 基础色或贴图。非空 `prefix` 要求纹理目录下存在 `<prefix>_bc.png`，可配 `_n.png`、`_orm.png`、`_em.png`。可选 `backface_prefix` 指定背面，`matcap` 使用相对于纹理目录的完整 PNG 名。可调双面、调色板采样、毛发标志、法线、反射、高光、涂层和发光强度。直接粗糙度 `direct_roughness` 取 0–1。未映射材质保持默认。灯光与后处理由用户预设管理。
- [物理配置](schemas/physics-v1.schema.json) 的 `version` 为 1，必须列出 `colliders`、`phys_bones`、`constraints` 三个数组，每类最多 512 项。距离和半径使用米。球体需要骨骼和正半径。胶囊还需要正高度，可沿 `child_bone` 方向，缺省朝下。偏移按绑定姿态的世界方向表示。水平面使用 `offset[1]` 指定高度，半径和其余偏移为零。
- 示例 [星芽的天线](examples/avatars/nova-motion/physics.json) 展示头部附属物如何使用球形碰撞体。物理链从 `root_bone` 出发，分支通过 `ignore_bones` 排除，保证路径唯一。单骨链可用。禁止重复驱动同一关节。半径曲线在长度 0、0.5、1 处采样。`pull`、`spring`、`immobile`、`stiffness` 均取 0–1。碰撞体用 ID 引用。旋转约束按声明顺序将源相对绑定姿态的世界旋转按权重传给目标，先声明上游约束。约束在固定步长物理解算前执行。
- 外部设备如有自己的 IK 解算器，输出关节四元数和髋部位移即可。打包不会执行 DCC 工程中的驱动器、脚本、IK 控制器或 GLB 动画时间线。

## 能力报告

运行 `--validate` 后，报告中的 `package.capabilities` 与控制台使用同一套判断。引擎根据实际绑定生成这些布尔值，清单无需填写。空绑定的静态角色可以直接展示，不自动推断骨名。能力描述角色可用的功能，不代表设备已连接或当前动作正在播放。

| 字段 | 为真时表示 |
|---|---|
| `face` | 至少一种有效的头部、眼球、下颌或面部形变响应 |
| `blink`、`follow_cursor` | 眨眼形变可以自动播放，或允许头部、视线跟随鼠标 |
| `idle` | 支持自动眨眼、转头、尾部摆动或呼吸。桌宠轮播另见 `pet.idle_actions` |
| `body` | 有躯干链或至少一个可由设备指定的关节。仅此一项不能保证支持摄像头全身动作 |
| `lean` | 有有效的躯干分配链，可响应侧倾和转向 |
| `arms`、`legs` | 至少一段手臂或腿脚可以接受平面方向。逐侧和逐段支持情况请查 `segments` |
| `first_person` | 已绑定眼位、头部、髋部和双肩，可用于三维动捕第一视角 |
| `position` | 有 `hips` 映射，支持根位移 |
| `sway`、`emission` | 角色具有物理摆动链，或有可调节的发光材质 |

镜头、表情、外观开关和小动作以对应的实际列表为准。摄像头选择、校准和微调可在没有角色时使用。只有当前角色能够使用的身体来源、自动动作、灯光和摆动选项会出现在控制台中。

## 验收

1. 在编辑器按文件类型关联 [schemas](schemas/) 中的 Schema。引用完整性由运行时检查。打包后检查报告的 `capabilities`、`joints`、[设备标定用的 `bind_pose`](CONTROL.md#为新设备标定)、`segments`、`rig`、`morphs`、`actions` 和 `views`。
2. 查看离屏测试的正面、透明、桌宠、头部和正交画面。已声明对应能力时还会输出躯干、肢体、包动作和挥手画面。检查裁切、穿插、脚底、左右和表情恢复。
   支持肢段的角色还会输出正面和两张斜侧面全身测试图。查看 `verify_audit.json` 中的 `projections`，逐项检查实际投影与目标方向的角度差。物理约束等后处理也会影响最终结果。
3. 用 [模拟设备](scripts/send_pose.py) 验证两种输入，再用摄像头校准。检查停止外设后，摄像头是否接管身体。切换二维输入与三维输入时保持同一套角色和关节名。
4. 维护引擎时运行 `python scripts/check_contracts.py --gpu target/contract-check`。需要 Python 的 jsonschema 4 和 Pillow。该命令在临时目录创建样例和错误用例。设备报文的字段和优先级见 [CONTROL.md](CONTROL.md)。

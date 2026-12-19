//! Cross-resource checks shared by headless validation, import and scene creation.
use crate::{
    actions, body::unique_bone, AvatarManifest, ColliderKind, LoadedModel, PhysicsConfig,
    RigAnimState,
};
use anyhow::{ensure, Result};
use std::collections::HashSet;

pub fn references(m: &AvatarManifest, model: &LoadedModel, physics: &PhysicsConfig) -> Result<()> {
    let sk = &model.skeleton;
    actions::validate(&m.actions, model)?;
    let rig = RigAnimState::new(model, m)?;
    for id in m.pet.idle_actions.iter().chain(&m.pet.tap_action) {
        ensure!(
            rig.actions.clips.iter().any(|c| &c.id == id),
            "桌宠引用不可用动作 {id}"
        );
    }
    let mut bindings = HashSet::new();
    for b in &m.rig.face {
        ensure!(
            bindings.insert((b.channel, &b.morph))
                && model.morph_name_to_idx.contains_key(&b.morph)
                && (0.0..=4.).contains(&b.gain),
            "重复、无效或不存在的面部映射 {:?} → {}",
            b.channel,
            b.morph
        );
    }
    for e in &m.expressions {
        ensure!(
            e.morphs.len() <= 256
                && (!e.morphs.is_empty() || e.jaw_deg.is_some())
                && e.jaw_deg.is_none_or(|deg| deg.abs() <= 90.
                    && rig.body.indices.contains_key(&crate::body::Joint::Jaw)),
            "表情参数超限 {}",
            e.id
        );
        for (name, weight) in &e.morphs {
            ensure!(
                model.morph_name_to_idx.contains_key(name) && (0.0..=1.).contains(weight),
                "表情 {} 的形变无效 {name}",
                e.id
            );
        }
    }
    for t in &m.toggles {
        let mut seen = HashSet::new();
        ensure!(
            (1..=256).contains(&t.meshes.len()) && t.off_meshes.len() <= 256,
            "开关 {} 缺少网格或数量超限",
            t.id
        );
        for name in t.meshes.iter().chain(&t.off_meshes) {
            ensure!(
                !name.trim().is_empty()
                    && seen.insert(name)
                    && model.primitives.iter().any(|p| &p.mesh_name == name),
                "开关 {} 的网格不存在或重复 {name}",
                t.id
            );
        }
    }
    ensure!(model.materials.len() <= 4096, "材质覆盖数量超限");
    for mat in model.materials.values() {
        ensure!(
            !mat.name.trim().is_empty()
                && mat.name.len() <= 160
                && mat
                    .backface_prefix
                    .as_ref()
                    .is_none_or(|name| !name.is_empty()),
            "无效材质名称或背面贴图前缀 {}",
            mat.name
        );
        if let Some(name) = &mat.matcap {
            ensure!(model.textures.contains_key(name), "缺少 MatCap 贴图 {name}");
        }
        ensure!(
            model.primitives.iter().any(|p| p.mat_name == mat.name),
            "材质未被模型使用 {}",
            mat.name
        );
        for prefix in std::iter::once(&mat.prefix)
            .chain(&mat.backface_prefix)
            .filter(|p| !p.is_empty())
        {
            ensure!(
                model.textures.contains_key(&format!("{prefix}_bc.png")),
                "材质 {} 缺少 {prefix}_bc.png",
                mat.name
            );
        }
        ensure!(
            [
                mat.em_strength,
                mat.bump_scale,
                mat.refl_str,
                mat.spec_str,
                mat.coat_str,
                mat.coat_smooth,
                mat.matcap_add
            ]
            .into_iter()
            .all(|v| (0.0..=100.).contains(&v))
                && mat.direct_roughness.is_none_or(|v| (0.0..=1.).contains(&v)),
            "材质参数无效 {}",
            mat.name
        );
    }
    let mut colliders = HashSet::new();
    for c in &physics.colliders {
        ensure!(
            actions::valid_id(&c.id)
                && colliders.insert(&c.id)
                && (0.0..=100.).contains(&c.radius)
                && (0.0..=100.).contains(&c.height)
                && c.offset.iter().all(|v| v.abs() <= 100.),
            "碰撞体定义无效 {}",
            c.id
        );
        ensure!(
            matches!(c.shape, ColliderKind::Plane) || c.bone.is_some(),
            "碰撞体缺少骨骼 {}",
            c.id
        );
        match c.shape {
            ColliderKind::Plane => ensure!(
                c.bone.is_none()
                    && c.child_bone.is_none()
                    && c.height == 0.
                    && c.radius == 0.
                    && c.offset[0] == 0.
                    && c.offset[2] == 0.,
                "平面只支持竖直偏移，请将半径和高度置零 {}",
                c.id
            ),
            ColliderKind::Sphere => ensure!(
                c.radius > 0. && c.child_bone.is_none() && c.height == 0.,
                "球体需要正半径且无轴 {}",
                c.id
            ),
            ColliderKind::Capsule => ensure!(
                c.height > 0. && c.radius > 0. && c.child_bone != c.bone,
                "胶囊需要有效轴、正高度和半径 {}",
                c.id
            ),
        }
        for name in [&c.bone, &c.child_bone].into_iter().flatten() {
            unique_bone(sk, name)?;
        }
    }
    let mut driven = HashSet::new();
    for p in &physics.phys_bones {
        let root = unique_bone(sk, &p.root_bone)?;
        ensure!(
            !p.label.trim().is_empty()
                && p.label.len() <= 160
                && p.ignore_bones.len() <= 256
                && p.colliders.len() <= 512
                && p.colliders.iter().collect::<HashSet<_>>().len() == p.colliders.len()
                && [p.pull, p.spring, p.immobile, p.stiffness]
                    .iter()
                    .all(|v| (0.0..=1.).contains(v))
                && p.gravity.abs() <= 100.
                && (0.0..=180.).contains(&p.max_angle_deg)
                && p.radius_curve.iter().all(|v| (0.0..=100.).contains(v)),
            "物理链参数无效或根节点重复 {}",
            p.label
        );
        for id in &p.colliders {
            ensure!(
                colliders.contains(id),
                "物理链 {} 引用了未知碰撞体 {id}",
                p.label
            );
        }
        let mut ignored = HashSet::new();
        for bone in &p.ignore_bones {
            let child = unique_bone(sk, bone)?;
            ensure!(
                sk.is_ancestor(root, child) && ignored.insert(child),
                "物理链 {} 忽略项无效或重复 {bone}",
                p.label
            );
        }
        let mut id = root;
        loop {
            let mut children = sk.bones[id]
                .children
                .iter()
                .copied()
                .filter(|i| !ignored.contains(i));
            let child = children.next();
            if id != root && child.is_none() {
                break;
            }
            ensure!(
                children.next().is_none(),
                "物理链 {} 存在分支，请用 ignore_bones 指定路径",
                p.label
            );
            ensure!(
                driven.insert(id),
                "物理链 {} 驱动关节冲突 {}",
                p.label,
                sk.bones[id].name
            );
            let Some(child) = child else { break };
            ensure!(
                sk.world_pos(id).distance_squared(sk.world_pos(child)) > 1e-10,
                "物理链 {} 存在重合关节",
                p.label
            );
            id = child;
        }
    }
    // Constraints are applied in declaration order. No later write may
    // invalidate the source or the parent transform of an earlier result.
    let mut previous: Vec<(usize, usize)> = Vec::new();
    for c in &physics.constraints {
        let target = unique_bone(sk, &c.target)?;
        let source = unique_bone(sk, &c.source)?;
        ensure!(
            driven.insert(target)
                && (0.0..=1.).contains(&c.weight)
                && target != source
                && !sk.is_ancestor(target, source),
            "约束目标冲突或参数无效 {}",
            c.target
        );
        ensure!(
            previous.iter().all(|&(t, s)| target != s
                && !sk.is_ancestor(target, s)
                && !sk.is_ancestor(target, t)),
            "约束循环或顺序错误，应先声明上游约束 {}",
            c.target
        );
        previous.push((target, source));
    }
    Ok(())
}

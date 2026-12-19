use crate::mesh::{LoadedModel, MorphTargetData, PrimitiveData, Vertex};
use crate::skeleton::{Bone, Skeleton};
use anyhow::ensure;
use glam::{Mat4, Quat, Vec2, Vec3};
use std::collections::HashMap;

fn compute_fallback_tangents(
    positions: &[Vec3],
    normals: &[Vec3],
    uvs: &[Vec2],
    indices: &[u32],
) -> Vec<[f32; 4]> {
    let mut tan1 = vec![Vec3::ZERO; positions.len()];
    let mut tan2 = vec![Vec3::ZERO; positions.len()];
    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let e1 = positions[i1] - positions[i0];
        let e2 = positions[i2] - positions[i0];
        let d1 = uvs[i1] - uvs[i0];
        let d2 = uvs[i2] - uvs[i0];
        let det = d1.x * d2.y - d2.x * d1.y;
        if det.abs() < 1e-8 {
            continue;
        }
        let inv = 1.0 / det;
        let sdir = (e1 * d2.y - e2 * d1.y) * inv;
        let tdir = (e2 * d1.x - e1 * d2.x) * inv;
        tan1[i0] += sdir;
        tan1[i1] += sdir;
        tan1[i2] += sdir;
        tan2[i0] += tdir;
        tan2[i1] += tdir;
        tan2[i2] += tdir;
    }
    let mut out = Vec::with_capacity(positions.len());
    for i in 0..positions.len() {
        let n = normals[i].normalize_or_zero();
        let t = tan1[i];
        let ortho = (t - n * n.dot(t)).normalize_or_zero();
        let ortho = if ortho.length_squared() < 1e-6 {
            let helper = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
            helper.cross(n).normalize()
        } else {
            ortho
        };
        let handedness = if n.cross(ortho).dot(tan2[i]) < 0.0 {
            -1.0
        } else {
            1.0
        };
        out.push([ortho.x, ortho.y, ortho.z, handedness]);
    }
    out
}

pub fn load_glb_model(bytes: &[u8]) -> anyhow::Result<LoadedModel> {
    let gltf::Gltf {
        document: doc,
        blob,
    } = gltf::Gltf::from_slice(bytes)?;
    let bin = blob.ok_or_else(|| anyhow::anyhow!("需要内嵌二进制的 GLB"))?;
    ensure!(doc.buffers().len()==1 && doc.buffers().all(|b| matches!(b.source(),gltf::buffer::Source::Bin) && b.length()<=bin.len()),"GLB 不允许引用外部文件");
    ensure!(
        doc.nodes().len() <= 8192 && doc.skins().len() <= 256,
        "最多支持 256 组蒙皮、8192 个节点"
    );
    ensure!(
        doc.extensions_required().next().is_none(),
        "GLB 不支持必需扩展，请导出基础 glTF 2.0"
    );
    for a in doc.accessors() {
        ensure!(a.count() <= 4_000_000, "GLB accessor 超出限制");
    }
    let buffers = [bin];
    let mut images = HashMap::new();
    for img in doc.images() {
        let gltf::image::Source::View { view, .. } = img.source() else {
            anyhow::bail!("请将纹理嵌入 GLB 或使用包内材质清单")
        };
        let data = buffers[0]
            .get(view.offset()..view.offset().saturating_add(view.length()))
            .ok_or_else(|| anyhow::anyhow!("GLB 内嵌贴图越界"))?;
        crate::package::add_image(&mut images, img.index(), data)?;
    }
    let mut index_budget = 16_000_000usize;
    let mut vertex_budget = 4_000_000usize;
    let mut morph_budget = 12_000_000usize;
    let mut bones = Vec::new();
    let mut node_to_bone = HashMap::new();
    let mut name_to_bone = HashMap::new();
    for node in doc.nodes() {
        let (t, r, s) = node.transform().decomposed();
        let idx = bones.len();
        let name = node.name().unwrap_or("").to_string();
        node_to_bone.insert(node.index(), idx);
        if !name.is_empty() {
            name_to_bone.entry(name.clone()).or_insert(idx);
        }
        let lp = Vec3::from_array(t);
        let lr = Quat::from_array(r).normalize();
        let ls = Vec3::from_array(s);
        ensure!(
            lp.is_finite() && lr.is_finite() && ls.is_finite() && ls.abs().min_element() > 1e-8,
            "节点变换无效 {name}"
        );
        bones.push(Bone {
            name,
            parent: None,
            children: Vec::new(),
            rest_local_pos: lp,
            rest_local_rot: lr,
            rest_local_scale: ls,
            local_pos: lp,
            local_rot: lr,
            local_scale: ls,
            world_mat: Mat4::IDENTITY,
            rest_world_mat: Mat4::IDENTITY,
            inv_bind: Mat4::IDENTITY,
            is_joint: false,
        });
    }
    for node in doc.nodes() {
        let p_idx = node_to_bone[&node.index()];
        for ch in node.children() {
            let c_idx = node_to_bone[&ch.index()];
            ensure!(bones[c_idx].parent.is_none(), "节点存在多个父级");
            bones[c_idx].parent = Some(p_idx);
            bones[p_idx].children.push(c_idx);
        }
    }

    let mut eval_order = Vec::with_capacity(bones.len());
    let mut stack: Vec<usize> = bones
        .iter()
        .enumerate()
        .filter(|(_, b)| b.parent.is_none())
        .map(|(i, _)| i)
        .collect();
    while let Some(idx) = stack.pop() {
        eval_order.push(idx);
        for &c in &bones[idx].children {
            stack.push(c);
        }
    }

    ensure!(eval_order.len() == bones.len(), "骨骼循环引用");
    let mut joint_bones = Vec::new();
    // Reuse a palette entry only if the joint also has the same inverse bind.
    // This is the common glTF layout when several meshes share an armature.
    let mut joint_index = HashMap::new();
    for skin in doc.skins() {
        ensure!(
            (1..=256).contains(&skin.joints().len()),
            "蒙皮关节数应在 1–256 之间"
        );
        let reader = skin.reader(|b| Some(&buffers[b.index()]));
        let ibms: Vec<Mat4> = reader
            .read_inverse_bind_matrices()
            .map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect())
            .unwrap_or_default();
        ensure!(
            ibms.is_empty() || ibms.len() == skin.joints().len(),
            "逆绑定矩阵数量不匹配"
        );
        let mut seen = std::collections::HashSet::new();
        for (ji, jnode) in skin.joints().enumerate() {
            let bi = node_to_bone[&jnode.index()];
            ensure!(seen.insert(bi), "单组蒙皮中的关节重复 {}", bones[bi].name);
            let inv = ibms.get(ji).copied().unwrap_or(Mat4::IDENTITY);
            ensure!(
                inv.is_finite() && inv.inverse().is_finite(),
                "逆绑定矩阵无效 {}",
                bones[bi].name
            );
            if bones[bi].is_joint {
                ensure!(
                    bones[bi].inv_bind.abs_diff_eq(inv, 1e-5),
                    "跨蒙皮关节 {} 的逆绑定矩阵冲突，请统一绑定空间",
                    bones[bi].name
                );
                continue;
            }
            ensure!(joint_bones.len() < 256, "所有蒙皮合计最多 256 个关节");
            bones[bi].is_joint = true;
            bones[bi].inv_bind = inv;
            joint_index.insert(bi, joint_bones.len() as u32);
            joint_bones.push(bi);
        }
    }

    let mut skeleton = Skeleton {
        bones,
        node_to_bone,
        name_to_bone,
        joint_bones,
        eval_order,
    };
    skeleton.update_world_matrices();
    for b in &mut skeleton.bones {
        ensure!(
            b.world_mat.is_finite() && b.world_mat.inverse().is_finite(),
            "节点世界矩阵无效 {}",
            b.name
        );
        b.rest_world_mat = b.world_mat;
    }

    let mut primitives = Vec::new();
    let mut morph_name_to_idx = HashMap::new();
    let mut bounds_min = Vec3::splat(f32::MAX);
    let mut bounds_max = Vec3::splat(f32::MIN);

    for node in doc.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let mesh_name = mesh
            .name()
            .or_else(|| node.name())
            .unwrap_or("")
            .to_string();
        let node_wm = skeleton.bones[skeleton.node_to_bone[&node.index()]].rest_world_mat;

        let target_names: Vec<String> = mesh
            .extras()
            .as_ref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw.get()).ok())
            .and_then(|v| {
                v.get("targetNames")?.as_array().map(|arr| {
                    arr.iter()
                        .map(|s| s.as_str().unwrap_or("").to_string())
                        .collect()
                })
            })
            .unwrap_or_default();

        let local_to_global_joint: Option<Vec<u32>> = node.skin().map(|skin| {
            skin.joints()
                .map(|jn| joint_index[&skeleton.node_to_bone[&jn.index()]])
                .collect()
        });
        let has_skin = local_to_global_joint.is_some();

        for prim in mesh.primitives() {
            ensure!(prim.mode() == gltf::mesh::Mode::Triangles, "仅支持三角网格");
            if has_skin {
                use gltf::Semantic;
                ensure!(
                    prim.get(&Semantic::Joints(0)).is_some()
                        && prim.get(&Semantic::Weights(0)).is_some()
                        && !prim.attributes().any(|(k, _)| matches!(
                            k,
                            Semantic::Joints(1..) | Semantic::Weights(1..)
                        )),
                    "网格 {mesh_name} 需要 JOINTS_0/WEIGHTS_0，每顶点最多四个权重"
                );
            }
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(pos_it) = reader.read_positions() else {
                continue;
            };
            ensure!(
                pos_it.len() > 0 && pos_it.len() <= vertex_budget,
                "顶点数量无效"
            );
            vertex_budget -= pos_it.len();
            let positions: Vec<Vec3> = pos_it
                .map(|p| {
                    let v = Vec3::from_array(p);
                    if has_skin {
                        v
                    } else {
                        node_wm.transform_point3(v)
                    }
                })
                .collect();
            let vcount = positions.len();
            let normals: Vec<Vec3> = reader
                .read_normals()
                .map(|it| {
                    it.map(|n| {
                        let v = Vec3::from_array(n);
                        if has_skin {
                            v
                        } else {
                            node_wm.transform_vector3(v)
                        }
                        .normalize_or_zero()
                    })
                    .collect()
                })
                .unwrap_or_else(|| vec![Vec3::Y; vcount]);
            let uvs: Vec<Vec2> = reader
                .read_tex_coords(0)
                .map(|tc| tc.into_f32().map(Vec2::from_array).collect())
                .unwrap_or_else(|| vec![Vec2::ZERO; vcount]);
            ensure!(primitives.len() < 4096, "图元数量过多");
            let indices: Vec<u32> = reader
                .read_indices()
                .map(|ri| ri.into_u32().collect())
                .unwrap_or_else(|| (0..vcount as u32).collect());
            ensure!(
                normals.len() == vcount
                    && uvs.len() == vcount
                    && !indices.is_empty()
                    && indices.len().is_multiple_of(3)
                    && uvs.iter().all(|v| v.is_finite())
                    && normals.iter().all(|v| v.is_finite())
                    && indices.iter().all(|i| (*i as usize) < vcount),
                "无效索引或顶点属性"
            );
            ensure!(indices.len() <= index_budget, "索引数量过多");
            index_budget -= indices.len();
            let tangents: Vec<[f32; 4]> = reader
                .read_tangents()
                .map(|it| it.collect())
                .unwrap_or_else(|| compute_fallback_tangents(&positions, &normals, &uvs, &indices));
            let joints_raw: Vec<[u16; 4]> = reader
                .read_joints(0)
                .map(|j| j.into_u16().collect())
                .unwrap_or_else(|| vec![[0; 4]; vcount]);
            let weights_raw: Vec<[f32; 4]> = reader
                .read_weights(0)
                .map(|w| w.into_f32().collect())
                .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; vcount]);

            ensure!(
                tangents.len() == vcount
                    && tangents.iter().flatten().all(|v| v.is_finite())
                    && joints_raw.len() == vcount
                    && weights_raw.len() == vcount,
                "顶点数据不匹配"
            );
            for &p in &positions {
                ensure!(p.is_finite(), "顶点数值异常");
                bounds_min = bounds_min.min(p);
                bounds_max = bounds_max.max(p);
            }

            let mut vertices = Vec::with_capacity(vcount);
            for i in 0..vcount {
                let (j, w) = if let Some(ref map) = local_to_global_joint {
                    let jr = joints_raw[i];
                    ensure!(
                        jr.iter().all(|&j| (j as usize) < map.len()),
                        "网格 {mesh_name} 顶点 {i} 关节索引越界"
                    );
                    let jg = jr.map(|index| map[index as usize]);
                    let wr = weights_raw[i];
                    let sum: f32 = wr.iter().sum();
                    ensure!(
                        wr.iter().all(|v| (0.0..=1.).contains(v)) && sum > 1e-6,
                        "网格 {mesh_name} 顶点 {i} 权重无效"
                    );
                    (jg, wr.map(|w| w / sum))
                } else {
                    ([0, 0, 0, 0], [0.0, 0.0, 0.0, 0.0])
                };
                vertices.push(Vertex {
                    pos: positions[i].to_array(),
                    normal: normals[i].to_array(),
                    tangent: tangents[i],
                    uv: uvs[i].to_array(),
                    joints: j,
                    weights: w,
                });
            }

            let mut morph_targets = Vec::new();
            let mut morph_names = std::collections::HashSet::new();
            for (ti, (pos_d, norm_d, _tan_d)) in reader.read_morph_targets().enumerate() {
                let tname = target_names
                    .get(ti)
                    .cloned()
                    .unwrap_or_else(|| format!("Target_{ti}"));
                ensure!(
                    !tname.trim().is_empty()
                        && tname.len() <= 160
                        && morph_names.insert(tname.clone()),
                    "网格 {mesh_name} 的形变名称为空、重复或过长 {tname}"
                );
                let transform = |v| {
                    if has_skin {
                        Vec3::from_array(v)
                    } else {
                        node_wm.transform_vector3(Vec3::from_array(v))
                    }
                };
                let p_deltas: Vec<Vec3> = pos_d
                    .map(|it| it.map(transform).collect())
                    .unwrap_or_else(|| vec![Vec3::ZERO; vcount]);
                let n_deltas: Vec<Vec3> = norm_d
                    .map(|it| it.map(transform).collect())
                    .unwrap_or_else(|| vec![Vec3::ZERO; vcount]);
                ensure!(
                    vcount <= morph_budget
                        && p_deltas.len() == vcount
                        && n_deltas.len() == vcount
                        && p_deltas.iter().chain(&n_deltas).all(|v| v.is_finite()),
                    "形变数据异常"
                );
                morph_budget -= vcount;
                morph_name_to_idx.entry(tname.clone()).or_insert(ti);
                morph_targets.push(MorphTargetData {
                    name: tname,
                    pos_deltas: p_deltas,
                    norm_deltas: n_deltas,
                });
            }
            let morph_len = morph_targets.len();
            let mat = prim.material();
            let pbr = mat.pbr_metallic_roughness();
            let mat_name = mat
                .name()
                .map(str::to_string)
                .unwrap_or_else(|| format!("#{:?}", mat.index()));
            let base_color = pbr
                .base_color_factor()
                .map(|v| (v.clamp(0., 1.).powf(1. / 2.2) * 255.) as u8);
            let base_image = pbr
                .base_color_texture()
                .map(|t| t.texture().source().index());
            primitives.push(PrimitiveData {
                mesh_name: mesh_name.clone(),
                mat_name,
                base_color,
                base_image,
                double_sided: mat.double_sided(),
                base_positions: positions,
                base_normals: normals,
                vertices,
                indices,
                morph_targets,
                morph_weights_prev: vec![0.0; morph_len],
                morph_dirty: false,
            });
        }
    }

    ensure!(!primitives.is_empty(), "模型没有可渲染网格");
    Ok(LoadedModel {
        materials: HashMap::new(),
        textures: HashMap::new(),
        images,
        primitives,
        skeleton,
        morph_name_to_idx,
        bounds_min,
        bounds_max,
    })
}

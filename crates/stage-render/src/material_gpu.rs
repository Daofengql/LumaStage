use crate::texture::{load_tex_view, upload_texture_rgba8};
use crate::uniforms::MatUniforms;
use stage_core::{LoadedModel, MatSpec};
use std::collections::HashMap;

use wgpu::util::DeviceExt;

pub struct GpuMaterial {
    pub bind_group: wgpu::BindGroup,
    pub double_sided: bool,
}

enum FirstPersonGeometry {
    Same,
    Hidden,
    Filtered(wgpu::Buffer, u32),
}

pub struct GpuPrimitive {
    first_person: FirstPersonGeometry,
    pub mesh_name: String,
    pub vb: wgpu::Buffer,
    pub ib: wgpu::Buffer,
    pub index_count: u32,
    pub mat_idx: usize,
    pub double_sided: bool,
    pub has_morph: bool,
}

impl GpuPrimitive {
    pub(crate) fn set_eye_indices(
        &mut self,
        device: &wgpu::Device,
        indices: stage_core::first_person::EyeIndices,
    ) {
        use stage_core::first_person::EyeIndices;
        self.first_person = match indices {
            EyeIndices::All => FirstPersonGeometry::Same,
            EyeIndices::Hidden => FirstPersonGeometry::Hidden,
            EyeIndices::Subset(data) => FirstPersonGeometry::Filtered(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("body_only"),
                    contents: bytemuck::cast_slice(&data),
                    usage: wgpu::BufferUsages::INDEX,
                }),
                data.len() as u32,
            ),
        };
    }
    pub(crate) fn draw_indices(&self, first_person: bool) -> Option<(&wgpu::Buffer, u32)> {
        if first_person {
            match &self.first_person {
                FirstPersonGeometry::Same => {}
                FirstPersonGeometry::Hidden => return None,
                FirstPersonGeometry::Filtered(buf, len) => return Some((buf, *len)),
            }
        }
        Some((&self.ib, self.index_count))
    }
}

pub fn build_materials_and_primitives(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mat_bgl: &wgpu::BindGroupLayout,
    mat_sampler_linear: &wgpu::Sampler,
    mat_sampler_point: &wgpu::Sampler,
    matcap_sampler: &wgpu::Sampler,
    model: &LoadedModel,
) -> (Vec<GpuMaterial>, Vec<GpuPrimitive>) {
    let white = upload_texture_rgba8(
        device,
        queue,
        &[255, 255, 255, 255],
        1,
        1,
        false,
        false,
        false,
        "white",
    );
    let black = upload_texture_rgba8(
        device,
        queue,
        &[0, 0, 0, 255],
        1,
        1,
        true,
        false,
        false,
        "black",
    );
    let flat_n = upload_texture_rgba8(
        device,
        queue,
        &[128, 128, 255, 255],
        1,
        1,
        false,
        false,
        false,
        "flat_n",
    );
    let def_orm = upload_texture_rgba8(
        device,
        queue,
        &[255, 160, 0, 255],
        1,
        1,
        false,
        false,
        false,
        "def_orm",
    );

    let mut cache: HashMap<String, wgpu::TextureView> = HashMap::new();
    let mut get_tex = |name: &str, srgb: bool, mips: bool, is_n: bool, fb: [u8; 4]| {
        let key = format!("{name}|{srgb}|{mips}|{is_n}");
        if let Some(v) = cache.get(&key) {
            return v.clone();
        }
        let v = load_tex_view(
            device,
            queue,
            model.textures.get(name).map(Vec::as_slice),
            name,
            srgb,
            mips,
            is_n,
            fb,
        );
        cache.insert(key, v.clone());
        v
    };

    let mut mat_map: HashMap<String, usize> = HashMap::new();
    let mut materials = Vec::new();
    for prim in &model.primitives {
        if mat_map.contains_key(&prim.mat_name) {
            continue;
        }
        let fallback = MatSpec {
            name: prim.mat_name.clone(),
            double_sided: prim.double_sided,
            ..MatSpec::default()
        };
        let s = model.materials.get(&prim.mat_name).unwrap_or(&fallback);
        let mips = !s.is_palette;
        let bc = if s.prefix.is_empty() {
            load_tex_view(
                device,
                queue,
                prim.base_image
                    .and_then(|i| model.images.get(&i))
                    .map(Vec::as_slice),
                &s.name,
                true,
                true,
                false,
                prim.base_color,
            )
        } else {
            get_tex(
                &format!("{}_bc.png", s.prefix),
                true,
                mips,
                false,
                prim.base_color,
            )
        };
        // Omit texture reads when the whole map is a known constant.
        // Keep the old UNORM fallback values for identical stage colours.
        let normal =
            s.bump_scale > 0.001 && model.textures.contains_key(&format!("{}_n.png", s.prefix));
        let has_orm = s.direct_roughness.is_none()
            && model
                .textures
                .contains_key(&format!("{}_orm.png", s.prefix));
        let back_normal = s.bump_scale > 0.001
            && s.backface_prefix
                .as_ref()
                .is_some_and(|bp| model.textures.contains_key(&format!("{bp}_n.png")));
        let back_orm = s.direct_roughness.is_none()
            && s.backface_prefix
                .as_ref()
                .is_some_and(|bp| model.textures.contains_key(&format!("{bp}_orm.png")));
        let maps = normal as u8
            | ((has_orm as u8) << 1)
            | ((back_normal as u8) << 2)
            | ((back_orm as u8) << 3);
        let nm = if normal {
            get_tex(
                &format!("{}_n.png", s.prefix),
                false,
                mips,
                true,
                [128, 128, 255, 255],
            )
        } else {
            flat_n.clone()
        };
        let orm = if !has_orm {
            def_orm.clone()
        } else {
            get_tex(
                &format!("{}_orm.png", s.prefix),
                false,
                mips,
                false,
                [255, 160, 0, 255],
            )
        };
        let has_em = s.has_emission(model);
        let em = if has_em {
            get_tex(
                &format!("{}_em.png", s.prefix),
                true,
                mips,
                false,
                [0, 0, 0, 255],
            )
        } else {
            black.clone()
        };
        let (bf_bc, bf_n, bf_orm) = if let Some(bp) = &s.backface_prefix {
            (
                get_tex(
                    &format!("{bp}_bc.png"),
                    true,
                    true,
                    false,
                    [30, 30, 30, 255],
                ),
                if back_normal {
                    get_tex(
                        &format!("{bp}_n.png"),
                        false,
                        true,
                        true,
                        [128, 128, 255, 255],
                    )
                } else {
                    flat_n.clone()
                },
                if back_orm {
                    get_tex(
                        &format!("{bp}_orm.png"),
                        false,
                        true,
                        false,
                        [255, 180, 0, 255],
                    )
                } else {
                    def_orm.clone()
                },
            )
        } else {
            (white.clone(), flat_n.clone(), def_orm.clone())
        };
        let mc = if let Some(mf) = &s.matcap {
            get_tex(mf, true, true, false, [0, 0, 0, 255])
        } else {
            black.clone()
        };

        let mu = MatUniforms {
            params0: [s.em_strength, s.bump_scale, s.refl_str, s.spec_str],
            params1: [
                s.coat_str,
                s.coat_smooth,
                s.matcap_add,
                if s.is_fur { 0.65 } else { 0.90 },
            ],
            params2: [
                if s.is_fur { 1.0 } else { 0.0 },
                if s.backface_prefix.is_some() {
                    1.0
                } else {
                    0.0
                },
                if s.matcap.is_some() { 1.0 } else { 0.0 },
                s.direct_roughness.unwrap_or(-1.0),
            ],
            params3: [
                if has_em { 1.0 } else { 0.0 },
                if s.double_sided { 1.0 } else { 0.0 },
                1.0,
                f32::from(maps),
            ],
        };
        let mu_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&s.name),
            contents: bytemuck::bytes_of(&mu),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let samp = if s.is_palette {
            mat_sampler_point
        } else {
            mat_sampler_linear
        };
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&s.name),
            layout: mat_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: mu_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bc),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&nm),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&orm),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&em),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&bf_bc),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&bf_n),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&bf_orm),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&mc),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::Sampler(samp),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::Sampler(matcap_sampler),
                },
            ],
        });
        mat_map.insert(prim.mat_name.clone(), materials.len());
        materials.push(GpuMaterial {
            bind_group: bg,
            double_sided: s.double_sided,
        });
    }

    let primitives = model
        .primitives
        .iter()
        .map(|prim| {
            let has_morph = !prim.morph_targets.is_empty();
            let usage = wgpu::BufferUsages::VERTEX
                | if has_morph {
                    wgpu::BufferUsages::COPY_DST
                } else {
                    wgpu::BufferUsages::empty()
                };
            let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&prim.mesh_name),
                contents: bytemuck::cast_slice(&prim.vertices),
                usage,
            });
            let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&prim.mesh_name),
                contents: bytemuck::cast_slice(&prim.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            let mat_idx = mat_map[&prim.mat_name];
            GpuPrimitive {
                first_person: FirstPersonGeometry::Same,
                mesh_name: prim.mesh_name.clone(),
                vb,
                ib,
                index_count: prim.indices.len() as u32,
                mat_idx,
                double_sided: materials[mat_idx].double_sided,
                has_morph,
            }
        })
        .collect();

    (materials, primitives)
}

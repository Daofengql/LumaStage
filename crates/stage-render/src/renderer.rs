use crate::camera::{CameraState, LightSettings};
use crate::ibl::generate_studio_ibl;
use crate::material_gpu::{build_materials_and_primitives, GpuMaterial, GpuPrimitive};
use crate::pipelines::Pipelines;
use crate::targets::RenderTargets;
use crate::texture::upload_ibl;
use crate::uniforms::{BloomParams, FrameUniforms, PostParams, ShadowUniforms};
use glam::{Mat4, Vec3};
use stage_core::LoadedModel;
use std::path::Path;
use wgpu::util::DeviceExt;

pub const MAX_BONES: usize = 256;
pub const SHADOW_SIZE: u32 = 2048;
pub const MSAA_SAMPLES: u32 = 4;

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface_format: wgpu::TextureFormat,
    pipes: Pipelines,
    shadow_bg: wgpu::BindGroup,
    shadow_ub: wgpu::Buffer,
    shadow_view: wgpu::TextureView,
    frame_ub: wgpu::Buffer,
    bone_buf: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,
    bloom_extract_ub: wgpu::Buffer,
    bloom_h_ub: wgpu::Buffer,
    bloom_v_ub: wgpu::Buffer,
    tonemap_ub: wgpu::Buffer,
    post_sampler: wgpu::Sampler,
    targets: RenderTargets,
    materials: Vec<GpuMaterial>,
    primitives: Vec<GpuPrimitive>,
    bone_scratch: Vec<Mat4>,
    hit_staging: wgpu::Buffer,
    pub toolbar: [f32; 4],
    pub output_size: (u32, u32),
}

impl Renderer {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        model: &LoadedModel,
    ) -> Self {
        let ibl_raw = generate_studio_ibl();
        let (irr_view, pf_view, brdf_view) = upload_ibl(&device, &queue, &ibl_raw);

        let linear_clamp = || {
            device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                ..Default::default()
            })
        };
        let ibl_sampler = linear_clamp();
        let matcap_sampler = linear_clamp();
        let post_sampler = linear_clamp();
        let mat_sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let mat_sampler_point = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow_map"),
                size: wgpu::Extent3d {
                    width: SHADOW_SIZE,
                    height: SHADOW_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        let pipes = Pipelines::new(&device, surface_format, MSAA_SAMPLES);
        let bone_scratch = vec![Mat4::IDENTITY; MAX_BONES];
        let bone_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bone_buf"),
            contents: bytemuck::cast_slice(&bone_scratch),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mk_ub = |data: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: data,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        };
        let shadow_ub = mk_ub(bytemuck::bytes_of(&ShadowUniforms {
            light_vp: Mat4::IDENTITY.to_cols_array_2d(),
        }));
        let frame_ub = mk_ub(bytemuck::bytes_of(&FrameUniforms {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            view: Mat4::IDENTITY.to_cols_array_2d(),
            light_vp: Mat4::IDENTITY.to_cols_array_2d(),
            cam_pos: [0.0; 4],
            key_dir_int: [0.0; 4],
            key_color: [1.0; 4],
            fill_dir_int: [0.0; 4],
            fill_color: [1.0; 4],
            rim_dir_int: [0.0; 4],
            ibl_em_shadow: [1.0; 4],
        }));
        let bloom_extract_ub = mk_ub(bytemuck::bytes_of(&BloomParams {
            texel_size: [1.0, 1.0],
            threshold: 1.75,
            dir_x: 0.0,
            dir_y: 0.0,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        }));
        let bloom_h_ub = mk_ub(bytemuck::bytes_of(&BloomParams {
            texel_size: [1.0, 1.0],
            threshold: 0.0,
            dir_x: 1.5,
            dir_y: 0.0,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        }));
        let bloom_v_ub = mk_ub(bytemuck::bytes_of(&BloomParams {
            texel_size: [1.0, 1.0],
            threshold: 0.0,
            dir_x: 0.0,
            dir_y: 1.5,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        }));
        let tonemap_ub = mk_ub(bytemuck::bytes_of(&PostParams {
            exposure: 0.90,
            bloom_strength: 0.26,
            bg_mode: 0,
            output_srgb_encode: 0,
            toolbar: [0.; 4],
        }));

        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_bg"),
            layout: &pipes.shadow_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: shadow_ub.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bone_buf.as_entire_binding(),
                },
            ],
        });
        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame_bg"),
            layout: &pipes.frame_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_ub.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bone_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&irr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&pf_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&brdf_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&ibl_sampler),
                },
            ],
        });

        let targets = RenderTargets::new(
            &device,
            width,
            height,
            MSAA_SAMPLES,
            &pipes.bloom_bgl,
            &pipes.tonemap_bgl,
            &bloom_extract_ub,
            &bloom_h_ub,
            &bloom_v_ub,
            &tonemap_ub,
            &post_sampler,
        );
        let (materials, primitives) = build_materials_and_primitives(
            &device,
            &queue,
            &pipes.mat_bgl,
            &mat_sampler_linear,
            &mat_sampler_point,
            &matcap_sampler,
            model,
        );
        let hit_staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hit_staging"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Self {
            device,
            queue,
            surface_format,
            pipes,
            shadow_bg,
            shadow_ub,
            shadow_view,
            frame_ub,
            bone_buf,
            frame_bg,
            bloom_extract_ub,
            bloom_h_ub,
            bloom_v_ub,
            tonemap_ub,
            post_sampler,
            targets,
            output_size: (width, height),
            materials,
            primitives,
            bone_scratch,
            hit_staging,
            toolbar: [0.; 4],
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0
            || height == 0
            || (width == self.targets.width && height == self.targets.height)
        {
            return;
        }
        self.targets = RenderTargets::new(
            &self.device,
            width,
            height,
            MSAA_SAMPLES,
            &self.pipes.bloom_bgl,
            &self.pipes.tonemap_bgl,
            &self.bloom_extract_ub,
            &self.bloom_h_ub,
            &self.bloom_v_ub,
            &self.tonemap_ub,
            &self.post_sampler,
        );
    }

    pub fn size(&self) -> (u32, u32) {
        (self.targets.width, self.targets.height)
    }

    pub fn upload_dirty_morphs(&self, model: &mut LoadedModel) {
        for (pi, prim) in model.primitives.iter_mut().enumerate() {
            if prim.morph_dirty && self.primitives[pi].has_morph {
                self.queue.write_buffer(
                    &self.primitives[pi].vb,
                    0,
                    bytemuck::cast_slice(&prim.vertices),
                );
                prim.morph_dirty = false;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_scene_to_view(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_is_srgb: bool,
        use_linear_pipeline: bool,
        model: &LoadedModel,
        cam: &CameraState,
        settings: &LightSettings,
    ) {
        // Project for the physical output. The final full-screen pass samples
        // the internal buffers in UV space even if their aspect ratio differs.
        let aspect = self.output_size.0 as f32 / self.output_size.1.max(1) as f32;
        let (view, view_proj, cam_pos) = cam.view_proj(aspect);

        model.skeleton.write_skin_matrices(&mut self.bone_scratch);
        self.queue
            .write_buffer(&self.bone_buf, 0, bytemuck::cast_slice(&self.bone_scratch));

        let key_dir = Vec3::new(-0.48, 0.56, 0.67).normalize();
        let fill_dir = Vec3::new(0.70, 0.34, 0.63).normalize();
        let rim_dir = Vec3::new(0.45, 0.32, -0.83).normalize();
        let center = (model.bounds_max + model.bounds_min) * 0.5;
        let radius = ((model.bounds_max - model.bounds_min).length() * 0.56).max(0.1);
        let light_vp = Mat4::orthographic_rh(-radius, radius, -radius, radius, radius, 5. * radius)
            * Mat4::look_at_rh(center + key_dir * 3. * radius, center, Vec3::Y);
        self.queue.write_buffer(
            &self.shadow_ub,
            0,
            bytemuck::bytes_of(&ShadowUniforms {
                light_vp: light_vp.to_cols_array_2d(),
            }),
        );
        self.queue.write_buffer(
            &self.frame_ub,
            0,
            bytemuck::bytes_of(&FrameUniforms {
                view_proj: view_proj.to_cols_array_2d(),
                view: view.to_cols_array_2d(),
                light_vp: light_vp.to_cols_array_2d(),
                cam_pos: if cam.orthographic {
                    (cam_pos - cam.target).normalize().extend(0.).to_array()
                } else {
                    cam_pos.extend(1.).to_array()
                },
                key_dir_int: [key_dir.x, key_dir.y, key_dir.z, settings.key_intensity],
                key_color: [1.0, 0.96, 0.90, 1.0],
                fill_dir_int: [fill_dir.x, fill_dir.y, fill_dir.z, settings.fill_intensity],
                fill_color: [0.82, 0.90, 1.0, 1.0],
                rim_dir_int: [rim_dir.x, rim_dir.y, rim_dir.z, settings.rim_intensity],
                ibl_em_shadow: [settings.ibl_intensity, settings.emission_mult, 0.0022, 0.0],
            }),
        );

        let (bw, bh) = (self.targets.bloom_w as f32, self.targets.bloom_h as f32);
        self.queue.write_buffer(
            &self.bloom_extract_ub,
            0,
            bytemuck::bytes_of(&BloomParams {
                texel_size: [1.0 / bw, 1.0 / bh],
                threshold: settings.bloom_threshold,
                dir_x: 0.0,
                dir_y: 0.0,
                _pad0: 0.0,
                _pad1: 0.0,
                _pad2: 0.0,
            }),
        );
        self.queue.write_buffer(
            &self.bloom_h_ub,
            0,
            bytemuck::bytes_of(&BloomParams {
                texel_size: [1.0 / bw, 1.0 / bh],
                threshold: 0.0,
                dir_x: 1.5,
                dir_y: 0.0,
                _pad0: 0.0,
                _pad1: 0.0,
                _pad2: 0.0,
            }),
        );
        self.queue.write_buffer(
            &self.bloom_v_ub,
            0,
            bytemuck::bytes_of(&BloomParams {
                texel_size: [1.0 / bw, 1.0 / bh],
                threshold: 0.0,
                dir_x: 0.0,
                dir_y: 1.5,
                _pad0: 0.0,
                _pad1: 0.0,
                _pad2: 0.0,
            }),
        );
        self.queue.write_buffer(
            &self.tonemap_ub,
            0,
            bytemuck::bytes_of(&PostParams {
                exposure: settings.exposure,
                bloom_strength: settings.bloom_strength,
                bg_mode: settings.bg_mode as u32,
                output_srgb_encode: if target_is_srgb { 0 } else { 1 },
                toolbar: self.toolbar,
            }),
        );

        // Pass 1: Shadow map
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rp.set_pipeline(&self.pipes.shadow_pipe);
            rp.set_bind_group(0, &self.shadow_bg, &[]);
            for p in &self.primitives {
                if settings.hidden_meshes.contains(&p.mesh_name) {
                    continue;
                }
                rp.set_vertex_buffer(0, p.vb.slice(..));
                rp.set_index_buffer(p.ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..p.index_count, 0, 0..1);
            }
        }

        // Pass 2: HDR PBR main pass
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hdr_pbr_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.hdr_msaa_view,
                    resolve_target: Some(&self.targets.hdr_resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.depth_msaa_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rp.set_bind_group(0, &self.frame_bg, &[]);
            for p in &self.primitives {
                if settings.hidden_meshes.contains(&p.mesh_name) {
                    continue;
                }
                rp.set_pipeline(if p.double_sided {
                    &self.pipes.pbr_pipe_double
                } else {
                    &self.pipes.pbr_pipe_cull
                });
                rp.set_bind_group(1, &self.materials[p.mat_idx].bind_group, &[]);
                rp.set_vertex_buffer(0, p.vb.slice(..));
                rp.set_index_buffer(p.ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..p.index_count, 0, 0..1);
            }
        }

        // Pass 3: Foreground-only Bloom
        let draw_fs = |enc: &mut wgpu::CommandEncoder,
                       view: &wgpu::TextureView,
                       pipe: &wgpu::RenderPipeline,
                       bg: &wgpu::BindGroup| {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, bg, &[]);
            rp.draw(0..3, 0..1);
        };
        draw_fs(
            encoder,
            &self.targets.bloom_a_view,
            &self.pipes.bloom_extract_pipe,
            &self.targets.bloom_extract_bg,
        );
        for _ in 0..2 {
            draw_fs(
                encoder,
                &self.targets.bloom_b_view,
                &self.pipes.bloom_blur_pipe,
                &self.targets.bloom_h_bg,
            );
            draw_fs(
                encoder,
                &self.targets.bloom_a_view,
                &self.pipes.bloom_blur_pipe,
                &self.targets.bloom_v_bg,
            );
        }

        // Pass 4: ACES Tonemap + Background compositing
        let tm_pipe = if use_linear_pipeline {
            &self.pipes.tonemap_pipe_linear
        } else {
            &self.pipes.tonemap_pipe_srgb
        };
        draw_fs(encoder, target_view, tm_pipe, &self.targets.tonemap_bg);
    }

    pub fn sample_hit_alpha(&self, x: i32, y: i32) -> bool {
        let (ow, oh) = self.output_size;
        if x < 0 || y < 0 || x >= ow as i32 || y >= oh as i32 {
            return false;
        }
        let x = (x as u32 * self.targets.width / ow) as i32;
        let y = (y as u32 * self.targets.height / oh) as i32;
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("hit_probe"),
            });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.targets.hdr_resolve_tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: x as u32,
                    y: y as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.hit_staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = self.hit_staging.slice(..8);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::Maintain::Wait);
        let hit = if rx.recv().ok().and_then(|r| r.ok()).is_some() {
            let data = slice.get_mapped_range();
            let a_bits = u16::from_le_bytes([data[6], data[7]]);
            drop(data);
            (0x3000..0x7c00).contains(&a_bits)
        } else {
            true
        };
        self.hit_staging.unmap();
        hit
    }

    pub fn render_to_png(
        &mut self,
        path: &Path,
        model: &LoadedModel,
        cam: &CameraState,
        settings: &LightSettings,
    ) -> anyhow::Result<()> {
        let (w, h) = self.output_size;
        let off_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("off_out"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let off_view = off_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let row_bytes = ((w * 4) + 255) & !255;
        let read_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("off_read"),
            size: (row_bytes * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("verify_enc"),
            });
        self.render_scene_to_view(&mut enc, &off_view, false, true, model, cam, settings);
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &off_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &read_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = read_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| anyhow::anyhow!("readback chan: {e}"))??;
        let mapped = slice.get_mapped_range();
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            let src = y * row_bytes as usize;
            let dst = y * (w as usize * 4);
            pixels[dst..dst + (w as usize * 4)]
                .copy_from_slice(&mapped[src..src + (w as usize * 4)]);
        }
        drop(mapped);
        read_buf.unmap();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let img: image::RgbaImage = image::ImageBuffer::from_raw(w, h, pixels)
            .ok_or_else(|| anyhow::anyhow!("bad image buffer"))?;
        img.save(path)?;
        Ok(())
    }
}

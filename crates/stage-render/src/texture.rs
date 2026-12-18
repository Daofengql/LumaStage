use crate::ibl::IblTextures;
use glam::Vec3;

pub fn generate_mips_rgba8(
    base: &[u8],
    w: u32,
    h: u32,
    is_srgb: bool,
    is_normal: bool,
) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = vec![(w, h, base.to_vec())];
    let (mut cw, mut ch) = (w, h);
    while cw > 1 || ch > 1 {
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let prev = &levels.last().unwrap().2;
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut acc = [0.0f32; 4];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(cw - 1);
                        let sy = (y * 2 + dy).min(ch - 1);
                        let idx = ((sy * cw + sx) * 4) as usize;
                        for c in 0..4 {
                            let v = prev[idx + c] as f32 / 255.0;
                            acc[c] += if is_srgb && c < 3 { v.powf(2.2) } else { v };
                        }
                    }
                }
                let out_idx = ((y * nw + x) * 4) as usize;
                if is_normal {
                    let v = Vec3::new(acc[0] * 0.5 - 1.0, acc[1] * 0.5 - 1.0, acc[2] * 0.5 - 1.0)
                        .normalize_or_zero();
                    next[out_idx] = ((v.x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    next[out_idx + 1] = ((v.y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    next[out_idx + 2] = ((v.z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    next[out_idx + 3] = 255;
                } else {
                    for c in 0..4 {
                        let mut v = acc[c] * 0.25;
                        if is_srgb && c < 3 {
                            v = v.powf(1.0 / 2.2);
                        }
                        next[out_idx + c] = (v.clamp(0.0, 1.0) * 255.0) as u8;
                    }
                }
            }
        }
        levels.push((nw, nh, next));
        cw = nw;
        ch = nh;
    }
    levels
}

#[allow(clippy::too_many_arguments)]
pub fn upload_texture_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: &[u8],
    w: u32,
    h: u32,
    is_srgb: bool,
    gen_mips: bool,
    is_normal: bool,
    label: &str,
) -> wgpu::TextureView {
    let levels = if gen_mips && w >= 4 && h >= 4 {
        generate_mips_rgba8(rgba, w, h, is_srgb, is_normal)
    } else {
        vec![(w, h, rgba.to_vec())]
    };
    let format = if is_srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (mip, (mw, mh, data)) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: mip as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(mw * 4),
                rows_per_image: Some(*mh),
            },
            wgpu::Extent3d {
                width: *mw,
                height: *mh,
                depth_or_array_layers: 1,
            },
        );
    }
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

#[allow(clippy::too_many_arguments)]
pub fn load_tex_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    bytes: Option<&[u8]>,
    filename: &str,
    is_srgb: bool,
    gen_mips: bool,
    is_normal: bool,
    fallback: [u8; 4],
) -> wgpu::TextureView {
    if let Some(data) = bytes {
        if let Ok(img) = image::load_from_memory(data) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            return upload_texture_rgba8(
                device,
                queue,
                rgba.as_raw(),
                w,
                h,
                is_srgb,
                gen_mips,
                is_normal,
                filename,
            );
        }
    }
    upload_texture_rgba8(
        device, queue, &fallback, 1, 1, is_srgb, false, false, filename,
    )
}

pub fn upload_ibl(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ibl: &IblTextures,
) -> (wgpu::TextureView, wgpu::TextureView, wgpu::TextureView) {
    let irr_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ibl_irradiance"),
        size: wgpu::Extent3d {
            width: ibl.irradiance_size,
            height: ibl.irradiance_size,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for face in 0..6 {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &irr_tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&ibl.irradiance_faces[face as usize]),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ibl.irradiance_size * 8),
                rows_per_image: Some(ibl.irradiance_size),
            },
            wgpu::Extent3d {
                width: ibl.irradiance_size,
                height: ibl.irradiance_size,
                depth_or_array_layers: 1,
            },
        );
    }
    let irr_view = irr_tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    });

    let pf_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ibl_prefilter"),
        size: wgpu::Extent3d {
            width: ibl.prefilter_size,
            height: ibl.prefilter_size,
            depth_or_array_layers: 6,
        },
        mip_level_count: ibl.prefilter_mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for mip in 0..ibl.prefilter_mips {
        let sz = (ibl.prefilter_size >> mip).max(1);
        for face in 0..6 {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &pf_tex,
                    mip_level: mip,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: face,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&ibl.prefilter_data[mip as usize][face as usize]),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(sz * 8),
                    rows_per_image: Some(sz),
                },
                wgpu::Extent3d {
                    width: sz,
                    height: sz,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    let pf_view = pf_tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    });

    let brdf_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("brdf_lut"),
        size: wgpu::Extent3d {
            width: ibl.brdf_size,
            height: ibl.brdf_size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &brdf_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&ibl.brdf_data),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(ibl.brdf_size * 8),
            rows_per_image: Some(ibl.brdf_size),
        },
        wgpu::Extent3d {
            width: ibl.brdf_size,
            height: ibl.brdf_size,
            depth_or_array_layers: 1,
        },
    );
    (
        irr_view,
        pf_view,
        brdf_tex.create_view(&wgpu::TextureViewDescriptor::default()),
    )
}

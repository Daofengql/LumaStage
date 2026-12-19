//! Repeatable offscreen frame timing. No swapchain, PNG encoding or per-frame readback.
use serde_json::{json, Value};
use stage_core::{AvatarPackage, PhysicsSystem, RigAnimState};
use stage_render::{CameraState, LightSettings, Renderer};
use std::{path::Path, time::Instant};

const WARMUP: u32 = 80;
const FRAMES: u32 = 240;

fn quantiles(mut us: Vec<f64>) -> Value {
    us.sort_unstable_by(f64::total_cmp);
    let at = |pct: usize| us[us.len() * pct / 100usize].round() as u64;
    json!({"median":at(50), "p95":at(95)})
}

pub fn run(path: &Path, out: &Path) -> anyhow::Result<()> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .ok_or_else(|| anyhow::anyhow!("No GPU adapter"))?;
    let features =
        wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    let gpu = adapter.features().contains(features);
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("benchmark"),
            required_features: if gpu {
                features
            } else {
                wgpu::Features::empty()
            },
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
        },
        None,
    ))?;
    let AvatarPackage {
        manifest,
        mut model,
        physics,
    } = AvatarPackage::load(path)?;
    let mut physics = PhysicsSystem::from_config(&model.skeleton, &physics);
    let mut rig = RigAnimState::new(&model, &manifest)?;
    rig.cursor_follow = false;
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let mut renderer = Renderer::new(device.clone(), queue.clone(), format, 720, 960, &model);
    let mut settings = LightSettings::default();
    for prim in &model.primitives {
        if manifest.is_mesh_hidden(&prim.mesh_name, &Default::default()) {
            settings.hidden_meshes.insert(prim.mesh_name.clone());
        }
    }
    let query = gpu.then(|| {
        device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("frame times"),
            ty: wgpu::QueryType::Timestamp,
            count: FRAMES * 2,
        })
    });
    let mut cases = Vec::new();
    let mut fit = stage_core::fitting::BodyFit::default();
    let eyes = rig
        .first_person
        .as_ref()
        .filter(|_| stage_core::fitting::BodyFit::supported(&rig.body));
    if let Some(fp) = eyes {
        renderer.prepare_eyes(&model, fp);
    }
    let has_eyes = eyes.is_some();
    for (name, width, height, bloom, moving) in [
        ("portrait", 720, 960, 0.26, true),
        ("1080p", 1920, 1080, 0.26, true),
        ("no_glow", 1920, 1080, 0., true),
        ("still", 1920, 1080, 0.26, false),
        ("wide", 3840, 1080, 0.26, true),
        ("first_person", 1920, 1080, 0., true),
    ] {
        if name == "first_person" && !has_eyes {
            continue;
        }
        renderer.resize(width, height);
        renderer.output_size = (width, height);
        let mut cam = CameraState::fit(&model, width as f32 / height as f32);
        settings.bloom_strength = bloom;
        let target = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("bench"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut cpu = Vec::with_capacity(FRAMES as usize);
        let mut start = Instant::now();
        for i in 0..WARMUP + FRAMES {
            if i == WARMUP {
                device.poll(wgpu::Maintain::Wait);
                start = Instant::now();
            }
            let viewpoint = if name == "first_person" {
                let pose =
                    crate::verify_suite::measured_pose(0.67 + 0.1 * (i as f32 * 0.05).sin(), true);
                let raw = rig
                    .update_first_person(&mut model, &pose)
                    .ok_or_else(|| anyhow::anyhow!("Invalid eye pose"))?;
                let eyes = fit
                    .apply(
                        &mut model.skeleton,
                        &rig.body,
                        &pose,
                        raw,
                        Default::default(),
                    )
                    .ok_or_else(|| anyhow::anyhow!("Invalid body fit"))?;
                stage_render::Viewpoint::FirstPerson {
                    eyes,
                    lens: Default::default(),
                }
            } else {
                if moving {
                    cam.yaw = (i as f32 * 0.02).sin() * 0.3;
                    rig.update_pose(
                        &mut model,
                        &mut physics,
                        1. / 60.,
                        None,
                        &manifest.expressions,
                        &cam.tracking_view(renderer.output_size),
                    );
                }
                stage_render::Viewpoint::Stage(&cam)
            };
            let encode_start = Instant::now();
            renderer.upload_dirty_morphs(&mut model);
            let mut enc = device.create_command_encoder(&Default::default());
            let q = query.as_ref().filter(|_| i >= WARMUP);
            if let Some(q) = q {
                enc.write_timestamp(q, (i - WARMUP) * 2);
            }
            renderer
                .render_scene_to_view(&mut enc, &target, true, false, &model, viewpoint, &settings);
            if let Some(q) = q {
                enc.write_timestamp(q, (i - WARMUP) * 2 + 1);
            }
            let commands = enc.finish();
            if i >= WARMUP {
                cpu.push(encode_start.elapsed().as_secs_f64() * 1e6);
            }
            queue.submit([commands]);
        }
        device.poll(wgpu::Maintain::Wait);
        let elapsed = start.elapsed().as_secs_f64();
        let mut data = json!({"case":name,"size":[width,height],"bloom":bloom,"moving":moving,"encode_us":quantiles(cpu),
            "wall_us_per_frame":(elapsed*1e6/FRAMES as f64).round() as u64});
        if let Some(q) = &query {
            let size = FRAMES as u64 * 16;
            let buffer = |usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let resolve = buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC);
            let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
            let mut enc = device.create_command_encoder(&Default::default());
            enc.resolve_query_set(q, 0..FRAMES * 2, &resolve, 0);
            enc.copy_buffer_to_buffer(&resolve, 0, &read, 0, size);
            queue.submit([enc.finish()]);
            let slice = read.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            device.poll(wgpu::Maintain::Wait);
            rx.recv()??;
            let bytes = slice.get_mapped_range();
            let us: Vec<_> = bytes
                .chunks_exact(16)
                .map(|b| {
                    let a = u64::from_le_bytes(b[..8].try_into().unwrap());
                    let b = u64::from_le_bytes(b[8..].try_into().unwrap());
                    b.saturating_sub(a) as f64 * queue.get_timestamp_period() as f64 / 1000.
                })
                .collect();
            data["gpu_us"] = quantiles(us);
        }
        cases.push(data);
    }
    let info = adapter.get_info();
    let report = json!({"gpu":info.name,"backend":format!("{:?}",info.backend),
        "model":manifest.id,"frames":FRAMES,"warmup":WARMUP,"cases":cases});
    std::fs::write(out, serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}

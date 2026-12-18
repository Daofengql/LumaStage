use stage_core::{AvatarPackage, FaceFrame, PhysicsSystem, RigAnimState};
use stage_render::{BgMode, CameraState, LightSettings, Renderer};

use std::path::Path;

pub fn run_verify_suite(out_dir: &Path, path: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out_dir)?;
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| anyhow::anyhow!("No GPU adapter"))?;
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("verify"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
        },
        None,
    ))?;

    let t0 = std::time::Instant::now();
    let AvatarPackage {
        manifest,
        mut model,
        physics: phys_cfg,
    } = AvatarPackage::load(path)?;
    let mut physics = PhysicsSystem::from_config(&model.skeleton, &phys_cfg);
    let mut rig = RigAnimState::new(&model, manifest.rig.clone());
    let mut renderer = Renderer::new(
        device,
        queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
        960,
        1280,
        &model,
    );
    let load_ms = t0.elapsed().as_millis();
    let (n_pb, n_col, n_con) = physics.stats();

    rig.idle_enabled = false;
    rig.cursor_follow = false;
    for _ in 0..8 {
        rig.update_pose(
            &mut model,
            &mut physics,
            1.0 / 60.0,
            None,
            &manifest.expressions,
        );
    }
    renderer.upload_dirty_morphs(&mut model);

    let mut st = LightSettings {
        bg_mode: BgMode::StudioDark,
        ..Default::default()
    };
    for prim in &model.primitives {
        if manifest.is_mesh_hidden(&prim.mesh_name, &Default::default()) {
            st.hidden_meshes.insert(prim.mesh_name.clone());
        }
    }
    let cam_front = manifest
        .camera_presets
        .first()
        .map(CameraState::preset)
        .unwrap_or_else(|| CameraState::fit(&model, 0.75));
    renderer.render_to_png(
        &out_dir.join("01_front_studio.png"),
        &model,
        &cam_front,
        &st,
    )?;
    renderer.resize(640, 360);
    renderer.toolbar = [1.5, 480., 1., 0.];
    renderer.render_to_png(
        &out_dir.join("02_edit_toolbar.png"),
        &model,
        &cam_front,
        &st,
    )?;
    renderer.resize(960, 1280);
    renderer.toolbar = [0.; 4];
    let cam_head = manifest
        .camera_presets
        .last()
        .map(CameraState::preset)
        .unwrap_or_else(|| cam_front.clone());
    let face_test = FaceFrame {
        yaw: -0.22,
        pitch: 0.06,
        roll: 0.10,
        gaze_x: 0.45,
        gaze_y: 0.15,
        jaw_open: 0.90,
        smile: 0.35,
        brow_up: 0.50,
        snarl: 0.25,
        conf: 1.0,
        ..Default::default()
    };
    for _ in 0..12 {
        rig.update_pose(
            &mut model,
            &mut physics,
            1.0 / 60.0,
            Some(&face_test),
            &manifest.expressions,
        );
    }
    renderer.upload_dirty_morphs(&mut model);
    renderer.render_to_png(
        &out_dir.join("05_head_tracking_jaw.png"),
        &model,
        &cam_head,
        &st,
    )?;

    let mut ortho = cam_head.clone();
    ortho.orthographic = true;
    renderer.render_to_png(
        &out_dir.join("06_head_orthographic.png"),
        &model,
        &ortho,
        &st,
    )?;
    let tb = std::time::Instant::now();
    for _ in 0..30 {
        rig.update_pose(
            &mut model,
            &mut physics,
            1.0 / 60.0,
            None,
            &manifest.expressions,
        );
    }
    let sim_us = tb.elapsed().as_micros() / 30;
    let audit = serde_json::json!({ "load_ms": load_ms, "cpu_step_us": sim_us, "primitives": model.primitives.len(), "physbones": n_pb, "colliders": n_col, "constraints": n_con });
    std::fs::write(
        out_dir.join("verify_audit.json"),
        serde_json::to_string_pretty(&audit)?,
    )?;
    Ok(())
}

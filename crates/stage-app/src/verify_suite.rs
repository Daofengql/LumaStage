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
    let package = AvatarPackage::load(path)?;
    let mut rig = RigAnimState::new(&package.model, &package.manifest)?;
    let caps = rig.capabilities(&package);
    let AvatarPackage {
        manifest,
        mut model,
        physics: phys_cfg,
    } = package;
    let mut physics = PhysicsSystem::from_config(&model.skeleton, &phys_cfg);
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

    let cam_front = manifest
        .camera_presets
        .first()
        .map(CameraState::preset)
        .unwrap_or_else(|| CameraState::fit(&model, 0.75));
    rig.idle_enabled = false;
    rig.cursor_follow = false;
    for _ in 0..8 {
        rig.update_pose(
            &mut model,
            &mut physics,
            1.0 / 60.0,
            None,
            &manifest.expressions,
            &cam_front.tracking_view(renderer.output_size),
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
    let transparent = LightSettings {
        bg_mode: BgMode::Transparent,
        ..st.clone()
    };
    let probes = verify_static_scene(out_dir, &mut renderer, &model, &cam_front, &transparent)?;
    let view = |key: Option<&str>| {
        manifest
            .camera_presets
            .iter()
            .find(|c| Some(c.id.as_str()) == key)
            .map(CameraState::preset)
            .unwrap_or_else(|| CameraState::fit(&model, 0.75))
    };
    let pet = view(
        manifest
            .views
            .pet
            .as_deref()
            .or(manifest.views.full_body.as_deref()),
    );
    let cam_head = view(manifest.views.bust.as_deref());
    let cam_full = view(manifest.views.full_body.as_deref());
    renderer.render_to_png(&out_dir.join("04_pet.png"), &model, &pet, &transparent)?;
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
            &cam_head.tracking_view(renderer.output_size),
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
    if rig.torso_joints() > 0 {
        let lean = FaceFrame {
            body_roll: 0.24,
            body_yaw: -0.15,
            ..Default::default()
        };
        for _ in 0..12 {
            rig.update_pose(
                &mut model,
                &mut physics,
                1. / 60.,
                Some(&lean),
                &manifest.expressions,
                &cam_front.tracking_view(renderer.output_size),
            );
        }
        renderer.upload_dirty_morphs(&mut model);
        renderer.render_to_png(&out_dir.join("07_torso.png"), &model, &cam_front, &st)?;
    }
    let mut projections = Vec::new();
    if !rig.body.segments().is_empty() {
        use stage_core::body::Joint::*;
        let mut body = FaceFrame {
            body_only: true,
            body_roll: -0.08,
            ..Default::default()
        };
        body.pose.directions.extend([
            (LeftUpperArm, [0.9, 0.3]),
            (LeftLowerArm, [0.2, 0.9]),
            (RightUpperArm, [-0.8, -0.6]),
            (RightLowerArm, [-0.75, 0.5]),
            (RightUpperLeg, [-0.5, -0.85]),
            (RightLowerLeg, [0.15, -1.]),
            (LeftUpperLeg, [0.22, -0.9]),
            (LeftLowerLeg, [0.06, -1.]),
            (LeftFoot, [0.65, -0.4]),
            (RightFoot, [-0.65, -0.4]),
        ]);
        body.pose.screen_root = Some([0.14, 0.06]);
        let mut angled = cam_full.clone();
        angled.yaw += 0.82;
        angled.pitch = 0.22;
        let mut parallel = angled.clone();
        parallel.orthographic = true;
        for (filename, camera) in [
            ("08_body.png", &cam_full),
            ("11_body_perspective.png", &angled),
            ("12_body_orthographic.png", &parallel),
        ] {
            rig.update_pose(
                &mut model,
                &mut physics,
                1. / 60.,
                Some(&body),
                &manifest.expressions,
                &camera.tracking_view(renderer.output_size),
            );
            renderer.upload_dirty_morphs(&mut model);
            renderer.render_to_png(&out_dir.join(filename), &model, camera, &st)?;
            let (width, height) = renderer.output_size;
            let aspect = width as f32 / height as f32;
            let (_, vp, _) = camera.view_proj(aspect);
            let pixel = |joint| {
                let index = rig.body.indices[&joint];
                let ndc = vp.project_point3(model.skeleton.world_pos(index));
                glam::Vec2::new(ndc.x * aspect, ndc.y)
            };
            let mut errors = std::collections::BTreeMap::new();
            for role in rig.body.segments() {
                if let Some(&target) = body.pose.directions.get(&role) {
                    let delta = pixel(role.tip().unwrap()) - pixel(role);
                    let angle = delta.try_normalize().map(|v| {
                        let t = glam::Vec2::from_array(target);
                        v.perp_dot(t).atan2(v.dot(t)).abs().to_degrees()
                    });
                    errors.insert(role, angle);
                }
            }
            projections.push(serde_json::json!({"image": filename,"error_deg":errors}));
        }
    }
    let demo = manifest
        .pet
        .tap_action
        .as_deref()
        .or_else(|| rig.actions.clips.first().map(|c| c.id.as_str()))
        .map(str::to_owned);
    if let Some(id) = demo {
        rig.actions.play(&id);
        let duration = rig
            .actions
            .clips
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .duration;
        for _ in 0..24 {
            rig.update_pose(
                &mut model,
                &mut physics,
                duration / 48.,
                None,
                &manifest.expressions,
                &cam_front.tracking_view(renderer.output_size),
            );
        }
        renderer.upload_dirty_morphs(&mut model);
        renderer.render_to_png(&out_dir.join("09_action.png"), &model, &cam_front, &st)?;
        rig.actions.play("");
    }
    if rig.actions.play("@wave") {
        for _ in 0..42 {
            rig.update_pose(
                &mut model,
                &mut physics,
                1. / 60.,
                None,
                &manifest.expressions,
                &cam_front.tracking_view(renderer.output_size),
            );
        }
        renderer.upload_dirty_morphs(&mut model);
        renderer.render_to_png(&out_dir.join("10_wave.png"), &model, &cam_front, &st)?;
        rig.actions.play("");
    }
    let tb = std::time::Instant::now();
    for _ in 0..30 {
        rig.update_pose(
            &mut model,
            &mut physics,
            1.0 / 60.0,
            None,
            &manifest.expressions,
            &cam_front.tracking_view(renderer.output_size),
        );
    }
    let sim_us = tb.elapsed().as_micros() / 30;
    let idle = verify_idle(
        out_dir,
        &mut renderer,
        &mut rig,
        &mut model,
        &mut physics,
        &cam_full,
        &st,
    )?;
    let hands = if caps.face_hand {
        verify_hands(
            out_dir,
            &mut renderer,
            &mut rig,
            &mut model,
            &mut physics,
            &cam_head,
            &st,
        )?
    } else {
        Vec::new()
    };
    let eyes = verify_first_person(out_dir, &mut renderer, &mut rig, &mut model, &st)?;
    let audit = serde_json::json!({"idle":idle,"hands":hands,"first_person":eyes,"hit_probes":probes,"id":manifest.id, "projections":projections,"kind":manifest.kind,
        "joints":rig.body.indices.len(), "segments":rig.body.segments(),"actions":rig.actions.clips.iter().map(|c| &c.id).collect::<Vec<_>>(),
        "torso_joints":rig.torso_joints(), "load_ms": load_ms, "cpu_step_us": sim_us, "primitives": model.primitives.len(), "physbones": n_pb, "colliders": n_col, "constraints": n_con });
    std::fs::write(
        out_dir.join("verify_audit.json"),
        serde_json::to_string_pretty(&audit)?,
    )?;
    Ok(())
}

/// No arm directions or finger names. A rig with a single mapped arm or
/// simple mittens can run the same contact probes as a full finger rig.
fn verify_hands(
    out: &Path,
    renderer: &mut Renderer,
    rig: &mut RigAnimState,
    model: &mut stage_core::LoadedModel,
    physics: &mut PhysicsSystem,
    camera: &CameraState,
    lights: &LightSettings,
) -> anyhow::Result<Vec<serde_json::Value>> {
    use glam::{Quat, Vec3};
    use stage_core::hands::{Anchor, ArmTarget, HandPose, Side};
    let mut frames = Vec::new();
    let view = camera.tracking_view(renderer.output_size);
    rig.idle_enabled = false;
    for (file, back, brow) in [
        ("20_palms.png", false, false),
        ("21_hand_backs.png", true, false),
        ("22_brow.png", false, true),
    ] {
        let mut f = FaceFrame {
            roll: if brow { 0.25 } else { 0. },
            conf: 1.,
            ..Default::default()
        };
        for (side, sign) in [(Side::Left, 1.), (Side::Right, -1.)] {
            let raised = brow && side == Side::Right;
            let palm = if raised {
                Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2)
            } else if back {
                Quat::from_rotation_y(std::f32::consts::PI)
            } else {
                Quat::IDENTITY
            };
            let offset = if raised {
                [0.25, 0.58, 0.1]
            } else {
                [0.48 * sign, -0.16, 0.1]
            };
            f.pose.hands.insert(
                side,
                HandPose {
                    palm: Some(palm.to_array()),
                    direction: Some((palm * Vec3::Y).truncate().to_array()),
                    target: Some(ArmTarget {
                        anchor: Anchor::Face,
                        offset,
                        pole: None,
                    }),
                    ..Default::default()
                },
            );
        }
        for _ in 0..32 {
            rig.update_pose(model, physics, 1. / 60., Some(&f), &[], &view);
        }
        let sk = &model.skeleton;
        let mut points = std::collections::BTreeMap::new();
        for (&role, &id) in &rig.body.indices {
            let position = sk.world_pos(id);
            anyhow::ensure!(position.is_finite(), "invalid joint after hand solve");
            points.insert(role, position.to_array());
        }
        renderer.upload_dirty_morphs(model);
        renderer.render_to_png(&out.join(file), model, camera, lights)?;
        frames.push(serde_json::json!({"image":file, "positions_m":points}));
    }
    Ok(frames)
}

/// Probe a character pixel and an empty pixel picked from the actual image.
/// A tightly framed or translucent avatar may not have both kinds of pixel.
fn verify_static_scene(
    out_dir: &Path,
    renderer: &mut Renderer,
    model: &stage_core::LoadedModel,
    camera: &CameraState,
    settings: &LightSettings,
) -> anyhow::Result<usize> {
    let frame = renderer.render_to_image(model, camera, settings)?;
    frame.save(out_dir.join("03_transparent.png"))?;
    let mut count = 0;
    for alpha in [0, 255] {
        let Some((x, y, _)) = frame.enumerate_pixels().find(|(_, _, px)| px[3] == alpha) else {
            continue;
        };
        let point = (x as i32, y as i32);
        renderer.request_hit(point);
        let repeated = renderer.render_to_image(model, camera, settings)?;
        anyhow::ensure!(repeated == frame, "static frame changed during hit testing");
        anyhow::ensure!(
            renderer.hit_result(Some(point)) == Some(alpha == 255),
            "incorrect hit at {point:?}"
        );
        count += 1;
    }
    renderer.request_hit((0, 0));
    let no_glow = LightSettings {
        bloom_strength: 0.,
        ..settings.clone()
    };
    renderer.render_to_image(model, camera, &no_glow)?;
    anyhow::ensure!(
        renderer.hit_result(Some((24, 24))).is_none(),
        "stale pointer hit"
    );
    let restored = renderer.render_to_image(model, camera, settings)?;
    anyhow::ensure!(
        restored == frame,
        "bloom did not recover after being disabled"
    );
    Ok(count)
}

/// A standing 1.70 m wearer, looking down at both wrists or at the floor.
/// The eye midpoint, not the avatar's head radius, is the projection origin.
pub(crate) fn measured_pose(down: f32, raise: bool) -> stage_core::body::Pose {
    use glam::{Quat, Vec3};
    use stage_core::body::Joint::*;
    let mut pose = stage_core::body::Pose::default();
    let rot = Quat::from_rotation_x(down);
    pose.joints.insert(Head, rot.to_array());
    let head = Vec3::new(0., 1.39, 0.) + Quat::from_rotation_x(down * 0.55) * Vec3::Y * 0.13;
    pose.eye_center = Some((head + rot * Vec3::new(0., 0.07, 0.09)).to_array());
    pose.positions
        .extend([(Hips, [0., 0.90, 0.]), (Head, head.to_array())]);
    for (sign, [a, b, c, t, k, f]) in [
        (
            1.,
            [
                LeftUpperArm,
                LeftLowerArm,
                LeftHand,
                LeftUpperLeg,
                LeftLowerLeg,
                LeftFoot,
            ],
        ),
        (
            -1.,
            [
                RightUpperArm,
                RightLowerArm,
                RightHand,
                RightUpperLeg,
                RightLowerLeg,
                RightFoot,
            ],
        ),
    ] {
        let elbow = if raise {
            [0.20 * sign, 1.22, 0.258]
        } else {
            [0.19 * sign, 1.08, 0.]
        };
        let wrist = if raise {
            [0.113 * sign, 1.24, 0.50]
        } else {
            [0.19 * sign, 0.83, 0.]
        };
        pose.positions.extend([
            (a, [0.19 * sign, 1.39, 0.]),
            (b, elbow),
            (c, wrist),
            (t, [0.10 * sign, 0.90, 0.]),
            (k, [0.10 * sign, 0.485, 0.012]),
            (f, [0.10 * sign, 0.07, 0.]),
        ]);
    }
    pose
}

fn verify_first_person(
    out_dir: &Path,
    renderer: &mut Renderer,
    rig: &mut RigAnimState,
    model: &mut stage_core::LoadedModel,
    lights: &LightSettings,
) -> anyhow::Result<Vec<serde_json::Value>> {
    use stage_core::fitting::{BodyFit, Wearer};
    use stage_render::{EyeLens, Viewpoint};
    let mut reports = Vec::new();
    let Some(fp) = rig
        .first_person
        .as_ref()
        .filter(|_| BodyFit::supported(&rig.body))
    else {
        return Ok(reports);
    };
    renderer.prepare_eyes(model, fp);
    renderer.output_size = (1280, 720);
    renderer.resize(1280, 720);
    renderer.toolbar = [1., 640., 2., 0.]; // Must never appear in the glasses.
    let camera = CameraState::fit(model, 1280. / 720.);
    model.skeleton.reset_to_rest();
    model.skeleton.update_world_matrices();
    model.apply_morphs(&Default::default());
    renderer.upload_dirty_morphs(model);
    let before = renderer.render_to_image(model, &camera, lights)?;
    let mut fit = BodyFit::default();
    for (name, angle, raise) in [
        ("13_eyes_hands", 39_f32, true),
        ("14_eyes_floor", 88., false),
        ("15_eyes_level", 0., false),
        ("16_eyes_rotation", 88., false),
    ] {
        let mut pose = measured_pose(angle.to_radians(), raise);
        if name == "16_eyes_rotation" {
            pose.positions.clear();
            pose.eye_center = None;
        }
        let raw = rig
            .update_first_person(model, &pose)
            .ok_or_else(|| anyhow::anyhow!("eye binding failed"))?;
        let Some(eyes) = fit.apply(
            &mut model.skeleton,
            &rig.body,
            &pose,
            raw,
            Wearer::default(),
        ) else {
            anyhow::bail!("invalid calibrated pose")
        };
        renderer.upload_dirty_morphs(model);
        let lens = EyeLens::default();
        let view = Viewpoint::FirstPerson { eyes, lens };
        let (_, clip, _) = view.matrices(1280. / 720.);
        let mut errors = std::collections::BTreeMap::new();
        for (&j, &point) in &pose.positions {
            if let Some(&i) = rig.body.indices.get(&j) {
                let error = model.skeleton.world_pos(i).distance(point.into());
                errors.insert(j, error);
            }
        }
        let mut visible = std::collections::BTreeMap::new();
        for j in [
            stage_core::body::Joint::LeftHand,
            stage_core::body::Joint::RightHand,
            stage_core::body::Joint::LeftFoot,
            stage_core::body::Joint::RightFoot,
        ] {
            if let Some(&i) = rig.body.indices.get(&j) {
                let ndc = clip.project_point3(model.skeleton.world_pos(i));
                if ndc.truncate().abs().max_element() <= 1. && (0.0..1.).contains(&ndc.z) {
                    visible.insert(j, [(ndc.x + 1.) * 640., (1. - ndc.y) * 360.]);
                }
            }
        }
        renderer.render_to_png(&out_dir.join(format!("{name}.png")), model, view, lights)?;
        reports.push(
            serde_json::json!({"name":name,"error_m":errors,"visible_px":visible,
            "eyes":eyes.position.to_array(),"forward":eyes.forward.to_array()}),
        );
    }
    // Switching back on a screen of identical size must also restore the
    // head, shadows, toolbar and lighting, without relying on resize.
    model.skeleton.reset_to_rest();
    model.skeleton.update_world_matrices();
    let restored = renderer.render_to_image(model, &camera, lights)?;
    anyhow::ensure!(
        restored == before,
        "stage changed after leaving first person"
    );
    Ok(reports)
}

/// Exercise default idle after the static/projection probes, without changing
/// the baseline captures. Measure final skinned joint transforms after physics.
fn verify_idle(
    out: &Path,
    renderer: &mut Renderer,
    rig: &mut RigAnimState,
    model: &mut stage_core::LoadedModel,
    physics: &mut PhysicsSystem,
    camera: &CameraState,
    lights: &LightSettings,
) -> anyhow::Result<serde_json::Value> {
    use stage_core::body::Joint::*;
    if !rig.has_idle_stance() && !rig.has_idle_arms() {
        return Ok(serde_json::Value::Null);
    }
    rig.idle_enabled = true;
    rig.time = 0.;
    let view = camera.tracking_view(renderer.output_size);
    let mut frames = Vec::new();
    let mut drift = 0f32;
    let mut elapsed = std::time::Duration::ZERO;
    for frame in 1..=360 {
        let start = std::time::Instant::now();
        rig.update_pose(model, physics, 1. / 60., None, &[], &view);
        elapsed += start.elapsed();
        let sk = &model.skeleton;
        if rig.has_idle_stance() {
            for j in [LeftFoot, RightFoot, LeftToes, RightToes] {
                if let Some(&id) = rig.body.indices.get(&j) {
                    let delta = sk.world_pos(id) - sk.bones[id].rest_world_mat.w_axis.truncate();
                    anyhow::ensure!(delta.is_finite(), "invalid foot position");
                    drift = drift.max(delta.length());
                }
            }
        }
        let filename = match frame {
            90 => "17_idle_a.png",
            225 => "18_idle_mid.png",
            345 => "19_idle_b.png",
            _ => continue,
        };
        let mut points = std::collections::BTreeMap::new();
        for (&j, &id) in &rig.body.indices {
            points.insert(j, sk.world_pos(id).to_array());
        }
        renderer.upload_dirty_morphs(model);
        renderer.render_to_png(&out.join(filename), model, camera, lights)?;
        frames.push(
            serde_json::json!({"image":filename,"time_s":frame as f32/60., "positions_m":points}),
        );
    }
    Ok(
        serde_json::json!({"frames":frames,"max_foot_drift_m":rig.has_idle_stance().then_some(drift),
        "cpu_step_us":elapsed.as_micros()/360}),
    )
}

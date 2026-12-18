use glam::{Vec2, Vec3};

/// Half-float converter (IEEE 754 binary16) without extra crate dependency.
pub fn f32_to_f16(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x7fffff;
    if exp == 255 {
        return sign | 0x7c00 | if mant != 0 { 0x0200 } else { 0 };
    }
    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7c00;
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign;
        }
        let m = (mant | 0x800000) >> (1 - new_exp + 13);
        return sign | (m as u16);
    }
    sign | ((new_exp as u16) << 10) | ((mant >> 13) as u16)
}

pub struct IblTextures {
    pub irradiance_size: u32,
    pub irradiance_faces: [Vec<u16>; 6], // Rgba16Float
    pub prefilter_size: u32,
    pub prefilter_mips: u32,
    pub prefilter_data: Vec<[Vec<u16>; 6]>, // [mip][face] Rgba16Float
    pub brdf_size: u32,
    pub brdf_data: Vec<u16>, // Rgba16Float (r=scale, g=bias, b=0, a=1)
}

fn cube_dir(face: usize, u: f32, v: f32) -> Vec3 {
    // Standard WebGPU/OpenGL cubemap texel directions (+X,-X,+Y,-Y,+Z,-Z)
    let dir = match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    };
    dir.normalize()
}

/// Studio HDR environment:
/// warm key softbox + cool sky fill + crisp rim strip + grounded bounce.
fn sample_studio_env(d: Vec3) -> Vec3 {
    let up = d.y.clamp(-1.0, 1.0);
    // Base trilight studio dome
    let sky = Vec3::new(0.46, 0.54, 0.68);
    let horizon = Vec3::new(0.32, 0.31, 0.34);
    let ground = Vec3::new(0.11, 0.095, 0.085);
    let mut c = if up >= 0.0 {
        horizon.lerp(sky, up.powf(0.65))
    } else {
        horizon.lerp(ground, (-up).powf(0.75))
    };

    // Warm key softbox (front-left-above)
    let key_dir = Vec3::new(-0.48, 0.56, 0.67).normalize();
    let kdot = d.dot(key_dir).max(0.0);
    c += Vec3::new(1.0, 0.94, 0.85) * (kdot.powf(28.0) * 5.2 + kdot.powf(6.0) * 0.75);

    // Secondary softbox right (keeps gold relief & shanwen armor gleaming)
    let right_dir = Vec3::new(0.72, 0.36, 0.59).normalize();
    let rdot = d.dot(right_dir).max(0.0);
    c += Vec3::new(0.78, 0.88, 1.0) * (rdot.powf(18.0) * 2.8 + rdot.powf(4.0) * 0.42);

    // Overhead broad studio strip
    let top_dir = Vec3::new(0.0, 0.96, 0.28).normalize();
    let tdot = d.dot(top_dir).max(0.0);
    c += Vec3::new(0.95, 0.96, 1.0) * (tdot.powf(14.0) * 2.1);

    // Back-right cool rim strip (separates dark cape/mane silhouette cleanly)
    let rim_dir = Vec3::new(0.45, 0.30, -0.84).normalize();
    let bdot = d.dot(rim_dir).max(0.0);
    c += Vec3::new(0.65, 0.82, 1.0) * (bdot.powf(24.0) * 3.4);

    // Subtle warm bounce from lower-front so belly armor & chin never crush black
    let bounce_dir = Vec3::new(-0.2, -0.6, 0.77).normalize();
    let fdot = d.dot(bounce_dir).max(0.0);
    c += Vec3::new(0.90, 0.72, 0.52) * (fdot.powf(5.0) * 0.32);

    c
}

fn radical_inverse_vdc(bits: u32) -> f32 {
    (bits.reverse_bits() as f32) * 2.3283064e-10
}

fn hammersley(i: u32, n: u32) -> Vec2 {
    Vec2::new(i as f32 / n as f32, radical_inverse_vdc(i))
}

fn tangent_basis(n: Vec3) -> (Vec3, Vec3) {
    let up = if n.z.abs() < 0.999 { Vec3::Z } else { Vec3::X };
    let tangent = up.cross(n).normalize();
    let bitangent = n.cross(tangent);
    (tangent, bitangent)
}

fn importance_sample_ggx(xi: Vec2, n: Vec3, roughness: f32) -> Vec3 {
    let a = roughness * roughness;
    let phi = 2.0 * std::f32::consts::PI * xi.x;
    let cos_theta = ((1.0 - xi.y) / (1.0 + (a * a - 1.0) * xi.y).max(1e-6)).sqrt();
    let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
    let h = Vec3::new(phi.cos() * sin_theta, phi.sin() * sin_theta, cos_theta);
    let (t, b) = tangent_basis(n);
    (t * h.x + b * h.y + n * h.z).normalize()
}

fn geometry_schlick_ggx_ibl(n_dot_v: f32, roughness: f32) -> f32 {
    let k = (roughness * roughness) * 0.5;
    n_dot_v / (n_dot_v * (1.0 - k) + k).max(1e-5)
}

fn geometry_smith_ibl(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    geometry_schlick_ggx_ibl(n_dot_v, roughness) * geometry_schlick_ggx_ibl(n_dot_l, roughness)
}

pub fn generate_studio_ibl() -> IblTextures {
    // 1. Diffuse irradiance cubemap (16x16x6 — ultra fast, smooth cosine integral)
    let irr_size: u32 = 16;
    let irr_samples: u32 = 64;
    let mut irradiance_faces: [Vec<u16>; 6] =
        std::array::from_fn(|_| Vec::with_capacity((irr_size * irr_size * 4) as usize));
    for (face, out) in irradiance_faces.iter_mut().enumerate() {
        for y in 0..irr_size {
            let v = (y as f32 + 0.5) / irr_size as f32 * 2.0 - 1.0;
            for x in 0..irr_size {
                let u = (x as f32 + 0.5) / irr_size as f32 * 2.0 - 1.0;
                let n = cube_dir(face, u, v);
                let (t, b) = tangent_basis(n);
                let mut acc = Vec3::ZERO;
                for i in 0..irr_samples {
                    let xi = hammersley(i, irr_samples);
                    let phi = 2.0 * std::f32::consts::PI * xi.x;
                    let cos_theta = (1.0 - xi.y).sqrt();
                    let sin_theta = xi.y.sqrt();
                    let dir =
                        (t * (phi.cos() * sin_theta) + b * (phi.sin() * sin_theta) + n * cos_theta)
                            .normalize();
                    acc += sample_studio_env(dir);
                }
                let irr = acc / irr_samples as f32;
                out.push(f32_to_f16(irr.x));
                out.push(f32_to_f16(irr.y));
                out.push(f32_to_f16(irr.z));
                out.push(f32_to_f16(1.0));
            }
        }
    }

    // 2. Specular prefiltered cubemap (64x64 base, 5 mip levels)
    let pf_size: u32 = 64;
    let pf_mips: u32 = 5;
    let mut prefilter_data = Vec::with_capacity(pf_mips as usize);
    for mip in 0..pf_mips {
        let sz = (pf_size >> mip).max(1);
        let roughness = mip as f32 / (pf_mips - 1) as f32;
        let samples: u32 = if mip == 0 { 1 } else { 48 };
        let mut faces: [Vec<u16>; 6] =
            std::array::from_fn(|_| Vec::with_capacity((sz * sz * 4) as usize));
        for (face, out) in faces.iter_mut().enumerate() {
            for y in 0..sz {
                let v = (y as f32 + 0.5) / sz as f32 * 2.0 - 1.0;
                for x in 0..sz {
                    let u = (x as f32 + 0.5) / sz as f32 * 2.0 - 1.0;
                    let r = cube_dir(face, u, v);
                    let c = if mip == 0 {
                        sample_studio_env(r)
                    } else {
                        let mut sum = Vec3::ZERO;
                        let mut weight = 0.0;
                        for i in 0..samples {
                            let xi = hammersley(i, samples);
                            let h = importance_sample_ggx(xi, r, roughness.max(0.02));
                            let l = (2.0 * r.dot(h) * h - r).normalize();
                            let ndotl = r.dot(l).max(0.0);
                            if ndotl > 0.0 {
                                sum += sample_studio_env(l) * ndotl;
                                weight += ndotl;
                            }
                        }
                        if weight > 0.0 {
                            sum / weight
                        } else {
                            sample_studio_env(r)
                        }
                    };
                    out.push(f32_to_f16(c.x));
                    out.push(f32_to_f16(c.y));
                    out.push(f32_to_f16(c.z));
                    out.push(f32_to_f16(1.0));
                }
            }
        }
        prefilter_data.push(faces);
    }

    // 3. Split-Sum BRDF LUT (64x64)
    let brdf_size: u32 = 64;
    let brdf_samples: u32 = 64;
    let mut brdf_data = Vec::with_capacity((brdf_size * brdf_size * 4) as usize);
    for y in 0..brdf_size {
        let roughness = ((y as f32 + 0.5) / brdf_size as f32).clamp(0.02, 1.0);
        for x in 0..brdf_size {
            let n_dot_v = ((x as f32 + 0.5) / brdf_size as f32).clamp(0.001, 1.0);
            let v = Vec3::new((1.0 - n_dot_v * n_dot_v).max(0.0).sqrt(), 0.0, n_dot_v);
            let n = Vec3::Z;
            let mut a = 0.0_f32;
            let mut b = 0.0_f32;
            for i in 0..brdf_samples {
                let xi = hammersley(i, brdf_samples);
                let h = importance_sample_ggx(xi, n, roughness);
                let l = (2.0 * v.dot(h) * h - v).normalize();
                let n_dot_l = l.z.max(0.0);
                let n_dot_h = h.z.max(0.0);
                let v_dot_h = v.dot(h).max(0.0);
                if n_dot_l > 0.0 {
                    let g = geometry_smith_ibl(n_dot_v, n_dot_l, roughness);
                    let g_vis = (g * v_dot_h) / (n_dot_h * n_dot_v).max(1e-5);
                    let fc = (1.0 - v_dot_h).powi(5);
                    a += (1.0 - fc) * g_vis;
                    b += fc * g_vis;
                }
            }
            a /= brdf_samples as f32;
            b /= brdf_samples as f32;
            brdf_data.push(f32_to_f16(a));
            brdf_data.push(f32_to_f16(b));
            brdf_data.push(0);
            brdf_data.push(f32_to_f16(1.0));
        }
    }

    IblTextures {
        irradiance_size: irr_size,
        irradiance_faces,
        prefilter_size: pf_size,
        prefilter_mips: pf_mips,
        prefilter_data,
        brdf_size,
        brdf_data,
    }
}

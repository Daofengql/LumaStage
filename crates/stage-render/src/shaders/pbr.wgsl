const PI: f32 = 3.14159265359;

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,
    key_dir_int: vec4<f32>,      // xyz = direction TOWARD light, w = intensity
    key_color: vec4<f32>,
    fill_dir_int: vec4<f32>,     // xyz = direction TOWARD light, w = intensity
    fill_color: vec4<f32>,
    rim_dir_int: vec4<f32>,      // xyz = direction TOWARD light, w = intensity
    ibl_em_shadow: vec4<f32>,    // x = ibl_intensity, y = emission_mult, z = shadow_bias, w = first person
};

struct MatUniforms {
    params0: vec4<f32>, // x=em_strength, y=bump_scale, z=refl_str, w=spec_str
    params1: vec4<f32>, // x=coat_str, y=coat_smooth, z=matcap_add, w=ao_strength
    params2: vec4<f32>, // x=is_fur, y=has_backface, z=has_matcap, w=direct_roughness (-1 = use orm)
    params3: vec4<f32>, // x=has_em, y=double_sided, z=shadow_recv, w=normal and ORM maps (front then back)
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var<storage, read> bones: array<mat4x4<f32>>;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(0) @binding(4) var ibl_irradiance: texture_cube<f32>;
@group(0) @binding(5) var ibl_prefilter: texture_cube<f32>;
@group(0) @binding(6) var brdf_lut: texture_2d<f32>;
@group(0) @binding(7) var ibl_sampler: sampler;

@group(1) @binding(0) var<uniform> mat: MatUniforms;
@group(1) @binding(1) var tex_bc: texture_2d<f32>;
@group(1) @binding(2) var tex_n: texture_2d<f32>;
@group(1) @binding(3) var tex_orm: texture_2d<f32>;
@group(1) @binding(4) var tex_em: texture_2d<f32>;
@group(1) @binding(5) var tex_bf_bc: texture_2d<f32>;
@group(1) @binding(6) var tex_bf_n: texture_2d<f32>;
@group(1) @binding(7) var tex_bf_orm: texture_2d<f32>;
@group(1) @binding(8) var tex_matcap: texture_2d<f32>;
@group(1) @binding(9) var mat_sampler: sampler;
@group(1) @binding(10) var matcap_sampler: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) joints: vec4<u32>,
    @location(5) weights: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_n: vec3<f32>,
    @location(2) world_t: vec3<f32>,
    @location(3) tan_sign: f32,
    @location(4) uv: vec2<f32>,
    @location(5) shadow_pos: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let w = in.weights;
    let wsum = w.x + w.y + w.z + w.w;
    var wp: vec4<f32>;
    var wn: vec3<f32>;
    var wt: vec3<f32>;
    if (wsum > 0.0001) {
        let m = bones[in.joints.x] * w.x
              + bones[in.joints.y] * w.y
              + bones[in.joints.z] * w.z
              + bones[in.joints.w] * w.w;
        let m3 = mat3x3<f32>(m[0].xyz, m[1].xyz, m[2].xyz);
        wp = m * vec4<f32>(in.pos, 1.0);
        wn = normalize(m3 * in.normal);
        if (frame.ibl_em_shadow.w > 0.5) {
            // Segment fitting stretches length and thickness independently.
            // The cofactor maps normals without a matrix inverse per vertex.
            let cofactor = mat3x3<f32>(cross(m3[1],m3[2]),cross(m3[2],m3[0]),cross(m3[0],m3[1]));
            let normal = cofactor * in.normal;
            if (dot(normal, normal) > 1e-16) {
                wn = normalize(normal) * select(1.,-1.,dot(m3[0],cofactor[0]) < 0.);
            }
        }
        wt = normalize(m3 * in.tangent.xyz);
    } else {
        wp = vec4<f32>(in.pos, 1.0);
        wn = normalize(in.normal);
        wt = normalize(in.tangent.xyz);
    }

    var out: VsOut;
    out.clip_pos = frame.view_proj * wp;
    out.world_pos = wp.xyz;
    out.world_n = wn;
    out.world_t = wt;
    out.tan_sign = in.tangent.w;
    out.uv = in.uv;
    out.shadow_pos = frame.light_vp * wp;
    return out;
}

fn d_ggx(ndoth: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn g_schlick_ggx(ndotx: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) * 0.125;
    return ndotx / max(ndotx * (1.0 - k) + k, 1e-5);
}

fn g_smith(ndotv: f32, ndotl: f32, roughness: f32) -> f32 {
    return g_schlick_ggx(ndotv, roughness) * g_schlick_ggx(ndotl, roughness);
}

fn f_schlick(cos_t: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_t, 0.0, 1.0), 5.0);
}

fn f_schlick_rough(cos_t: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    return f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * pow(clamp(1.0 - cos_t, 0.0, 1.0), 5.0);
}

fn eval_brdf_light(
    n: vec3<f32>, v: vec3<f32>, l: vec3<f32>,
    radiance: vec3<f32>, albedo: vec3<f32>,
    metallic: f32, roughness: f32, f0: vec3<f32>,
    spec_mult: f32
) -> vec3<f32> {
    let ndotl = max(dot(n, l), 0.0);
    if (ndotl <= 0.0) { return vec3<f32>(0.0); }
    let ndotv = max(dot(n, v), 1e-4);
    let h = normalize(v + l);
    let ndoth = max(dot(n, h), 0.0);
    let vdoth = max(dot(v, h), 0.0);

    let ndf = d_ggx(ndoth, roughness);
    let g = g_smith(ndotv, ndotl, roughness);
    let f = f_schlick(vdoth, f0);
    let spec = (ndf * g * f) / max(4.0 * ndotv * ndotl, 1e-4) * spec_mult;
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
    return (kd * albedo / PI + spec) * radiance * ndotl;
}

fn sample_shadow(shadow_pos: vec4<f32>, ndotl: f32) -> f32 {
    if (mat.params3.z < 0.5 || ndotl <= 0. || frame.key_dir_int.w <= 0.) { return 1.0; }
    let proj = shadow_pos.xyz / max(shadow_pos.w, 1e-5);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, 0.5 - proj.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
        return 1.0;
    }
    let bias = max(frame.ibl_em_shadow.z * (1.0 - ndotl), frame.ibl_em_shadow.z * 0.25);
    let z = proj.z - bias;
    let texel = vec2<f32>(1.0 / 2048.0);
    var sum = 0.0;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            sum = sum + textureSampleCompareLevel(
                shadow_map, shadow_sampler,
                uv + vec2<f32>(f32(dx), f32(dy)) * texel, z
            );
        }
    }
    return sum / 9.0;
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let use_bf = (!is_front) && (mat.params2.y > 0.5);

    var bc_sample: vec4<f32>;
    var n_sample = vec3<f32>(128.0 / 255.0, 128.0 / 255.0, 1.);
    var orm_sample = vec3<f32>(1., select(160.,180.,use_bf) / 255., 0.);
    let maps = u32(mat.params3.w);
    if (use_bf) {
        bc_sample = textureSample(tex_bf_bc, mat_sampler, in.uv);
        if ((maps & 4u) != 0u) { n_sample = textureSample(tex_bf_n, mat_sampler, in.uv).xyz; }
        if ((maps & 8u) != 0u) { orm_sample = textureSample(tex_bf_orm, mat_sampler, in.uv).xyz; }
    } else {
        bc_sample = textureSample(tex_bc, mat_sampler, in.uv);
        if ((maps & 1u) != 0u) { n_sample = textureSample(tex_n, mat_sampler, in.uv).xyz; }
        if ((maps & 2u) != 0u) { orm_sample = textureSample(tex_orm, mat_sampler, in.uv).xyz; }
    }

    let albedo = bc_sample.rgb;
    let alpha = bc_sample.a;
    let direct_r = mat.params2.w;
    var ao = mix(1.0, orm_sample.r, mat.params1.w);
    var roughness = clamp(orm_sample.g, 0.04, 1.0);
    var metallic = clamp(orm_sample.b, 0.0, 1.0);
    if (direct_r >= 0.0) {
        ao = 1.0;
        roughness = clamp(direct_r, 0.04, 1.0);
        metallic = 0.0;
    }

    // Geometric + tangent-space normal
    var ng = normalize(in.world_n);
    if (mat.params3.y > 0.5 && !is_front) {
        ng = -ng;
    }
    let bump = mat.params0.y;
    var n = ng;
    if (bump > 0.001) {
        let t_ortho = normalize(in.world_t - ng * dot(ng, in.world_t));
        let b = cross(ng, t_ortho) * in.tan_sign;
        var tn = n_sample * 2.0 - 1.0;
        tn = vec3<f32>(tn.x * bump, tn.y * bump, tn.z);
        n = normalize(t_ortho * tn.x + b * tn.y + ng * tn.z);
    }

    let v = normalize(frame.cam_pos.xyz - frame.cam_pos.w * in.world_pos);
    let ndotv = max(dot(n, v), 1e-4);

    let refl_str = mat.params0.z;
    let spec_str = mat.params0.w;
    let is_fur = mat.params2.x > 0.5;
    // Restrain dielectric specular on matte fur so it matches V40/Poiyomi velvety wool-fur look!
    let f0 = mix(vec3<f32>(0.04 * mix(0.25, 1.0, spec_str)), albedo, metallic);
    let direct_spec_mult = mix(spec_str, 1.0, metallic);

    // Direct lights
    let kl = normalize(frame.key_dir_int.xyz);
    let key_ndotl = max(dot(n, kl), 0.0);
    let sh = mix(0.28, 1.0, sample_shadow(in.shadow_pos, key_ndotl));
    var lo = eval_brdf_light(
        n, v, kl, frame.key_color.rgb * frame.key_dir_int.w * sh,
        albedo, metallic, roughness, f0, direct_spec_mult
    );

    let fl = normalize(frame.fill_dir_int.xyz);
    lo = lo + eval_brdf_light(
        n, v, fl, frame.fill_color.rgb * frame.fill_dir_int.w,
        albedo, metallic, roughness, f0, direct_spec_mult
    );

    // Split-Sum HDR IBL
    let r = reflect(-v, n);
    let irr = textureSample(ibl_irradiance, ibl_sampler, n).rgb;
    let prefilter = textureSampleLevel(ibl_prefilter, ibl_sampler, r, roughness * 4.0).rgb;
    let brdf = textureSample(brdf_lut, ibl_sampler, vec2<f32>(ndotv, roughness)).rg;
    let f_ibl = f_schlick_rough(ndotv, f0, roughness);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let ibl_diff = kd_ibl * albedo * irr;
    let ibl_spec_mult = mix(refl_str, 1.0, metallic);
    let ibl_spec = prefilter * (f_ibl * brdf.x + brdf.y) * ibl_spec_mult;
    let ambient = (ibl_diff + ibl_spec) * ao * frame.ibl_em_shadow.x;

    // Clearcoat (cornea on eyes & wet mouth mucosa)
    var coat = vec3<f32>(0.0);
    let coat_str = mat.params1.x;
    if (coat_str > 0.001) {
        let coat_r = clamp(1.0 - mat.params1.y, 0.04, 0.6);
        let h = normalize(v + kl);
        let c_ndf = d_ggx(max(dot(n, h), 0.0), coat_r);
        let c_f = 0.04 + 0.96 * pow(clamp(1.0 - max(dot(v, h), 0.0), 0.0, 1.0), 5.0);
        let c_refl = textureSampleLevel(ibl_prefilter, ibl_sampler, r, coat_r * 4.0).rgb;
        coat = (frame.key_color.rgb * frame.key_dir_int.w * c_ndf * c_f * 0.25 * key_ndotl * sh
             + c_refl * (0.04 + 0.96 * pow(clamp(1.0 - ndotv, 0.0, 1.0), 5.0)) * 0.85) * coat_str;
    }

    // MatCap additive highlight for the 5 metals (matches Poiyomi POI_MATCAP0, tuned for deep gold relief!)
    var matcap_add = vec3<f32>(0.0);
    if (mat.params2.z > 0.5) {
        let vn = normalize((mat3x3<f32>(frame.view[0].xyz, frame.view[1].xyz, frame.view[2].xyz)) * n);
        let mc_uv = vec2<f32>(vn.x * 0.5 + 0.5, 0.5 - vn.y * 0.5);
        let mc = textureSample(tex_matcap, matcap_sampler, mc_uv).rgb;
        matcap_add = mc * (mat.params1.z * 0.55) * mix(vec3<f32>(1.0), albedo * 1.15, metallic * 0.70) * ao;
    }

    // Crisp rim highlight (separates silhouette on dark cape/hair against desktop & green screen)
    let rim_pow = select(3.5, 4.2, is_fur);
    let rim_f = pow(clamp(1.0 - ndotv, 0.0, 1.0), rim_pow);
    let rim_mask = smoothstep(-0.2, 0.7, dot(n, normalize(frame.rim_dir_int.xyz)) * 0.5 + 0.5);
    let rim_tint = select(vec3<f32>(0.78, 0.88, 1.0), mix(albedo, vec3<f32>(1.0, 0.96, 0.88), 0.35), is_fur);
    let rim = rim_tint * rim_f * rim_mask * frame.rim_dir_int.w * select(0.45, 0.28, is_fur) * ao;

    // Linear emission (exact V40/Poiyomi multipliers: 3.10 / 1.04 / 0.90)
    var em = vec3<f32>(0.0);
    if (mat.params3.x > 0.5) {
        em = textureSample(tex_em, mat_sampler, in.uv).rgb * mat.params0.x * frame.ibl_em_shadow.y;
    }

    let color = ambient + lo + coat + matcap_add + rim + em;
    return vec4<f32>(max(color, vec3<f32>(0.0)), alpha);
}

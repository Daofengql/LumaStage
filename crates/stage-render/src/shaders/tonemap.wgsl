struct PostParams {
    exposure: f32,
    bloom_strength: f32,
    bg_mode: u32,       // 0=Transparent, 1=GreenScreen, 2=BlueScreen, 3=StudioDark, 4=Opaque black (first person)
    output_srgb_encode: u32, // 1 if target format is non-sRGB (Rgba8Unorm), 0 if sRGB swapchain
    toolbar: vec4<f32>,
};

@group(0) @binding(0) var hdr_tex: texture_2d<f32>;
@group(0) @binding(1) var bloom_tex: texture_2d<f32>;
@group(0) @binding(2) var post_samp: sampler;
@group(0) @binding(3) var<uniform> params: PostParams;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) idx: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>( 3.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    var out: VsOut;
    let xy = p[idx];
    out.pos = vec4<f32>(xy, 0.0, 1.0);
    out.uv = vec2<f32>(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return out;
}

fn aces_film(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// Five 40 dp hit regions centered over the stage, only in edit mode.
fn rounded(p:vec2<f32>,half:vec2<f32>,r:f32)->f32{
    let d=abs(p)-half+vec2<f32>(r);
    return length(max(d,vec2<f32>(0.)))+min(max(d.x,d.y),0.)-r;
}
fn glyph(p:vec2<f32>,idx:i32)->f32{
    let q=abs(p);
    let a=max(q.x,q.y);
    let b=min(q.x,q.y);
    if idx==0 {
        return min(max(a-9.,b-0.9),max(abs(a+b-9.)-1.1,b-3.8));
    }
    if idx==1 {
        return min(length(q)-1.6,max(abs(a-8.)-0.95,3.-b));
    }
    if idx==2 {
        let ring=abs(length(p)-7.)-1.;
        let arrow=max(abs(p.x+7.)-1.,abs(p.y+5.5)-3.5);
        let tip=max(abs(p.x+4.)-3.8,abs(p.y+3.)-1.);
        return min(min(arrow,tip),select(ring,10.,p.x< -5. && p.y> -2. && p.y<3.));
    }
    if idx==3 {
        let y=clamp(round(p.y/6.),-1.,1.);
        let l=vec2<f32>(p.x,p.y-y*6.);
        return min(max(abs(l.x)-8.,abs(l.y)-0.8),length(l-vec2<f32>(select(-3.,3.,y==0.),0.))-2.3);
    }
    let body=abs(rounded(p-vec2<f32>(0.,3.5),vec2<f32>(7.,5.),1.5))-0.9;
    let shackle=max(abs(rounded(p+vec2<f32>(0.,3.5),vec2<f32>(4.5,5.),4.))-0.9,p.y+1.);
    return min(min(body,shackle),length(p-vec2<f32>(0.,3.5))-1.5);
}

@fragment
fn fs_tonemap(in: VsOut) -> @location(0) vec4<f32> {
    let fg = textureSample(hdr_tex, post_samp, in.uv);
    var bloom = vec3<f32>(0.);
    if params.bloom_strength > 0. {
        bloom = textureSample(bloom_tex, post_samp, in.uv).rgb * params.bloom_strength;
    }

    if params.toolbar.x>0. {
        let q=(in.pos.xy-vec2<f32>(params.toolbar.y,0.))/params.toolbar.x-vec2<f32>(0.,36.);
        let edge=rounded(q,vec2<f32>(104.,23.),12.);
        if edge<0. {
            let idx=clamp(i32(floor((q.x+100.)/40.)),0,4);
            let p=q-vec2<f32>(f32(idx-2)*40.,0.);
            let hover=f32(idx)==params.toolbar.z;
            let bg=select(vec3<f32>(0.012,0.019,0.024),vec3<f32>(0.025,0.092,0.078),hover && rounded(p,vec2<f32>(18.,18.),8.)<0.);
            let fg_icon=select(vec3<f32>(0.73,0.81,0.85),vec3<f32>(0.13,0.78,0.57),hover);
            let rgb=mix(bg,fg_icon,1.-smoothstep(-0.45,0.45,glyph(p,idx)));
            let shaded= select(rgb,vec3<f32>(0.07,0.105,0.108),edge> -1.);
            return vec4<f32>(select(shaded,linear_to_srgb(shaded),params.output_srgb_encode==1u),1.);
        }
    }

    // MSAA resolve against (0,0,0,0) produces premultiplied foreground RGB!
    // Un-premultiply before ACES so silhouette AA edges have zero dark fringes on desktop / green screen.
    let fg_a = clamp(fg.a, 0.0, 1.0);
    let fg_straight = fg.rgb / max(fg_a, 1e-4);
    let fg_hdr = fg_straight * params.exposure + bloom;
    let fg_ldr = aces_film(max(fg_hdr, vec3<f32>(0.0)));

    var out_rgb: vec3<f32>;
    var out_a: f32;

    if (params.bg_mode == 0u) {
        let bg_bloom = aces_film(max(bloom, vec3<f32>(0.0)));
        let bloom_a = clamp(dot(bg_bloom, vec3<f32>(0.33, 0.5, 0.17)) * 0.85, 0.0, 0.65);
        out_a = max(fg_a, bloom_a);
        // Premultiplied alpha output for wgpu PreMultiplied / DWM desktop compositing
        out_rgb = mix(bg_bloom * bloom_a, fg_ldr * fg_a, fg_a);
        if (params.output_srgb_encode == 1u) {
            out_rgb = linear_to_srgb(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
        }
        return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
    } else if (params.bg_mode == 4u) {
        // Optical see-through displays need unlit pixels, never desktop alpha.
        out_rgb = fg_ldr * fg_a;
        out_a = 1.0;
    } else if (params.bg_mode == 1u) {
        // Exact pure OBS chroma green #00FF00 (bypassed around ACES so keying is razor clean!)
        let chroma = vec3<f32>(0.0, 1.0, 0.0);
        out_rgb = mix(chroma, fg_ldr, fg_a);
        out_a = 1.0;
    } else if (params.bg_mode == 2u) {
        // OBS chroma blue
        let chroma = vec3<f32>(0.0, 0.06, 0.95);
        out_rgb = mix(chroma, fg_ldr, fg_a);
        out_a = 1.0;
    } else {
        // Studio dark gradient backdrop
        let d = length((in.uv - vec2<f32>(0.5, 0.45)) * vec2<f32>(1.4, 1.1));
        let bg_lin = mix(vec3<f32>(0.042, 0.056, 0.082), vec3<f32>(0.010, 0.014, 0.022), smoothstep(0.0, 1.0, d));
        out_rgb = mix(bg_lin + bloom * 0.40, fg_ldr, fg_a);
        out_a = 1.0;
    }

    if (params.output_srgb_encode == 1u) {
        out_rgb = linear_to_srgb(out_rgb);
    }
    return vec4<f32>(out_rgb, out_a);
}

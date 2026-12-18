pub struct RenderTargets {
    pub width: u32,
    pub height: u32,
    pub hdr_msaa_view: wgpu::TextureView,
    pub hdr_resolve_tex: wgpu::Texture,
    pub hdr_resolve_view: wgpu::TextureView,
    pub depth_msaa_view: wgpu::TextureView,
    pub bloom_w: u32,
    pub bloom_h: u32,
    pub bloom_a_view: wgpu::TextureView,
    pub bloom_b_view: wgpu::TextureView,
    pub bloom_extract_bg: wgpu::BindGroup,
    pub bloom_h_bg: wgpu::BindGroup,
    pub bloom_v_bg: wgpu::BindGroup,
    pub tonemap_bg: wgpu::BindGroup,
}

impl RenderTargets {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        msaa_samples: u32,
        bloom_bgl: &wgpu::BindGroupLayout,
        tonemap_bgl: &wgpu::BindGroupLayout,
        bloom_extract_ub: &wgpu::Buffer,
        bloom_h_ub: &wgpu::Buffer,
        bloom_v_ub: &wgpu::Buffer,
        tonemap_ub: &wgpu::Buffer,
        post_sampler: &wgpu::Sampler,
    ) -> Self {
        let (w, h) = (width.max(1), height.max(1));
        let (bw, bh) = ((w / 2).max(1), (h / 2).max(1));

        let hdr_msaa_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("hdr_msaa"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: msaa_samples,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        let hdr_resolve_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hdr_resolve"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let hdr_resolve_view = hdr_resolve_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_msaa_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("depth_msaa"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: msaa_samples,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mk_bloom = |label: &str| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: bw,
                        height: bh,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let bloom_a_view = mk_bloom("bloom_a");
        let bloom_b_view = mk_bloom("bloom_b");

        let mk_bg = |view: &wgpu::TextureView, ub: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: bloom_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(post_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: ub.as_entire_binding(),
                    },
                ],
            })
        };
        let bloom_extract_bg = mk_bg(&hdr_resolve_view, bloom_extract_ub);
        let bloom_h_bg = mk_bg(&bloom_a_view, bloom_h_ub);
        let bloom_v_bg = mk_bg(&bloom_b_view, bloom_v_ub);

        let tonemap_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tonemap_bg"),
            layout: tonemap_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&hdr_resolve_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bloom_a_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(post_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: tonemap_ub.as_entire_binding(),
                },
            ],
        });

        Self {
            width: w,
            height: h,
            hdr_msaa_view,
            hdr_resolve_tex,
            hdr_resolve_view,
            depth_msaa_view,
            bloom_w: bw,
            bloom_h: bh,
            bloom_a_view,
            bloom_b_view,
            bloom_extract_bg,
            bloom_h_bg,
            bloom_v_bg,
            tonemap_bg,
        }
    }
}

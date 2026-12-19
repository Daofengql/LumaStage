//! Asynchronous transparent-window hit testing. One 8-byte texel rides along
//! with the current frame, never a second submission or a blocking device poll.
use std::sync::mpsc::{self, Receiver, TryRecvError};

struct Pending {
    point: (i32, i32),
    ready: Receiver<Result<(), wgpu::BufferAsyncError>>,
}

pub(crate) struct HitProbe {
    buffer: wgpu::Buffer,
    pending: Option<Pending>,
    request: Option<(i32, i32)>,
    copied: Option<(i32, i32)>,
}

impl HitProbe {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("hit_staging"),
                size: 8,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            pending: None,
            request: None,
            copied: None,
        }
    }

    pub fn request(&mut self, point: (i32, i32)) {
        if self.pending.is_none() {
            self.request = Some(point);
        }
    }

    pub fn copy(&mut self, enc: &mut wgpu::CommandEncoder, src: &wgpu::Texture, size: (u32, u32)) {
        let Some((x, y)) = self.request.take() else {
            return;
        };
        if x < 0 || y < 0 || x as u32 >= size.0 || y as u32 >= size.1 {
            return;
        }
        let mut from = src.as_image_copy();
        from.origin = wgpu::Origin3d {
            x: x as u32 * src.width() / size.0,
            y: y as u32 * src.height() / size.1,
            z: 0,
        };
        enc.copy_texture_to_buffer(
            from,
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout::default(),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.copied = Some((x, y));
    }

    pub fn submitted(&mut self) {
        let Some(point) = self.copied.take() else {
            return;
        };
        let (tx, ready) = mpsc::channel();
        self.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        self.pending = Some(Pending { point, ready });
    }

    pub fn poll(&mut self, device: &wgpu::Device, cursor: Option<(i32, i32)>) -> Option<bool> {
        let pending = self.pending.as_ref()?;
        device.poll(wgpu::Maintain::Poll);
        let result = match pending.ready.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(Ok(())) => {
                let data = self.buffer.slice(..).get_mapped_range();
                let alpha = u16::from_le_bytes([data[6], data[7]]);
                (0x3000..0x7c00).contains(&alpha)
            }
            _ => true,
        };
        let (x, y) = pending.point;
        self.buffer.unmap();
        self.pending = None;
        cursor
            .filter(|&(cx, cy)| cx.abs_diff(x) <= 4 && cy.abs_diff(y) <= 4)
            .map(|_| result)
    }

    pub fn reset(&mut self) {
        self.request = None;
        self.copied = None;
        if self.pending.take().is_some() {
            self.buffer.unmap();
        }
    }
}

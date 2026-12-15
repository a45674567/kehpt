//! Stripe-based float compute. Never silently change devices mid-render.
use anyhow::{ensure, Context, Result};
use image::Rgb32FImage;
use rayon::prelude::*;
use wgpu::{util::DeviceExt, *};

#[derive(Clone, Copy)]
pub(super) struct Grade {
    pub gain: [f32; 3],
    pub detail: f32,
    pub filmic: bool,
}

impl Grade {
    pub fn cpu(self, image: &mut Rgb32FImage) -> Result<()> {
        if self.gain == [1.0; 3] && self.detail == 0.0 && !self.filmic {
            return Ok(());
        }
        let width = image.width() as usize;
        let row = width * 3;
        // Retain one unchanged row on each side of a stripe.
        stripes(image, |src, out, start| {
            out.par_chunks_mut(row).enumerate().for_each(|(y, dst)| {
                let line = y + start;
                for (x, pixel) in dst.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let i = line * row + x * 3;
                    for (k, v) in pixel.iter_mut().enumerate() {
                        let centre = src[i + k];
                        let mean = (src[line * row + x.saturating_sub(1) * 3 + k]
                            + src[line * row + (x + 1).min(width - 1) * 3 + k]
                            + src[line.saturating_sub(1) * row + x * 3 + k]
                            + src[(line + 1).min(src.len() / row - 1) * row + x * 3 + k])
                            * 0.25;
                        *v = ((centre + self.detail * (centre - mean)) * self.gain[k]).max(0.);
                    }
                    let peak = pixel[0].max(pixel[1]).max(pixel[2]);
                    if self.filmic && peak > 0.65 {
                        let scale = (1. - 0.1225 / (peak - 0.30)) / peak;
                        for v in pixel {
                            *v *= scale;
                        }
                    }
                }
            });
            Ok(())
        })
    }

    pub fn gpu(self, image: &mut Rgb32FImage) -> Result<String> {
        let instance = Instance::new(&InstanceDescriptor {
            backends: Backends::PRIMARY,
            ..Default::default()
        });
        let adapter =
            pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
                .context("No compute adapter available. Disable GPU processing.")?;
        let info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None))?;
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Kehpt grade"),
            source: ShaderSource::Wgsl(include_str!("grade.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("Linear white balance, exposure, detail and highlight shoulder"),
            layout: None,
            module: &shader,
            entry_point: Some("grade"),
            compilation_options: Default::default(),
            cache: None,
        });
        let w = image.width();
        ensure!(
            w.div_ceil(16) <= device.limits().max_compute_workgroups_per_dimension,
            "Image too wide for compute adapter"
        );
        stripes(image, |src, out, start| {
            let rows = out.len() as u32 / (w * 3);
            let params = [
                w,
                src.len() as u32 / (w * 3),
                start as u32,
                rows,
                self.gain[0].to_bits(),
                self.gain[1].to_bits(),
                self.gain[2].to_bits(),
                self.detail.to_bits(),
                self.filmic as u32,
                0,
                0,
                0,
            ];
            let upload = |contents: &[u8], usage| {
                device.create_buffer_init(&util::BufferInitDescriptor {
                    label: None,
                    contents,
                    usage,
                })
            };
            let input = upload(bytemuck::cast_slice(src), BufferUsages::STORAGE);
            let config = upload(bytemuck::cast_slice(&params), BufferUsages::UNIFORM);
            let size = std::mem::size_of_val(out) as u64;
            let alloc = |usage| {
                device.create_buffer(&BufferDescriptor {
                    label: None,
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let output = alloc(BufferUsages::STORAGE | BufferUsages::COPY_SRC);
            let staging = alloc(BufferUsages::MAP_READ | BufferUsages::COPY_DST);
            let bindings = device.create_bind_group(&BindGroupDescriptor {
                layout: &pipeline.get_bind_group_layout(0),
                label: None,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: config.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bindings, &[]);
                pass.dispatch_workgroups(w.div_ceil(16), rows.div_ceil(16), 1);
            }
            encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, size);
            queue.submit([encoder.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            staging.slice(..).map_async(MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            let _ = device.poll(Maintain::Wait);
            rx.recv()??;
            bytemuck::cast_slice_mut::<f32, u8>(out)
                .copy_from_slice(&staging.slice(..).get_mapped_range());
            staging.unmap();
            Ok(())
        })?;
        Ok(format!(
            "{} ({:?}, {:?})",
            info.name, info.backend, info.device_type
        ))
    }
}

fn stripes(
    image: &mut Rgb32FImage,
    mut apply: impl FnMut(&[f32], &mut [f32], usize) -> Result<()>,
) -> Result<()> {
    let row = image.width() as usize * 3;
    let height = image.height() as usize;
    let lines = (3_000_000 / row).clamp(1, 512);
    let data = image.as_mut();
    let mut halo = Vec::new();
    for y in (0..height).step_by(lines) {
        super::check_cancel()?;
        let end = (y + lines).min(height);
        let mut src = std::mem::take(&mut halo);
        src.extend_from_slice(&data[y * row..(end + 1).min(height) * row]);
        halo.extend_from_slice(&data[(end - 1) * row..end * row]);
        apply(&src, &mut data[y * row..end * row], usize::from(y > 0))?;
    }
    Ok(())
}

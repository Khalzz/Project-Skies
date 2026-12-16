/*
    The HUD hidden behind whatever is between the eye and its glass (the canopy frame, a post): a frame plan step
    right after the HUD is drawn into its image, emptying the image's pixels over the glass where the world's depth
    is nearer than the glass (see hud_cover.wgsl). The scene hands it the glass each frame (`set_glass`). The depth
    is the snapshot the aerial perspective step takes, so the cockpit's solid parts are in it.
*/

use std::sync::Mutex;

use bytemuck::{Pod, Zeroable};
use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::prelude::App;
use wgpu::util::DeviceExt;

pub const STEP: &str = "hud_cover";

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Glass {
    center: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    lens: [f32; 4],
}

impl Glass {
    /*
        The glass with these `corners` (in the jet's frame: bottom left and right first, top left last - see
        hud::Hud::f16), the jet at `position` turned `attitude`, seen by a camera at `eye` turned `look`, its
        vertical field of view `fovy` degrees, its screen `aspect` wide, its planes at `near` and `far`.
    */
    #[allow(clippy::too_many_arguments)]
    pub fn seen(
        corners: &[Vector3<f32>],
        position: Vector3<f32>,
        attitude: UnitQuaternion<f32>,
        eye: Vector3<f32>,
        look: UnitQuaternion<f32>,
        fovy: f32,
        aspect: f32,
        (near, far): (f32, f32),
    ) -> Option<Glass> {
        // The rectangle round the outline, whatever the order its corners are in
        let [bottom_left, bottom_right, top_left] = crate::prefabs::aircraft::avionics::display::glass::pane_of(corners)?.frame;
        let seen = |point: Vector3<f32>| look.inverse() * (position + attitude * point - eye);
        let origin = seen(bottom_left);
        let (across, up) = (seen(bottom_right) - origin, seen(top_left) - origin);
        let center = origin + (across + up) / 2.0;
        let (width, height) = (across.norm(), up.norm());
        let (right, up) = (across.try_normalize(1e-6)?, up.try_normalize(1e-6)?);
        let tall = (fovy.to_radians() / 2.0).tan();
        Some(Glass {
            center: [center.x, center.y, center.z, 0.0],
            right: [right.x, right.y, right.z, width / 2.0],
            // A little over, for the crest
            up: [up.x, up.y, up.z, height / 2.0 + 0.01],
            lens: [tall * aspect, tall, near, far],
        })
    }
}

struct Pipeline {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

static GLASS: Mutex<Option<Glass>> = Mutex::new(None);
static PIPELINE: Mutex<Option<Pipeline>> = Mutex::new(None);

// This frame's glass; none, and nothing's hidden
pub fn set_glass(glass: Option<Glass>) {
    *GLASS.lock().unwrap() = glass;
}

// The frame plan step, `view` the HUD's image
pub fn draw(app: &mut App, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
    let Some(glass) = *GLASS.lock().unwrap() else { return };
    let gpu = &app.gpu;
    let format = gpu.config.format;
    let mut state = PIPELINE.lock().unwrap();
    if state.as_ref().is_none_or(|state| state.format != format) {
        *state = Some(build(&gpu.device, format));
    }
    let Some(state) = state.as_ref() else { return };
    empty(&gpu.device, encoder, state, view, &app.frame.depth.foam_depth_copy.view, &glass);
}

fn empty(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    state: &Pipeline,
    image: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    glass: &Glass,
) {
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(STEP),
        contents: bytemuck::bytes_of(glass),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(STEP),
        layout: &state.layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) },
        ],
    });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(STEP),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: image,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        occlusion_query_set: None,
        timestamp_writes: None,
    });
    pass.set_pipeline(&state.pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..3, 0..1);
}

fn build(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(STEP),
        source: wgpu::ShaderSource::Wgsl(include_str!("hud_cover.wgsl").into()),
    });
    let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(STEP),
        entries: &[
            entry(0, wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            }),
            entry(1, wgpu::BindingType::Texture {
                multisampled: false,
                view_dimension: wgpu::TextureViewDimension::D2,
                sample_type: wgpu::TextureSampleType::Depth,
            }),
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(STEP),
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(STEP),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    Pipeline { format, layout, pipeline }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u32 = 64;

    /*
        On the real GPU, without a window: a white image, a depth all `raw`, and the step over them with a small
        glass 0.4 m ahead. What's left of the image's (middle, corner).
    */
    fn covered_at(raw: f32) -> Option<(u8, u8)> {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let instance = wgpu::Instance::default();
        let adapter = runtime.block_on(instance.request_adapter(&Default::default())).ok()?;
        let (device, queue) = runtime.block_on(adapter.request_device(&Default::default())).ok()?;

        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = |format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let image = texture(format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = texture(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (image_view, depth_view) = (image.create_view(&Default::default()), depth.create_view(&Default::default()));

        // A glass 10 cm square dead ahead, through a 90 degree lens: the middle of the screen
        let corners = [
            Vector3::new(-0.05, -0.05, -0.4),
            Vector3::new(0.05, -0.05, -0.4),
            Vector3::new(-0.05, 0.05, -0.4),
        ];
        let still = UnitQuaternion::identity();
        let glass = Glass::seen(&corners, Vector3::zeros(), still, Vector3::zeros(), still, 90.0, 1.0, (0.1, 1000.0))?;

        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &image_view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(raw), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        empty(&device, &mut encoder, &build(&device, format), &image_view, &depth_view, &glass);

        let row = (SIZE * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * SIZE) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            image.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            image.size(),
        );
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.poll(wgpu::PollType::Wait).ok()?;
        let pixels = read.slice(..).get_mapped_range();
        let alpha = |x: u32, y: u32| pixels[(y * row + x * 4 + 3) as usize];
        Some((alpha(SIZE / 2, SIZE / 2), alpha(1, 1)))
    }

    #[test]
    fn only_what_is_nearer_than_the_glass_hides_the_hud() {
        // Reversed-Z: raw for a depth of `meters`, near 0.1 and far 1000
        let raw = |meters: f32| 0.1 * (1000.0 - meters) / (meters * (1000.0 - 0.1));
        let Some((middle, corner)) = covered_at(raw(0.2)) else {
            eprintln!("no GPU to test on");
            return;
        };
        assert_eq!((middle, corner), (0, 255), "something 20 cm off: hidden over the glass alone");
        assert_eq!(covered_at(raw(5.0)), Some((255, 255)), "the world beyond the glass hides nothing");
    }
}

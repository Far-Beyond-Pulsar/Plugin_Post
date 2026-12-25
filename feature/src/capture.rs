//! Camera captures: a second camera's picture, rendered into a texture the
//! host owns (Pulsar-Native#2465).
//!
//! The host publishes a [`CaptureFrame`] under [`CAMERA_CAPTURE_FRAME`]: each
//! capture's camera, size and output. The pass renders the ones that are due
//! as capture views of the frame (`helio_core::view`), so a capture shares the
//! frame's shadow maps, object data and probes and allocates only its own
//! colour and depth, then resolves the lit HDR colour into the output. Nothing
//! published, or nothing due, costs a payload lookup.
//!
//! The node is placed in the display slot, which no view graph includes, so a
//! capture never renders captures.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use glam::{DVec3, Mat4, Quat};
use helio_core::graph::ports::{Io, Opt, PortDecl, Ports, Value};
use helio_core::{
    GpuCameraUniforms, PassContext, PortReads, PrepareContext, RenderPass, Result as HelioResult,
    ViewContext, ViewRequest,
};

/// The graph node's kind.
pub const CAPTURE_NODE: &str = "helio.pass.camera_capture";
/// The pass's name, so a host can tell whether a pipeline renders captures.
pub const CAPTURE_PASS_NAME: &str = "CameraCapture";
/// The format of a capture's output texture.
pub const CAPTURE_OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const RESOLVE_WGSL: &str = include_str!("../shaders/camera_capture_resolve.wgsl");

/// One capture of the frame.
#[derive(Clone)]
pub struct CaptureRequest {
    /// Stable per capture while it lives, and small: the view graph and the
    /// targets are retained under it.
    pub key: u64,
    /// The camera, in world space: it looks down its rotation's -Z, +Y up.
    pub eye: DVec3,
    pub rotation: Quat,
    /// On the engine's depth convention (`helio_core::depth`).
    pub projection: Mat4,
    pub near: f32,
    /// The range of distance-limited effects.
    pub far: f32,
    /// The output's size in pixels.
    pub size: [u32; 2],
    /// Multiplies the scene-linear colour before it is stored.
    pub exposure: f32,
    /// A [`CAPTURE_OUTPUT_FORMAT`] render target of `size`.
    pub output: wgpu::TextureView,
    /// Whether to render it this frame.
    pub due: bool,
    /// Set once the output holds the picture asked for this frame. A capture
    /// refused (its view graph still building, the view budget spent) leaves
    /// it clear.
    pub drawn: Arc<AtomicBool>,
}

/// The frame's captures.
#[derive(Clone, Default)]
pub struct CaptureFrame {
    pub captures: Vec<CaptureRequest>,
}

pub const CAMERA_CAPTURE_FRAME: helio_core::PayloadContract<CaptureFrame> =
    helio_core::PayloadContract::new("pulsar.camera_capture.frame");

/// The camera of `request` as the frame's shaders read it, relative to
/// `world_origin`. `view_id` is the requesting view's identity, so per-view
/// rows (fog, post) follow the host's view.
pub fn capture_camera(
    request: &CaptureRequest,
    world_origin: DVec3,
    frame: u32,
    view_id: f32,
) -> GpuCameraUniforms {
    let eye = (request.eye - world_origin).as_vec3();
    let view = Mat4::from_quat(request.rotation.inverse()) * Mat4::from_translation(-eye);
    let mut camera = GpuCameraUniforms::new(
        view,
        request.projection,
        eye,
        request.near,
        request.far,
        frame,
        [0.0, 0.0],
        request.projection * view,
    );
    camera.jitter_frame[3] = view_id;
    camera
}

/// The capture pass's ports: the frame's captures, from the host.
#[derive(Clone, Copy)]
pub struct CapturePorts {
    frame: Opt<Value<CaptureFrame>>,
}

impl Ports for CapturePorts {
    fn declare(io: &mut Io) -> Self {
        Self {
            frame: io.payload(CAMERA_CAPTURE_FRAME),
        }
    }
}

struct Targets {
    size: [u32; 2],
    hdr: wgpu::Texture,
    hdr_view: wgpu::TextureView,
    depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    exposure: wgpu::Buffer,
    resolve: wgpu::BindGroup,
}

/// See the module doc.
pub struct CameraCapturePass {
    decls: Vec<PortDecl>,
    io: CapturePorts,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    targets: HashMap<u64, Targets>,
    frame: Option<Arc<CaptureFrame>>,
}

impl CameraCapturePass {
    pub fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Camera Capture Resolve"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let module = helio_core::shader::module(device, "Camera Capture Resolve", RESOLVE_WGSL);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Camera Capture Resolve"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Camera Capture Resolve"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: CAPTURE_OUTPUT_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let (decls, io) = CapturePorts::declared(Vec::new());
        Self {
            decls,
            io,
            pipeline,
            layout,
            targets: HashMap::new(),
            frame: None,
        }
    }

    fn make_targets(&self, device: &wgpu::Device, size: [u32; 2]) -> Targets {
        let texture = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let hdr = texture(
            "Camera Capture HDR",
            HDR_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let hdr_view = hdr.create_view(&Default::default());
        let depth = texture(
            "Camera Capture Depth",
            wgpu::TextureFormat::Depth32Float,
            // Copied by the view's Hi-Z pyramid.
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let depth_view = depth.create_view(&Default::default());
        let exposure = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Camera Capture Exposure"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let resolve = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Camera Capture Resolve"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&hdr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: exposure.as_entire_binding(),
                },
            ],
        });
        Targets {
            size,
            hdr,
            hdr_view,
            depth,
            depth_view,
            exposure,
            resolve,
        }
    }
}

impl RenderPass for CameraCapturePass {
    fn ports(&self) -> &[PortDecl] {
        &self.decls
    }

    fn name(&self) -> &'static str {
        CAPTURE_PASS_NAME
    }

    fn prepare(&mut self, ctx: &PrepareContext) -> HelioResult<()> {
        self.frame = ctx.try_value(self.io.frame);
        // A capture that left the frame frees its targets.
        if !self.targets.is_empty() {
            let frame = self.frame.as_deref();
            self.targets.retain(|key, _| {
                frame.is_some_and(|frame| frame.captures.iter().any(|c| c.key == *key))
            });
        }
        Ok(())
    }

    /// The captures of this frame, whose targets `prepare` has kept.
    fn retains_view(&self, key: u64) -> bool {
        self.targets.contains_key(&key)
    }

    fn renders_views(&self) -> bool {
        self.frame
            .as_ref()
            .is_some_and(|frame| frame.captures.iter().any(|capture| capture.due))
    }

    fn render_views(&mut self, views: &mut ViewContext<'_>) -> HelioResult<()> {
        let Some(frame) = self.frame.clone() else {
            return Ok(());
        };
        for capture in frame.captures.iter().filter(|capture| capture.due) {
            if !views.can_render() {
                break;
            }
            let size = [capture.size[0].max(1), capture.size[1].max(1)];
            if self
                .targets
                .get(&capture.key)
                .is_none_or(|targets| targets.size != size)
            {
                let targets = self.make_targets(views.device, size);
                self.targets.insert(capture.key, targets);
            }
            let Some(targets) = self.targets.get(&capture.key) else {
                continue;
            };
            let camera = capture_camera(
                capture,
                views.world_origin,
                views.frame_num as u32,
                views.camera_data.jitter_frame[3],
            );
            let rendered = views.render_view(&ViewRequest {
                key: capture.key,
                mirrored: false,
                camera,
                width: size[0],
                height: size[1],
                target: &targets.hdr_view,
                depth: &targets.depth_view,
                depth_texture: &targets.depth,
                seeds: &[(
                    helio_frame_api::color::SCENE_COLOR,
                    &targets.hdr,
                    &targets.hdr_view,
                )],
            })?;
            if !rendered {
                continue;
            }
            views.queue.write_buffer(
                &targets.exposure,
                0,
                bytemuck::cast_slice(&[capture.exposure, 0.0, 0.0, 0.0]),
            );
            let mut pass = views
                .encoder()
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Camera Capture Resolve"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &capture.output,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &targets.resolve, &[]);
            pass.draw(0..3, 0..1);
            capture.drawn.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn execute(&mut self, _ctx: &mut PassContext) -> HelioResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resolve_shader_is_valid() {
        let module = naga::front::wgsl::parse_str(RESOLVE_WGSL)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(RESOLVE_WGSL)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
    }
}

//! Each scene renderer's part for camera captures: before the frame renders,
//! it publishes which captures the level holds, where their cameras stand and
//! which are due, and owns the textures they draw into.
//!
//! A capture costs nothing until something reads its picture, and none while
//! the picture is not on screen (`helio_component::live_textures`). A level
//! with no capture costs one query.

use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use engine_backend::scene::SharedScene;
use engine_backend::subsystems::render::helio_renderer::RenderHostPart;
use glam::{DVec3, Mat4, Quat};
use helio_component::components::{CameraComponent, ResolvedProjection};
use helio_component::live_textures;
use helio_pass_post_volumes::{
    CAMERA_CAPTURE_FRAME, CAPTURE_OUTPUT_FORMAT, CAPTURE_PASS_NAME, CaptureFrame, CaptureRequest,
};
use pulsar_findings::{Category, Finding, Severity};
use pulsar_scene_model::attachments::{enabled_components, enabled_components_of};
use pulsar_scene_model::hierarchy_transform::world_matrix_of;
use pulsar_scene_model::motion::Stance;
use pulsar_scenedb::{Entity, World};

use crate::CameraCaptureComponent;

const PRESENCE_SOURCE: &str = "Camera captures: render pipeline";

/// The lens of a capture whose object has no camera component.
const DEFAULT_FOV_Y: f32 = std::f32::consts::FRAC_PI_3;
const DEFAULT_NEAR: f32 = 0.1;
const DEFAULT_FAR: f32 = 1000.0;

/// What the renderer keeps for one capture.
struct State {
    /// The pass retains its view under this; reused when freed.
    key: u64,
    /// Who this is to the live textures.
    producer: u64,
    name: String,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// The frame of the last picture drawn.
    drawn_at: Option<u64>,
    /// The requests that picture answered.
    answered: u64,
    /// The frame and requests of the picture asked for last frame.
    asked: Option<(u64, u64)>,
    /// Set by the pass when it drew what was asked.
    drawn: Arc<AtomicBool>,
}

/// See the module doc.
#[derive(Default)]
pub struct CameraCaptureHostPart {
    states: HashMap<Entity, State>,
    frame: u64,
    published: bool,
    /// The pipeline whose passes were last checked, and whether it lacked ours.
    checked: Option<(Option<String>, bool)>,
}

impl CameraCaptureHostPart {
    /// Say so when captures exist and the pipeline renders none.
    fn check_pipeline(&mut self, renderer: &helio::Renderer, any: bool) {
        if !renderer.pipeline_status().is_ready() || renderer.pipeline_building().is_some() {
            return;
        }
        let id = renderer.pipeline_id();
        let seen = self
            .checked
            .as_ref()
            .is_some_and(|(checked, _)| checked.as_deref() == id);
        if !seen {
            let lacking = !renderer.graph_members().contains(&CAPTURE_PASS_NAME);
            self.checked = Some((id.map(str::to_string), lacking));
        }
        let lacking = self.checked.as_ref().is_some_and(|(_, lacking)| *lacking);
        let findings =
            if lacking && any {
                let pipeline = id.unwrap_or("the active pipeline");
                vec![Finding::new(
                "camera-capture-pass-missing",
                Category::Project,
                Severity::Warning,
                "The render pipeline does not draw camera captures",
            )
            .detail(format!(
                "The level has camera captures, but {pipeline} has no `Views: Camera Captures` \
                 node, so their pictures stay black. Add the node, or use a shipped pipeline."
            ))
            .subject("Camera captures")]
            } else {
                Vec::new()
            };
        // Publishing the same set again costs nothing.
        pulsar_findings::publish(PRESENCE_SOURCE, findings);
    }

    /// The smallest key no capture holds: the pass keeps a view graph per key,
    /// so keys are reused.
    fn free_key(&self) -> u64 {
        (0..)
            .find(|key| self.states.values().all(|state| state.key != *key))
            .unwrap_or_default()
    }
}

/// The camera of the capture on `owner`: where it stands, how it is turned,
/// its projection for a picture of `size`, and its clip range.
fn camera_of(
    world: &World,
    owner: Entity,
    size: [u32; 2],
) -> Option<(DVec3, Quat, Mat4, f32, f32)> {
    let matrix = world_matrix_of(world, owner)?;
    let (_, rotation, position) = matrix.to_scale_rotation_translation();
    let mut rotation = rotation.as_quat();
    let mut eye = position;
    let camera = enabled_components_of::<CameraComponent>(world, owner)
        .into_iter()
        .map(|(_, camera)| camera)
        .max_by_key(|camera| camera.priority);
    let mut lens = None;
    if let Some(camera) = camera {
        (rotation, eye) = camera
            .rig()
            .stand(Stance::around(world, owner), rotation, eye);
        lens = Some(camera.resolved_projection());
    }
    let aspect = size[0] as f32 / size[1] as f32;
    let (projection, near, far) = match lens {
        Some(ResolvedProjection::Orthographic { half_height, .. }) => {
            let half_width = half_height * aspect;
            let range = (half_height * 200.0).max(4096.0);
            (
                helio_core::depth::orthographic(
                    -half_width,
                    half_width,
                    -half_height,
                    half_height,
                    -range,
                    range,
                ),
                -range,
                range,
            )
        }
        Some(ResolvedProjection::Perspective { fov_y, near, far }) => (
            helio_core::depth::perspective(fov_y, aspect, near),
            near,
            far,
        ),
        None => (
            helio_core::depth::perspective(DEFAULT_FOV_Y, aspect, DEFAULT_NEAR),
            DEFAULT_NEAR,
            DEFAULT_FAR,
        ),
    };
    Some((eye, rotation, projection, near, far))
}

fn output_texture(device: &wgpu::Device, size: [u32; 2]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Camera Capture Picture"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: CAPTURE_OUTPUT_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl RenderHostPart for CameraCaptureHostPart {
    fn publish_frame(
        &mut self,
        scene: &SharedScene,
        renderer: &mut helio::Renderer,
        _camera: Option<&helio::Camera>,
    ) {
        static PRODUCER: AtomicU64 = AtomicU64::new(1);
        self.frame += 1;
        let frame = self.frame;
        let store = scene.read();
        let world = &store.world;
        if world.query::<&CameraCaptureComponent>().next().is_none() {
            self.states.clear();
            if std::mem::take(&mut self.published) {
                renderer.clear_scene_payload(&CAMERA_CAPTURE_FRAME);
            }
            self.check_pipeline(renderer, false);
            return;
        }
        let Some(mirror) = world.gpu_mirror() else {
            return;
        };
        let device = mirror.store().device_arc();
        let mut captures = Vec::new();
        let mut present = Vec::new();
        for (instance, owner, capture) in enabled_components::<CameraCaptureComponent>(world) {
            let name = capture.texture_name.trim();
            if !capture.enabled || name.is_empty() {
                continue;
            }
            present.push(instance);
            let size = capture.size();
            if self.states.get(&instance).is_none_or(|state| {
                state.name != name || [state.texture.width(), state.texture.height()] != size
            }) {
                let key = match self.states.get(&instance) {
                    Some(state) => state.key,
                    None => self.free_key(),
                };
                let texture = output_texture(&device, size);
                let view = texture.create_view(&Default::default());
                self.states.insert(
                    instance,
                    State {
                        key,
                        producer: PRODUCER.fetch_add(1, Ordering::Relaxed),
                        name: name.to_string(),
                        texture,
                        view,
                        drawn_at: None,
                        answered: 0,
                        asked: None,
                        drawn: Arc::default(),
                    },
                );
            }
            let Some(state) = self.states.get_mut(&instance) else {
                continue;
            };
            // What the pass drew of last frame's request.
            let asked = state.asked.take();
            if state.drawn.swap(false, Ordering::AcqRel) {
                if let Some((at, answered)) = asked {
                    state.drawn_at = Some(at);
                    state.answered = answered;
                }
            }
            let Some(taken) = live_textures::wanted(&mirror, name, state.producer) else {
                continue;
            };
            // Another producer may have put its own texture under the name.
            if taken {
                if let Err(error) = live_textures::publish(&mirror, name, state.texture.clone()) {
                    tracing::warn!("camera capture: {error}");
                    continue;
                }
            }
            let Some((eye, rotation, projection, near, far)) = camera_of(world, owner, size) else {
                continue;
            };
            let due = capture.due(frame, state.drawn_at, state.answered);
            if due {
                state.asked = Some((frame, capture.requests));
            }
            captures.push(CaptureRequest {
                key: state.key,
                eye,
                rotation,
                projection,
                near,
                far,
                size,
                exposure: capture.exposure(),
                output: state.view.clone(),
                due,
                drawn: Arc::clone(&state.drawn),
            });
        }
        self.states.retain(|instance, _| present.contains(instance));
        renderer.set_scene_payload(&CAMERA_CAPTURE_FRAME, Arc::new(CaptureFrame { captures }));
        self.published = true;
        self.check_pipeline(renderer, !present.is_empty());
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

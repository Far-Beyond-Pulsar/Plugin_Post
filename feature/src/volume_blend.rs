//! Pass-owned SceneDB settings resolution, including empty scenes.
use helio_core::graph::ports::{Buffer, Io, Opt, Port, PortDecl, Ports, Value};
use helio_core::{
    PassContext, PassIo, PortReads, PrepareContext, RenderPass, Result as HelioResult,
};
pub use helio_frame_api::view::SelectedRow;
use helio_pass_postprocess::{
    PostProcessSettings, AUTO_EXPOSURE_MAYBE_ACTIVE, BLOOM_MAYBE_ACTIVE, POST_BASELINE,
    POST_SETTINGS,
};
use wgpu::util::DeviceExt;

/// The resolver's shader (`cs_volume_blend`): the volume blend with the
/// post settings' struct.
pub fn shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    let source = helio_core::shader::source_text(
        "PostProcess Resolver",
        helio_core::include_wgsl!("../shaders/volume_blend.wgsl"),
    );
    helio_core::shader::module_with(
        device,
        "PostProcess Resolver",
        &helio_pass_postprocess::with_post_settings(&source),
        &[helio_lens_api::OVERRIDES_SNIPPET],
    )
}

/// The camera post-process row of the camera a view looks through, when its
/// object has one: taken before the view id match.
pub const SELECTED_CAMERA_POSTPROCESS: helio_core::PayloadContract<SelectedRow> =
    helio_core::PayloadContract::new("camera_postprocess_selected_row");

/// The blend's ports.
#[derive(Clone, Copy)]
pub struct VolumeBlendPorts {
    cameras: Port<Buffer>,
    volumes: Port<Buffer>,
    baseline: Opt<Value<PostProcessSettings>>,
    settings: Port<Buffer>,
    lens_overrides: Port<Buffer>,
    bloom: Port<Value<bool>>,
    auto_exposure: Port<Value<bool>>,
    selected: Opt<Value<SelectedRow>>,
}

impl Ports for VolumeBlendPorts {
    fn declare(io: &mut Io) -> Self {
        Self {
            cameras: io.scene(crate::CAMERA_POSTPROCESS),
            volumes: io.scene(crate::POST_PROCESS_VOLUMES),
            baseline: io.payload(POST_BASELINE),
            settings: io.publish("post_settings", POST_SETTINGS),
            lens_overrides: io.publish("lens_overrides", helio_lens_api::LENS_OVERRIDES),
            bloom: io.publish("bloom_maybe_active", BLOOM_MAYBE_ACTIVE),
            auto_exposure: io.publish("auto_exposure_maybe_active", AUTO_EXPOSURE_MAYBE_ACTIVE),
            selected: io.payload(SELECTED_CAMERA_POSTPROCESS),
        }
    }
}

pub struct PostProcessVolumeBlendPass {
    decls: Vec<PortDecl>,
    io: VolumeBlendPorts,
    pipeline: wgpu::ComputePipeline,
    bgl: wgpu::BindGroupLayout,
    defaults: wgpu::Buffer,
    /// What `defaults` holds; see [`Self::set_defaults`].
    default_settings: helio_pass_postprocess::PostProcessSettings,
    blend_output_buf: wgpu::Buffer,
    resolved: wgpu::Buffer,
    /// The volumes' blended lens overrides, published as
    /// [`helio_lens_api::LENS_OVERRIDES`].
    lens_overrides: wgpu::Buffer,
    /// The shader's `selected_camera`: the camera's own row plus one (0:
    /// none).
    selected: wgpu::Buffer,
    bind_group: Option<wgpu::BindGroup>,
    bind_group_key: Option<[wgpu::Buffer; 3]>,
    /// Published as `bloom_maybe_active`; see [`BLOOM_MAYBE_ACTIVE`].
    bloom: SettingActivity,
    /// Published as `auto_exposure_maybe_active`; see
    /// [`AUTO_EXPOSURE_MAYBE_ACTIVE`].
    auto_exposure: SettingActivity,
}

/// Whether any source the resolver blends from can turn one setting on this
/// frame: its defaults, an enabled camera row, or a weighted volume row that
/// overrides the setting. Hosts register the columns up front, so the rows
/// are read back when SceneDB reports new contents (`SceneBufferLiveness`)
/// and count as "maybe" until read.
struct SettingActivity {
    defaults: bool,
    camera: helio_core::SceneBufferLiveness,
    volume: helio_core::SceneBufferLiveness,
    maybe_active: bool,
}

impl SettingActivity {
    fn new(defaults: bool, camera_row: fn(&[u8]) -> bool, volume_row: fn(&[u8]) -> bool) -> Self {
        Self {
            defaults,
            camera: helio_core::SceneBufferLiveness::with_row_predicate(camera_row).current_only(),
            volume: helio_core::SceneBufferLiveness::with_row_predicate(volume_row).current_only(),
            maybe_active: true,
        }
    }

    fn update(
        &mut self,
        ctx: &PrepareContext,
        cameras: Option<&helio_core::BufferHandle>,
        volumes: Option<&helio_core::BufferHandle>,
    ) {
        self.camera.update(ctx.device, ctx.queue, cameras);
        self.volume.update(ctx.device, ctx.queue, volumes);
        self.maybe_active = self.defaults
            || cameras.is_some_and(|handle| self.camera.maybe_live(handle))
            || volumes.is_some_and(|handle| self.volume.maybe_live(handle));
    }
}

fn read_f32(row: &[u8], offset: usize) -> Option<f32> {
    row.get(offset..offset + 4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
}

fn read_u32(row: &[u8], offset: usize) -> Option<u32> {
    row.get(offset..offset + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

const BLOOM_ENABLED: usize = std::mem::offset_of!(
    helio_pass_postprocess::GpuPostProcessUniforms,
    bloom_enabled
);
const EXPOSURE_MODE: usize = std::mem::offset_of!(
    helio_pass_postprocess::GpuPostProcessUniforms,
    exposure_mode
);

/// An enabled camera row whose settings enable bloom. The resolver also
/// matches `view_id`; ignoring it here only errs toward "maybe".
fn camera_row_enables_bloom(row: &[u8]) -> bool {
    use crate::CameraPostProcessRow as C;
    let enabled = read_u32(row, std::mem::offset_of!(C, enabled));
    let bloom = read_u32(row, std::mem::offset_of!(C, settings) + BLOOM_ENABLED);
    match (enabled, bloom) {
        (Some(enabled), Some(bloom)) => enabled != 0 && bloom != 0,
        _ => true,
    }
}

/// A weighted volume row that overrides property 9 (`bloom_enabled`) on. A
/// volume can only select between its own value and the baseline's, so one
/// that overrides bloom off never enables it.
fn volume_row_enables_bloom(row: &[u8]) -> bool {
    use crate::GpuPostProcessVolume as V;
    const PROPERTY: usize = 9;
    let weight = read_f32(row, std::mem::offset_of!(V, blend_weight));
    let mask = read_u32(
        row,
        std::mem::offset_of!(V, override_mask) + PROPERTY / 32 * 4,
    );
    let bloom = read_u32(row, std::mem::offset_of!(V, settings) + BLOOM_ENABLED);
    match (weight, mask, bloom) {
        (Some(weight), Some(mask), Some(bloom)) => {
            !(weight <= 0.0) && mask & (1 << (PROPERTY % 32)) != 0 && bloom != 0
        }
        _ => true,
    }
}

/// An enabled camera row whose exposure mode is not manual (0). The resolver
/// also matches `view_id`; ignoring it here only errs toward "maybe".
fn camera_row_enables_auto_exposure(row: &[u8]) -> bool {
    use crate::CameraPostProcessRow as C;
    let enabled = read_u32(row, std::mem::offset_of!(C, enabled));
    let mode = read_u32(row, std::mem::offset_of!(C, settings) + EXPOSURE_MODE);
    match (enabled, mode) {
        (Some(enabled), Some(mode)) => enabled != 0 && mode != 0,
        _ => true,
    }
}

/// A weighted volume row that overrides property 0 (`exposure_mode`) with a
/// mode other than manual. Like bloom, a volume only selects between its own
/// mode and the baseline's.
fn volume_row_enables_auto_exposure(row: &[u8]) -> bool {
    use crate::GpuPostProcessVolume as V;
    const PROPERTY: usize = 0;
    let weight = read_f32(row, std::mem::offset_of!(V, blend_weight));
    let mask = read_u32(
        row,
        std::mem::offset_of!(V, override_mask) + PROPERTY / 32 * 4,
    );
    let mode = read_u32(row, std::mem::offset_of!(V, settings) + EXPOSURE_MODE);
    match (weight, mask, mode) {
        (Some(weight), Some(mask), Some(mode)) => {
            !(weight <= 0.0) && mask & (1 << (PROPERTY % 32)) != 0 && mode != 0
        }
        _ => true,
    }
}

impl PostProcessVolumeBlendPass {
    pub fn new(device: &wgpu::Device) -> Self {
        Self::with_defaults(
            device,
            &helio_pass_postprocess::PostProcessSettings::default(),
        )
    }
    pub fn with_defaults(
        device: &wgpu::Device,
        settings: &helio_pass_postprocess::PostProcessSettings,
    ) -> Self {
        let shader = shader(device);
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("PostProcess Resolver BGL"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform),
                entry(1, wgpu::BufferBindingType::Storage { read_only: true }),
                entry(15, wgpu::BufferBindingType::Storage { read_only: true }),
                entry(16, wgpu::BufferBindingType::Storage { read_only: false }),
                entry(17, wgpu::BufferBindingType::Storage { read_only: false }),
                entry(20, wgpu::BufferBindingType::Storage { read_only: true }),
                entry(21, wgpu::BufferBindingType::Uniform),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("PostProcess Resolver PL"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = helio_core::shader::create_compute_pipeline(
            &device,
            wgpu::ComputePipelineDescriptor {
                label: Some("PostProcess Resolver"),
                layout: Some(&layout),
                module: &shader,
                entry_point: Some("cs_volume_blend"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let defaults = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("PostProcess Defaults"),
            contents: bytemuck::bytes_of(&settings.to_gpu()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let size = std::mem::size_of::<helio_pass_postprocess::GpuPostProcessUniforms>() as u64;
        let (decls, io) = VolumeBlendPorts::declared(Vec::new());
        Self {
            decls,
            io,
            pipeline,
            bgl,
            defaults,
            default_settings: settings.clone(),
            blend_output_buf: buffer(
                "PostProcess Resolve Storage",
                size,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            ),
            resolved: buffer(
                "PostProcess Resolved Uniforms",
                size,
                wgpu::BufferUsages::UNIFORM
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
            ),
            lens_overrides: buffer(
                "PostProcess Lens Overrides",
                std::mem::size_of::<helio_lens_api::GpuLensOverrides>() as u64,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            ),
            selected: buffer(
                "PostProcess Selected Camera",
                16,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            ),
            bind_group: None,
            bind_group_key: None,
            bloom: SettingActivity::new(
                settings.to_gpu().bloom_enabled != 0,
                camera_row_enables_bloom,
                volume_row_enables_bloom,
            ),
            auto_exposure: SettingActivity::new(
                settings.to_gpu().exposure_mode != 0,
                camera_row_enables_auto_exposure,
                volume_row_enables_auto_exposure,
            ),
        }
    }
    /// Replace the baseline every view starts from before its camera row and
    /// the volumes apply: a renderer setting (an editor viewport's toggles,
    /// a project's graphics settings), not scene data.
    pub fn set_defaults(
        &mut self,
        queue: &wgpu::Queue,
        settings: &helio_pass_postprocess::PostProcessSettings,
    ) {
        let gpu = settings.to_gpu();
        queue.write_buffer(&self.defaults, 0, bytemuck::bytes_of(&gpu));
        self.bloom.defaults = gpu.bloom_enabled != 0;
        self.auto_exposure.defaults = gpu.exposure_mode != 0;
        self.default_settings = settings.clone();
    }

    /// The baseline [`Self::set_defaults`] last set (or the constructor's).
    pub fn defaults(&self) -> &helio_pass_postprocess::PostProcessSettings {
        &self.default_settings
    }

    /// GPU-derived settings, valid after the resolver dispatch and copy.
    pub fn resolved_uniforms(&self) -> &wgpu::Buffer {
        &self.resolved
    }
}
impl RenderPass for PostProcessVolumeBlendPass {
    fn ports(&self) -> &[PortDecl] {
        &self.decls
    }

    fn name(&self) -> &'static str {
        "PostProcessVolumeBlendPass"
    }
    fn prepare(&mut self, ctx: &PrepareContext) -> HelioResult<()> {
        // The host's baseline, when it publishes one, is what the volumes
        // and camera rows blend over.
        if let Some(baseline) = ctx.try_value(self.io.baseline) {
            let gpu = baseline.to_gpu();
            if bytemuck::bytes_of(&gpu) != bytemuck::bytes_of(&self.default_settings.to_gpu()) {
                self.set_defaults(ctx.queue, &baseline);
            }
        }
        let view_id = ctx.camera_data.jitter_frame[3].to_bits();
        let selected = ctx
            .try_value(self.io.selected)
            .filter(|selected| selected.view_id == view_id)
            .map_or(0, |selected| selected.row.wrapping_add(1));
        ctx.queue.write_buffer(
            &self.selected,
            0,
            bytemuck::cast_slice(&[selected, 0, 0, 0]),
        );
        let cameras = ctx.rows(self.io.cameras);
        let volumes = ctx.rows(self.io.volumes);
        self.bloom.update(ctx, cameras.as_ref(), volumes.as_ref());
        self.auto_exposure
            .update(ctx, cameras.as_ref(), volumes.as_ref());
        Ok(())
    }
    fn execute(&mut self, ctx: &mut PassContext) -> HelioResult<()> {
        let volumes = ctx.buffer(self.io.volumes);
        let cameras = ctx.buffer(self.io.cameras);
        let key = [ctx.camera.clone(), volumes.clone(), cameras.clone()];
        if self.bind_group_key.as_ref() != Some(&key) {
            self.bind_group = Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("PostProcess Resolver BG"),
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.defaults.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: ctx.camera.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 15,
                        resource: volumes.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 16,
                        resource: self.blend_output_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 17,
                        resource: self.lens_overrides.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 20,
                        resource: cameras.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 21,
                        resource: self.selected.as_entire_binding(),
                    },
                ],
            }));
            self.bind_group_key = Some(key);
        }
        let mut cmds = ctx.graphics_cmds();
        {
            let mut pass = cmds.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("PostProcess Resolve"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, self.bind_group.as_ref().unwrap(), &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        cmds.copy_buffer_to_buffer(
            &self.blend_output_buf,
            0,
            &self.resolved,
            0,
            std::mem::size_of::<helio_pass_postprocess::GpuPostProcessUniforms>() as u64,
        );
        Ok(())
    }
    fn publish(&self, ports: &mut PassIo<'_>) {
        ports.publish_buffer(self.io.settings, &self.resolved);
        ports.publish_buffer(self.io.lens_overrides, &self.lens_overrides);
        ports.publish(self.io.bloom, self.bloom.maybe_active);
        ports.publish(self.io.auto_exposure, self.auto_exposure.maybe_active);
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;
    use crate::CameraPostProcessRow;
    use crate::GpuPostProcessVolume;
    use helio_pass_postprocess::PostProcessSettings;
    use wgpu::util::DeviceExt as _;

    #[test]
    fn bloom_camera_rows() {
        let row = |bloom, enabled| {
            let mut settings = PostProcessSettings::default();
            settings.bloom_enabled = bloom;
            let mut row = CameraPostProcessRow::new(0, &settings);
            row.enabled = enabled;
            row
        };
        assert!(camera_row_enables_bloom(bytemuck::bytes_of(&row(true, 1))));
        assert!(!camera_row_enables_bloom(bytemuck::bytes_of(&row(
            false, 1
        ))));
        assert!(
            !camera_row_enables_bloom(bytemuck::bytes_of(&row(true, 0))),
            "disabled rows are not blended"
        );
        assert!(
            !camera_row_enables_bloom(&[0u8; std::mem::size_of::<CameraPostProcessRow>()]),
            "empty row"
        );
        assert!(
            camera_row_enables_bloom(&[0u8; 8]),
            "a short row errs toward maybe"
        );
    }

    #[test]
    fn bloom_volume_rows() {
        let row = |bloom, weight, overrides| {
            let mut settings = PostProcessSettings::default();
            settings.bloom_enabled = bloom;
            let mut volume: GpuPostProcessVolume = bytemuck::Zeroable::zeroed();
            volume.settings = settings.to_gpu();
            volume.blend_weight = weight;
            if overrides {
                volume.override_mask[0] |= 1 << 9;
            }
            volume
        };
        assert!(volume_row_enables_bloom(bytemuck::bytes_of(&row(
            true, 1.0, true
        ))));
        assert!(
            !volume_row_enables_bloom(bytemuck::bytes_of(&row(true, 1.0, false))),
            "does not override bloom"
        );
        assert!(
            !volume_row_enables_bloom(bytemuck::bytes_of(&row(true, 0.0, true))),
            "zero weight is inactive"
        );
        assert!(
            !volume_row_enables_bloom(bytemuck::bytes_of(&row(false, 1.0, true))),
            "overrides bloom off"
        );
        assert!(
            !volume_row_enables_bloom(&[0u8; std::mem::size_of::<GpuPostProcessVolume>()]),
            "empty row"
        );
    }

    #[test]
    fn auto_exposure_rows() {
        let camera = |auto, enabled| {
            let mut settings = PostProcessSettings::default();
            if auto {
                settings.exposure_mode = helio_pass_postprocess::ExposureMode::Auto;
            }
            let mut row = CameraPostProcessRow::new(0, &settings);
            row.enabled = enabled;
            row
        };
        assert!(camera_row_enables_auto_exposure(bytemuck::bytes_of(
            &camera(true, 1)
        )));
        assert!(!camera_row_enables_auto_exposure(bytemuck::bytes_of(
            &camera(false, 1)
        )));
        assert!(!camera_row_enables_auto_exposure(bytemuck::bytes_of(
            &camera(true, 0)
        )));
        assert!(
            camera_row_enables_auto_exposure(&[0u8; 8]),
            "a short row errs toward maybe"
        );

        let volume = |auto, weight, overrides| {
            let mut settings = PostProcessSettings::default();
            if auto {
                settings.exposure_mode = helio_pass_postprocess::ExposureMode::Auto;
            }
            let mut volume: GpuPostProcessVolume = bytemuck::Zeroable::zeroed();
            volume.settings = settings.to_gpu();
            volume.blend_weight = weight;
            if overrides {
                volume.override_mask[0] |= 1;
            }
            volume
        };
        assert!(volume_row_enables_auto_exposure(bytemuck::bytes_of(
            &volume(true, 1.0, true)
        )));
        assert!(!volume_row_enables_auto_exposure(bytemuck::bytes_of(
            &volume(true, 1.0, false)
        )));
        assert!(!volume_row_enables_auto_exposure(bytemuck::bytes_of(
            &volume(true, 0.0, true)
        )));
        assert!(!volume_row_enables_auto_exposure(bytemuck::bytes_of(
            &volume(false, 1.0, true)
        )));
        assert_eq!(
            PostProcessSettings::default().to_gpu().exposure_mode,
            0,
            "manual by default"
        );
    }

    /// The baseline is the row the host selected for the view's camera, else
    /// the first enabled row of the view; a disabled selection is no
    /// selection. No row says what the display shows: that is the host's.
    #[test]
    fn the_selected_camera_row_is_the_baseline_over_the_views() {
        let instance = wgpu::Instance::new(helio_core::wgpu_instance_descriptor().with_env());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("GPU adapter required");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut pass = PostProcessVolumeBlendPass::new(&device);
        let host = PostProcessSettings {
            display_headroom: 4.0,
            ..Default::default()
        };
        pass.set_defaults(&queue, &host);
        let row = |view_id, vignette: f32, enabled| {
            let settings = PostProcessSettings {
                vignette_intensity: vignette,
                ..Default::default()
            };
            let mut row = CameraPostProcessRow::new(view_id, &settings);
            row.enabled = enabled;
            row
        };
        // Row 0 names the view; rows 1 and 2 name another.
        let rows = [row(0, 0.25, 1), row(5, 0.75, 1), row(5, 0.5, 0)];
        let buffer = |contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let cameras = buffer(&[0u8; 2 * std::mem::size_of::<helio_core::GpuCameraUniforms>()]);
        let volumes = buffer(&[0u8; std::mem::size_of::<GpuPostProcessVolume>()]);
        let camera_rows = buffer(bytemuck::cast_slice(&rows));
        let resources = [
            (0, &pass.defaults),
            (1, &cameras),
            (15, &volumes),
            (16, &pass.blend_output_buf),
            (17, &pass.lens_overrides),
            (20, &camera_rows),
            (21, &pass.selected),
        ];
        let entries = resources.map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pass.bgl,
            entries: &entries,
        });
        let size = std::mem::size_of::<helio_pass_postprocess::GpuPostProcessUniforms>() as u64;
        let vignette = |selected: u32| {
            queue.write_buffer(
                &pass.selected,
                0,
                bytemuck::cast_slice(&[selected, 0, 0, 0]),
            );
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut compute = encoder.begin_compute_pass(&Default::default());
                compute.set_pipeline(&pass.pipeline);
                compute.set_bind_group(0, &group, &[]);
                compute.dispatch_workgroups(1, 1, 1);
            }
            encoder.copy_buffer_to_buffer(&pass.blend_output_buf, 0, &readback, 0, size);
            queue.submit([encoder.finish()]);
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, |r| r.unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let bytes = readback.slice(..).get_mapped_range().unwrap().to_vec();
            let settings: helio_pass_postprocess::GpuPostProcessUniforms =
                bytemuck::pod_read_unaligned(&bytes);
            assert_eq!(settings.display_headroom, 4.0);
            settings.vignette_intensity
        };
        assert_eq!(vignette(0), 0.25, "no selection: the view's row");
        assert_eq!(vignette(2), 0.75, "the selected camera's row");
        assert_eq!(vignette(3), 0.25, "a disabled selection");
    }

    #[test]
    fn default_settings_leave_bloom_off() {
        assert_eq!(PostProcessSettings::default().to_gpu().bloom_enabled, 0);
    }
}

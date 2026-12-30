//! The GPU half of the post settings: their source rows, the join that places them and the blend.

use super::*;

use pulsar_scenedb::gpu::{GpuMirrorHandle, SceneGpuStore};
use pulsar_scenedb_derive::SceneStore;

/// Where the volumes' source rows live.
pub const POST_PROCESS_VOLUME_SOURCES_BUFFER: &str = "post_process_volume_sources";

/// Where the camera baselines' source rows live.
pub const CAMERA_POST_PROCESS_SOURCES_BUFFER: &str = "camera_postprocess_sources";

/// A post-process volume: its local size, then the pass row after its
/// bounds: priority, blend radius, blend weight, unbound flag (`params`, as
/// bits), override mask and settings.
#[derive(SceneStore, bytemuck::Pod, bytemuck::Zeroable, Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[gpu(layout = packed, buffer = "post_process_volume_sources")]
pub struct PostProcessVolumeSourceRow {
    #[gpu]
    pub size: [f32; 4],
    #[gpu]
    pub params: [u32; 4],
    #[gpu]
    pub mask: [u32; 4],
    /// The settings' 104 words (`helio_pass_postprocess::GpuPostProcessUniforms`'s
    /// bytes) in the array shape reflection registers: thirteen of eight.
    #[gpu]
    pub settings_0: [u32; 8],
    #[gpu]
    pub settings_1: [u32; 8],
    #[gpu]
    pub settings_2: [u32; 8],
    #[gpu]
    pub settings_3: [u32; 8],
    #[gpu]
    pub settings_4: [u32; 8],
    #[gpu]
    pub settings_5: [u32; 8],
    #[gpu]
    pub settings_6: [u32; 8],
    #[gpu]
    pub settings_7: [u32; 8],
    #[gpu]
    pub settings_8: [u32; 8],
    #[gpu]
    pub settings_9: [u32; 8],
    #[gpu]
    pub settings_10: [u32; 8],
    #[gpu]
    pub settings_11: [u32; 8],
    #[gpu]
    pub settings_12: [u32; 8],
    /// The volume's lens overrides (`helio_lens_api::GpuLensVolumeOverrides`).
    #[gpu]
    pub lens: [u32; 4],
}

/// A camera's post-process baseline (`CameraPostProcessRow`, bit for bit:
/// view id and enabled flag in `header`; `enabled` 0 when the authored
/// component is disabled).
#[derive(SceneStore, bytemuck::Pod, bytemuck::Zeroable, Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[gpu(layout = packed, buffer = "camera_postprocess_sources")]
pub struct CameraPostProcessSourceRow {
    #[gpu]
    pub header: [u32; 4],
    /// The settings' 104 words (`helio_pass_postprocess::GpuPostProcessUniforms`'s
    /// bytes) in the array shape reflection registers: thirteen of eight.
    #[gpu]
    pub settings_0: [u32; 8],
    #[gpu]
    pub settings_1: [u32; 8],
    #[gpu]
    pub settings_2: [u32; 8],
    #[gpu]
    pub settings_3: [u32; 8],
    #[gpu]
    pub settings_4: [u32; 8],
    #[gpu]
    pub settings_5: [u32; 8],
    #[gpu]
    pub settings_6: [u32; 8],
    #[gpu]
    pub settings_7: [u32; 8],
    #[gpu]
    pub settings_8: [u32; 8],
    #[gpu]
    pub settings_9: [u32; 8],
    #[gpu]
    pub settings_10: [u32; 8],
    #[gpu]
    pub settings_11: [u32; 8],
    #[gpu]
    pub settings_12: [u32; 8],
}

/// `bytes`, which must be exactly a `T`, as a `T`.
fn read<T: bytemuck::Pod>(bytes: &[u8]) -> T {
    bytemuck::pod_read_unaligned(bytes)
}

/// The number of the colour table `settings` name, 0 while it is not loaded.
fn table_of(settings: &PostProcessSettingsProps) -> u32 {
    settings
        .color_lut_table
        .table_for(&settings.color_lut)
        .map_or(0, crate::tables::table_number)
}

impl PostProcessVolumeSourceRow {
    pub fn of(volume: &PostProcessVolumeComponent) -> Self {
        let size = [volume.size[0], volume.size[1], volume.size[2], 0.0];
        let mut row: Self = bytemuck::Zeroable::zeroed();
        if volume.enabled {
            let mut descriptor = volume.local_descriptor();
            descriptor.settings.lut_table = table_of(&volume.settings);
            // A volume with no table leaves the one beneath it in place.
            if descriptor.settings.lut_table == 0 {
                helio_pass_postprocess::PostProcessProperty::set(
                    &mut descriptor.override_mask,
                    helio_pass_postprocess::PostProcessProperty::LUT_TABLE,
                    false,
                );
            }
            let pass = helio_pass_post_volumes::PostProcessVolumeRow::from(descriptor.to_gpu());
            // The pass row after its two bound vec4s.
            let after_bounds = &bytemuck::bytes_of(&pass)[32..];
            row = read(&[bytemuck::bytes_of(&size), after_bounds].concat());
        }
        row.size = size;
        row
    }
}

pub use helio_pass_post_volumes::{SELECTED_CAMERA_POSTPROCESS, SelectedRow};

/// The `camera_postprocess` row of the enabled post-process baseline on
/// `object` (a view's camera), which the volume blend takes before its
/// `view_id` match; `None` where the object has none.
pub fn camera_post_process_selected_row(
    world: &pulsar_scenedb::World,
    object: pulsar_scenedb::Entity,
) -> Option<u32> {
    pulsar_scene_model::attachments::enabled_components_of::<CameraPostProcessComponent>(
        world, object,
    )
    .into_iter()
    .filter(|(_, camera)| camera.enabled)
    .map(|(instance, _)| instance.index())
    .min()
}

impl CameraPostProcessSourceRow {
    pub fn of(camera: &CameraPostProcessComponent) -> Self {
        let mut settings = camera.settings.to_settings();
        settings.lut_table = table_of(&camera.settings);
        let mut row = helio_pass_post_volumes::CameraPostProcessRow::new(camera.view_id, &settings);
        row.enabled = u32::from(camera.enabled);
        read(bytemuck::bytes_of(&row))
    }
}

macro_rules! derived_row {
    ($authored:ty, $row:ty, $dispatch:ident, $clear:ident) => {
        fn $dispatch(mirror: &GpuMirrorHandle, row: u32, data: *const (), is_new_insert: bool) {
            // SAFETY: SceneDB reaches this only through the authored
            // component's own `ComponentId`, with a pointer to a live value.
            let authored = unsafe { &*(data as *const $authored) };
            pulsar_scenedb::gpu::write_derived_row(
                mirror,
                row,
                &<$row>::of(authored),
                is_new_insert,
            );
        }

        fn $clear(mirror: &GpuMirrorHandle, row: u32) {
            pulsar_scenedb::gpu::clear_derived_row::<$row>(mirror, row);
        }

        pulsar_scenedb::pulsar_reflection::inventory::submit! {
            pulsar_scenedb::gpu::GpuMirrorRegistration {
                component_id: pulsar_scenedb::component_id::<$authored>,
                dispatch: $dispatch,
            }
        }

        pulsar_scenedb::pulsar_reflection::inventory::submit! {
            pulsar_scenedb::gpu::GpuClearRegistration {
                component_id: pulsar_scenedb::component_id::<$authored>,
                clear: $clear,
            }
        }
    };
}

derived_row!(
    PostProcessVolumeComponent,
    PostProcessVolumeSourceRow,
    volume_dispatch,
    volume_clear
);

derived_row!(
    CameraPostProcessComponent,
    CameraPostProcessSourceRow,
    camera_dispatch,
    camera_clear
);

/// Registers the source rows' SceneDB columns the row join reads.
pub fn register_columns(store: &mut SceneGpuStore, device: &std::sync::Arc<wgpu::Device>) {
    PostProcessVolumeSourceRow::register_gpu_columns_growable(store, 16, device);
    CameraPostProcessSourceRow::register_gpu_columns_growable(store, 4, device);
}

/// The plugin's row join over the engine's rows (`scene_rows`).
pub fn derivation(
    device: &wgpu::Device,
    keys: helio_scene_join::RowJoinKeys,
) -> Box<dyn helio_scene_join::SceneDerivation> {
    Box::new(helio_pass_post_volumes::scene_rows::scene_rows(
        device,
        keys,
        helio_pass_post_volumes::PostRowSources {
            post_process_volumes: helio_scene_join::BufferKey::of(
                POST_PROCESS_VOLUME_SOURCES_BUFFER,
            ),
            camera_post_process: helio_scene_join::BufferKey::of(
                CAMERA_POST_PROCESS_SOURCES_BUFFER,
            ),
        },
    ))
}

/// The volumes' feature: the blend that resolves the frame's post settings.
pub fn render_features() -> helio_feature_api::FeatureSet {
    helio_feature_api::FeatureSet::new().with(helio_pass_post_volumes::PostVolumesFeature)
}

// The join reads rows of these sizes.
const _: () = assert!(
    size_of::<PostProcessVolumeSourceRow>() as u64
        == helio_pass_post_volumes::scene_rows::POST_PROCESS_VOLUME_SOURCE_ROW_BYTES
);
const _: () = assert!(
    size_of::<CameraPostProcessSourceRow>() as u64
        == helio_pass_post_volumes::scene_rows::CAMERA_POST_PROCESS_SOURCE_ROW_BYTES
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_have_the_documented_word_counts() {
        assert_eq!(std::mem::size_of::<PostProcessVolumeSourceRow>(), 120 * 4);
        assert_eq!(std::mem::size_of::<CameraPostProcessSourceRow>(), 108 * 4);
        assert_eq!(
            std::mem::size_of::<helio_pass_post_volumes::PostProcessVolumeRow>(),
            124 * 4
        );
        assert_eq!(
            std::mem::size_of::<helio_pass_post_volumes::CameraPostProcessRow>(),
            108 * 4
        );
        assert_eq!(
            std::mem::size_of::<PostProcessVolumeSourceRow>() as u64,
            helio_pass_post_volumes::scene_rows::POST_PROCESS_VOLUME_SOURCE_ROW_BYTES
        );
        assert_eq!(
            std::mem::size_of::<CameraPostProcessSourceRow>() as u64,
            helio_pass_post_volumes::scene_rows::CAMERA_POST_PROCESS_SOURCE_ROW_BYTES
        );
    }

    #[test]
    fn disabled_components_derive_inert_rows() {
        let mut camera = CameraPostProcessComponent::default();
        camera.view_id = 7;
        let row = CameraPostProcessSourceRow::of(&camera);
        assert_eq!((row.header[0], row.header[1]), (7, 1));
        camera.enabled = false;
        assert_eq!(CameraPostProcessSourceRow::of(&camera).header[1], 0);

        let mut volume = PostProcessVolumeComponent::default();
        volume.enabled = false;
        let row = PostProcessVolumeSourceRow::of(&volume);
        assert!(bytemuck::bytes_of(&row)[16..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn a_post_process_volume_row_is_the_pass_row_after_its_bounds() {
        let volume = PostProcessVolumeComponent::default();
        let row = PostProcessVolumeSourceRow::of(&volume);
        // With no table loaded, the volume does not override the one beneath.
        let mut descriptor = volume.local_descriptor();
        helio_pass_postprocess::PostProcessProperty::set(
            &mut descriptor.override_mask,
            helio_pass_postprocess::PostProcessProperty::LUT_TABLE,
            false,
        );
        let pass = helio_pass_post_volumes::PostProcessVolumeRow::from(descriptor.to_gpu());
        assert_eq!(
            &bytemuck::bytes_of(&row)[16..],
            &bytemuck::bytes_of(&pass)[32..]
        );
        assert_eq!(row.size[..3], volume.size);
    }
}

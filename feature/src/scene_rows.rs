//! Post-process volumes' scene rows: the volume and camera post-process
//! components' rows placed into the rows the volume blend reads (a row
//! join, see `helio_scene_join::RowJoin`). A volume's bounds are its
//! owner-oriented box's world AABB; a camera's baseline is not placed.
use helio_scene_join::{placement::*, BufferKey, RowJoin, RowJoinKeys, RowTable};

/// Bytes of the pass rows. The blend's shader takes them by their size, so
/// the join writes rows of the types' own.
const VOLUME_ROW: usize = size_of::<crate::PostProcessVolumeRow>();
const CAMERA_ROW: usize = size_of::<crate::CameraPostProcessRow>();

/// `PostProcessVolumeSourceRow`: local size vec4, then the pass row after
/// its two bound vec4s.
pub const POST_PROCESS_VOLUME_SOURCE_ROW_BYTES: u64 = (VOLUME_ROW - 32 + 16) as u64;
/// `CameraPostProcessSourceRow`: the `CameraPostProcessRow` pass row.
pub const CAMERA_POST_PROCESS_SOURCE_ROW_BYTES: u64 = CAMERA_ROW as u64;

pub const POST_PROCESS_VOLUMES_KEY: BufferKey = BufferKey::of("post_process_volumes");
pub const CAMERA_POST_PROCESS_KEY: BufferKey = BufferKey::of("camera_postprocess");

/// Where the post-process components' source rows live.
#[derive(Clone, Copy, Debug)]
pub struct PostRowSources {
    pub post_process_volumes: BufferKey,
    pub camera_post_process: BufferKey,
}

/// Post-process volumes' row join.
pub fn scene_rows(device: &wgpu::Device, keys: RowJoinKeys, sources: PostRowSources) -> RowJoin {
    RowJoin::new(
        device,
        "PostProcessRows",
        keys,
        vec![
            RowTable::new(
                "Post Rows Volumes",
                POST_PROCESS_VOLUMES_KEY,
                sources.post_process_volumes,
                POST_PROCESS_VOLUME_SOURCE_ROW_BYTES,
                (VOLUME_ROW / 4) as u32,
                OWNER_AABB | GATE_HIDDEN,
            ),
            RowTable::new(
                "Post Rows Camera",
                CAMERA_POST_PROCESS_KEY,
                sources.camera_post_process,
                CAMERA_POST_PROCESS_SOURCE_ROW_BYTES,
                (CAMERA_ROW / 4) as u32,
                0,
            ),
        ],
    )
}

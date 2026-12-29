//! Post-process volumes: the camera's post-process baseline and the volumes
//! around it (SceneDB rows), blended on the GPU into the frame's post
//! settings (`helio_pass_postprocess::POST_SETTINGS`), which the tone map
//! reads. Without this feature the tone map uses its defaults.
//!
//! The crate also holds the camera captures ([`capture`]): a second camera's
//! picture in a texture.

pub mod capture;
mod components;
pub mod feature;
#[cfg(feature = "host-rows")]
pub mod host_rows;
pub mod scene_rows;
pub use scene_rows::PostRowSources;
pub mod volume;
mod volume_blend;

pub use capture::{
    capture_camera, CameraCapturePass, CaptureFrame, CapturePorts, CaptureRequest,
    CAMERA_CAPTURE_FRAME, CAPTURE_NODE, CAPTURE_OUTPUT_FORMAT, CAPTURE_PASS_NAME,
};
pub use components::{
    CameraPostProcessRow, PostProcessVolumeRow, CAMERA_POSTPROCESS, POST_PROCESS_VOLUMES,
};
pub use feature::PostVolumesFeature;
pub use volume::{
    volume_weight, GpuPostProcessVolume, PostProcessBlender, PostProcessVolumeDescriptor,
    MAX_PP_VOLUMES,
};
pub use volume_blend::{
    shader as volume_blend_shader, PostProcessVolumeBlendPass, SelectedRow, VolumeBlendPorts,
    SELECTED_CAMERA_POSTPROCESS,
};

#[cfg(test)]
mod abi_tests;

//! Post-process volumes (`pulsar.post`): the component crate of the plugin
//! that owns authored post-process settings.
//!
//! - The components: [`PostProcessVolumeComponent`] (settings that blend in
//!   inside a box, or everywhere when unbound) and
//!   [`CameraPostProcessComponent`] (one render view's baseline), with the
//!   settings they share ([`PostProcessSettingsProps`]).
//! - Their rows ([`PostProcessVolumeSourceRow`],
//!   [`CameraPostProcessSourceRow`]): the pass rows SceneDB derives from the
//!   authored values; the plugin's row join places a volume at its owner
//!   (`helio_pass_post_volumes::scene_rows`).
//! - [`CameraCaptureComponent`]: a camera that draws into a texture widgets
//!   and materials show, and the renderer part that drives it
//!   ([`capture_host`]).
//! - The plugin's Helio feature ([`render_features`]:
//!   `helio_pass_post_volumes::PostVolumesFeature`, the blend that
//!   publishes the frame's post settings) and its scene rows
//!   ([`register_columns`], [`derivation`]).
//!
//! This crate registers nothing itself: the plugin's root crate
//! (`post_plugin`) submits the component classes, the scene rows and the
//! feature, in one place.

#[cfg(feature = "gpu")]
mod rows;
#[cfg(feature = "gpu")]
pub use rows::*;

pub mod camera;
pub mod capture;
#[cfg(feature = "gpu")]
pub mod capture_host;
pub mod color_lut;
pub mod lens_overrides;
pub mod records;
#[cfg(feature = "gpu")]
pub mod tables;
pub mod volume;

pub use camera::*;
pub use capture::*;
pub use color_lut::*;
pub use lens_overrides::*;
pub use volume::*;

//! What the post plugin registers for a game that draws (and the editor). A
//! dedicated server is built without it.

use engine_backend::scene::SceneRowsRegistration;
use engine_backend::subsystems::render::RenderFeatureRegistration;
use engine_backend::subsystems::render::helio_renderer::RenderHostPartRegistration;
use post_component::capture_host::CameraCaptureHostPart;

pub(crate) fn build(p: &mut pulsar_plugins::PluginBuilder) {
    // The volumes' and camera baselines' source rows and the row join that
    // places a volume at its owner.
    p.add(SceneRowsRegistration {
        origin: p.origin(),
        name: "post.rows",
        register_columns: post_component::register_columns,
        derivation: Some(post_component::derivation),
    });

    // The blend that resolves the frame's post settings; it reads no project
    // settings through the renderer config.
    p.add(RenderFeatureRegistration {
        origin: p.origin(),
        features: post_component::render_features,
        configure: |config| config,
    });

    // Camera captures: publishes each renderer's captures and owns the
    // textures they draw into.
    p.add(RenderHostPartRegistration {
        origin: p.origin(),
        name: "post.camera_captures",
        new: || Box::new(CameraCaptureHostPart::default()),
    });
}

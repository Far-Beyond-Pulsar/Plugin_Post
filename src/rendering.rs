//! What the post plugin registers for a game that draws (and the editor). A
//! dedicated server is built without it.

use engine_backend::scene::SceneRowsRegistration;
use engine_backend::subsystems::render::helio_renderer::RenderHostPartRegistration;
use engine_backend::subsystems::render::{RenderFeatureRegistration, ViewSelectionRegistration};
use post_component::capture_host::CameraCaptureHostPart;
use post_component::tables::GradingTablesHostPart;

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

    // The blend takes the baseline on the view's camera before any other.
    p.add(ViewSelectionRegistration {
        origin: p.origin(),
        name: "post.camera_selection",
        publish: |world, view, payloads| {
            let row = view
                .object
                .and_then(|object| post_component::camera_post_process_selected_row(world, object));
            if let Some(row) = row {
                payloads.insert(
                    &post_component::SELECTED_CAMERA_POSTPROCESS,
                    std::sync::Arc::new(post_component::SelectedRow {
                        view_id: view.view_id,
                        row,
                    }),
                );
            }
        },
    });

    // The loaded colour tables, under the numbers the settings name them by.
    p.add(RenderHostPartRegistration {
        origin: p.origin(),
        name: "post.colour_tables",
        new: || Box::new(GradingTablesHostPart::default()),
    });

    // Camera captures: publishes each renderer's captures and owns the
    // textures they draw into.
    p.add(RenderHostPartRegistration {
        origin: p.origin(),
        name: "post.camera_captures",
        new: || Box::new(CameraCaptureHostPart::default()),
    });
}

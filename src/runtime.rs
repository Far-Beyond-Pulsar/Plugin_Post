//! What the post-process plugin registers for a game (and the editor):
//! every runtime contribution, grouped by the engine seam it plugs into.

use engine_backend::scene::{ClassSpec, ComponentsBuilder};
use helio_component::asset_component::{AssetLoaderRegistration, AssetReloadRegistration};
use post_component::{
    CameraCaptureComponent, CameraPostProcessComponent, PostProcessVolumeComponent,
};
use ui_types_common::AssetKind;

/// Everything the post-process plugin registers for a game.
pub(crate) fn build(p: &mut pulsar_plugins::PluginBuilder) {
    // ── Component classes ───────────────────────────────────────────────────

    p.components()
        .class::<PostProcessVolumeComponent>(ClassSpec::default())
        .class::<CameraPostProcessComponent>(ClassSpec::default())
        .class::<CameraCaptureComponent>(ClassSpec::default());

    // ── Level records ───────────────────────────────────────────────────────

    // The lens left the post settings: a camera baseline's flare moves to the
    // camera's lens, a volume's flare and its override switch are dropped (a
    // volume overrides only the lens's artistic parameters now).
    p.add(pulsar_class::records::RecordMigrationRegistration {
        origin: p.origin(),
        name: "post.lens_flare_to_lens",
        description: post_component::records::LENS_FLARE_MOVED,
        entries: Some(post_component::records::move_lens_flare),
        from_props: None,
        stale_props: &[],
        retired_fields: &[],
    });

    // ── Colour tables ───────────────────────────────────────────────────────
    // A table file (`color_lut`) loads on a SceneDB worker; the bindings hand
    // it to the components.

    post_component::register_color_lut_bindings();
    p.add(AssetLoaderRegistration {
        origin: p.origin(),
        kind: post_component::COLOR_LUT_ASSET_KIND,
        load: post_component::color_lut::load,
        size: Some(post_component::color_lut::payload_size),
        compose: None,
    });
    // A saved table reloads in every scene using it. A strip image changes as
    // a texture does.
    p.add(engine_fs::watchers::AssetChangeKind {
        origin: p.origin(),
        id: "post.colour_table_files",
        kind_of: |path| {
            post_component::color_lut::is_table_file(path)
                .then(|| AssetKind::Custom(post_component::COLOR_LUT_ASSET_KIND.into()))
        },
    });
    for (name, kind) in [
        (
            "post.colour_tables.reload",
            AssetKind::Custom(post_component::COLOR_LUT_ASSET_KIND.into()),
        ),
        ("post.colour_table_strips.reload", AssetKind::Texture),
    ] {
        p.add(AssetReloadRegistration {
            origin: p.origin(),
            name,
            kind,
            sources_for_file: post_component::color_lut::sources_for_file,
        });
    }

    #[cfg(feature = "gpu")]
    crate::rendering::build(p);
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "gpu")]
    #[test]
    fn registers_its_feature() {
        let features =
            engine_backend::subsystems::render::helio_renderer::render_features::plugin_features();
        assert!(
            features.ids().contains(&"helio.post_volumes"),
            "features: {:?}",
            features.ids()
        );
    }

    /// Every registration of the plugin names this root, so it resolves to
    /// the plugin's id.
    #[test]
    fn every_registration_resolves_to_the_plugin() {
        let ours: Vec<_> = pulsar_plugins::contributions()
            .into_iter()
            .filter(|summary| summary.origin == pulsar_plugins::origin!())
            .collect();
        assert!(
            ours.iter()
                .any(|summary| summary.category == "component.class")
        );
        for summary in &ours {
            assert_eq!(
                pulsar_plugins::plugin_of(summary.origin).map(|plugin| plugin.id.as_str()),
                Some("pulsar.post"),
                "{summary:?}"
            );
        }
    }
}

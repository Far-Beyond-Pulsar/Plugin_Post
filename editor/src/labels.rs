//! What the level editor calls this plugin's entries, in the current language (`locales/`).

pub fn post_process() -> String {
    rust_i18n::t!("Post.Label.PostProcess").into_owned()
}

pub fn post_process_volume() -> String {
    rust_i18n::t!("Post.Label.PostProcessVolume").into_owned()
}

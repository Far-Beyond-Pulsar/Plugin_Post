# Post-Process Volumes

Change the look of the picture (exposure, colour, bloom, vignette and more) for a part of a level or for one camera. It also lets a camera draw into a texture for widgets and materials.

## Getting started

Open the **World** tab next to Properties, choose **Add component** under the environment and pick **Post Process Volume**.

For one camera, add a **CameraPostProcessComponent** to it. To draw what a camera sees into a texture, add a **CameraCaptureComponent**.

## What you need

Pulsar. The plugin comes with the engine and is on by default, so there is nothing to install. A project can turn it off in its `Pulsar.toml`:

```toml
[plugins]
"pulsar.post" = false
```

## For developers

`pulsar.post` ("Post-Process Volumes") is a plugin of
[Pulsar-Native](https://github.com/Far-Beyond-Pulsar/Pulsar-Native), the engine and editor that renders with
[Helio](https://github.com/Far-Beyond-Pulsar/Helio). Pulsar-Native vendors this repository as a git submodule
at `plugins/vendor/post`.

### What it owns

The plugin brings everything about its kind: its data and methods, the contracts other plugins read, how it is
drawn, its settings and its editor UI. The engine and Helio do not know it by name.
[How Pulsar fits together](https://github.com/Far-Beyond-Pulsar/Pulsar-Native/blob/main/ARCHITECTURE.md) explains this on one page.

| Crate | Path | What |
|---|---|---|
| `post_plugin` | `./` (`src/`) | The plugin's root crate: the one place it registers everything it contributes (`src/runtime.rs`; `src/editor.rs` with the `editor` feature). Its integration tests are in `tests/`. |
| `post_component` | `component/` | The post-process volume and camera baseline components, their rows, their row join and the plugin's Helio feature set (the volume blend) |
| `post_editor` | `editor/` | The editor crate: the environment mixer's post-process volume entry |
| `post-examples` | `examples/` | The post plugin's standalone hosts on Helio: the cathedral post-process volume showcase |
| `helio-pass-post-volumes` | `feature/` | Post-process volumes as a Helio feature: the camera and volume rows and the pass that blends them into the frame's post settings, which the tone map reads. |

- **Root crate** `post_plugin`: the only crate that registers anything (the
  component classes, their scene rows, the Helio feature; with `editor`, the
  environment mixer's post-process volume). A game links it without
  `editor`; the editor links it with. Other plugins never depend on it.
- **Requires**: nothing. A project enables or disables the plugin in its
  `Pulsar.toml` (`[plugins]`); disabled, the kind is absent and the frame
  draws without it.
- **Reads other kinds through**: `helio-lens-api` (the lens overrides a volume blends; optional, without the lens
  plugin nothing reads them).
- **Its examples and GPU tests** draw whole scenes, so they also use the plugins for lights, meshes, materials, bake, GI, sky and fog.
  The plugin itself does not need them.

### Building and testing

Like [Plugin_Physics](https://github.com/Far-Beyond-Pulsar/Plugin_Physics), this plugin's crates are members
of Pulsar-Native's workspace: their dependencies are `workspace = true`, and
Helio comes from Pulsar-Native's `crates/renderer/helio` submodule. It builds
only inside a Pulsar-Native checkout:

```bash
git clone --recursive https://github.com/Far-Beyond-Pulsar/Pulsar-Native
cd Pulsar-Native
cargo check -p post_component -p post_editor -p post_plugin --features post_plugin/editor -p post-examples -p helio-pass-post-volumes --tests
cargo test -p post_component -p post_plugin -p helio-pass-post-volumes
```

Suites that render real frames need a GPU; CI leaves them out by name
(Pulsar-Native's `.config/nextest.toml`, `ci` profile). This repository's CI
checks the plugin inside a Pulsar-Native checkout: rustfmt, clippy and the
`ci` profile's tests.

A change that spans this plugin and Pulsar-Native (or Helio) merges
dependency-first: merge here, re-pin `plugins/vendor/post` in Pulsar-Native to
this repository's `main`, then merge the Pulsar-Native PR (Pulsar-Native's
`docs/public/docs/engine-dev/foundations/crates.md`, "Submodule pins").

### Architecture

- [Every object kind is a plugin](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/docs/architecture/plugin-migration.md): the
  rule, what Helio is, the plugin table and the "As built" notes of each
  phase.
- [The layered rewrite](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/docs/architecture/layered-rewrite.md): layers, buffer
  contracts, extension points and why the renderer has this shape.
- [The `helio-architecture` skill](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/.agents/skills/helio-architecture/SKILL.md): required reading for any change
  here (see `AGENTS.md`).
- Pulsar-Native's `docs/public/docs/engine-dev/foundations/plugin-system.md` and `docs/public/docs/engine-dev/foundations/crates.md`: plugin
  descriptors, the installed set and the submodule pins.

History before 2026-11-02 (when the plugin moved into Pulsar-Native) is in
Helio's repository; this repository's history starts with that move
(`git subtree split` of `plugins/vendor/post`).

### License

MPL-2.0, as the rest of Pulsar (`LICENSE`).

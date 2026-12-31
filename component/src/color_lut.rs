//! Colour-grading table files (`color_lut` on the post settings) as SceneDB
//! assets: `.cube`, `.3dl` and strip images, each read into one table of
//! [`TABLE_SIZE`] colours a side.
//!
//! A component names its table by path. Its handle-ledger collector turns the
//! path into an asset id, so the world loads the file on a worker thread and
//! binds the table into the component ([`BoundColorLut`]), however the value
//! got there. The row derivation then names it by its slot (`tables`).

use std::path::Path;
use std::sync::Arc;

use pulsar_scenedb::handle_ledger::HandleId;
use pulsar_scenedb::{AssetId, AssetPayload, AssetView};

/// The SceneDB asset kind of grading table files.
pub const COLOR_LUT_ASSET_KIND: &str = "color_lut";

/// The colours a side of every loaded table: what grading tools export most,
/// and enough that a filtered read shows no banding.
pub const TABLE_SIZE: usize = 33;

/// The largest side a file may have (`.cube` allows 256; 129 is the largest
/// grading tools write).
const MAX_FILE_SIZE: usize = 129;
/// The largest 1D `.cube`.
const MAX_CURVE_SIZE: usize = 65_536;
/// No file that holds a table within those sides is larger.
const MAX_FILE_BYTES: u64 = 96 * 1024 * 1024;

pulsar_world_registry::asset_path_type! {
    /// A colour-grading table file, project-relative.
    pub ColorLutPath,
    empty = "No colour table",
    extensions = ["cube", "3dl", "png"]
}

/// A table as loaded: encoded (sRGB) display colour to the same, at
/// [`TABLE_SIZE`] points a channel, red fastest and blue slowest.
#[derive(Debug, PartialEq)]
pub struct ColorLut {
    pub texels: Vec<[f32; 3]>,
}

/// The table a component's `color_lut` names, once the world has loaded it.
#[derive(Clone, Debug, Default)]
pub struct BoundColorLut(Option<(AssetId, Arc<ColorLut>)>);

impl BoundColorLut {
    /// The bound table, when it is the one `path` names.
    pub fn table_for(&self, path: &str) -> Option<&Arc<ColorLut>> {
        let (id, table) = self.0.as_ref()?;
        (*id == color_lut_id(path)).then_some(table)
    }

    /// Take in the loaded (or failed) asset `view` if it is the file `path`
    /// names.
    pub fn bind(&mut self, path: &str, view: &AssetView) {
        if view.id.is_zero() || view.id != color_lut_id(path) {
            return;
        }
        self.0 = view.payload::<ColorLut>().map(|table| (view.id, table));
    }
}

/// The asset id of the table `path` names; [`AssetId::ZERO`] for none.
fn color_lut_id(path: &str) -> AssetId {
    helio_component::texture_assets::texture_source(path).map_or(AssetId::ZERO, |source| {
        AssetId::of(COLOR_LUT_ASSET_KIND, &source)
    })
}

/// The handle-ledger reference of the table `path` names: exactly one entry,
/// [`AssetId::ZERO`] for none.
pub fn collect_color_lut(path: &str, out: &mut Vec<HandleId>) {
    let id = helio_component::texture_assets::texture_source(path)
        .map_or(AssetId::ZERO, |source| {
            helio_component::asset_component::declared_asset_id(COLOR_LUT_ASSET_KIND, &source)
        });
    out.push(id.handle());
}

/// Bytes a loaded table holds.
pub fn payload_size(payload: &AssetPayload) -> usize {
    payload
        .downcast_ref::<ColorLut>()
        .map_or(0, |table| std::mem::size_of_val(&table.texels[..]))
}

/// The sources of the world assets the file at `path` is, for reloading.
pub fn sources_for_file(path: &Path) -> Vec<String> {
    vec![helio_component::texture_assets::texture_source_for_file(
        path,
    )]
}

/// Whether a changed file at `path` may be a grading table of its own kind. A
/// `.png` changes as a texture, which reloads it (see [`sources_for_file`]).
pub fn is_table_file(path: &Path) -> bool {
    matches!(extension(path).as_str(), "cube" | "3dl")
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The asset loader: reads and decodes the file at `source`.
pub fn load(source: &str) -> Result<AssetPayload, String> {
    let path = Path::new(source);
    let size = engine_fs::virtual_fs::metadata(path)
        .map_err(|error| format!("reading '{source}': {error}"))?
        .size;
    if size > MAX_FILE_BYTES {
        return Err(format!("'{source}' is too large for a colour table"));
    }
    let bytes = engine_fs::virtual_fs::read_file(path)
        .map_err(|error| format!("reading '{source}': {error}"))?;
    let table = parse(&extension(path), &bytes).map_err(|error| format!("'{source}': {error}"))?;
    Ok(Arc::new(table))
}

/// The table in the bytes of a file with `extension`.
pub fn parse(extension: &str, bytes: &[u8]) -> Result<ColorLut, String> {
    let text = || std::str::from_utf8(bytes).map_err(|_| "not a text file".to_owned());
    match extension {
        "cube" => parse_cube(text()?),
        "3dl" => parse_3dl(text()?),
        "png" => parse_strip(bytes),
        other => Err(format!("'.{other}' is not a colour table format")),
    }
}

/// A file's table before it is resampled: `size` colours a side, red fastest.
struct Grid {
    size: usize,
    texels: Vec<[f32; 3]>,
}

impl Grid {
    /// The colour at `at` (0 to 1 a channel), between the eight points around
    /// it.
    fn sample(&self, at: [f32; 3]) -> [f32; 3] {
        let last = self.size - 1;
        let p = at.map(|v| v.clamp(0.0, 1.0) * last as f32);
        let low = p.map(|v| (v.floor() as usize).min(last.saturating_sub(1)));
        let f: [f32; 3] = std::array::from_fn(|i| p[i] - low[i] as f32);
        let mut out = [0.0; 3];
        for corner in 0..8usize {
            let step: [usize; 3] = std::array::from_fn(|i| (corner >> i) & 1);
            let weight: f32 = (0..3)
                .map(|i| if step[i] == 1 { f[i] } else { 1.0 - f[i] })
                .product();
            let [r, g, b]: [usize; 3] = std::array::from_fn(|i| low[i] + step[i]);
            let texel = self.texels[r + self.size * (g + self.size * b)];
            for i in 0..3 {
                out[i] += texel[i] * weight;
            }
        }
        out
    }
}

/// The table of [`TABLE_SIZE`] whose point at input `c` is `look_up(c)`.
fn resampled(look_up: impl Fn([f32; 3]) -> [f32; 3]) -> ColorLut {
    let at = |i: usize| i as f32 / (TABLE_SIZE - 1) as f32;
    let mut texels = Vec::with_capacity(TABLE_SIZE * TABLE_SIZE * TABLE_SIZE);
    for b in 0..TABLE_SIZE {
        for g in 0..TABLE_SIZE {
            for r in 0..TABLE_SIZE {
                texels.push(look_up([at(r), at(g), at(b)]));
            }
        }
    }
    ColorLut { texels }
}

fn numbers<const N: usize>(words: &mut std::str::SplitWhitespace<'_>) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for value in &mut out {
        *value = words.next()?.parse().ok().filter(|v: &f32| v.is_finite())?;
    }
    words.next().is_none().then_some(out)
}

/// The Adobe / Resolve `.cube` format: 1D or 3D, with `DOMAIN_MIN` /
/// `DOMAIN_MAX` or Resolve's `LUT_*_INPUT_RANGE`.
fn parse_cube(text: &str) -> Result<ColorLut, String> {
    let (mut curve, mut cube) = (None, None);
    let (mut min, mut max) = ([0.0f32; 3], [1.0f32; 3]);
    let mut rows: Vec<[f32; 3]> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || format!("line {}: cannot read '{line}'", number + 1);
        let mut words = line.split_whitespace();
        let Some(first) = words.next() else { continue };
        let side = |words: &mut std::str::SplitWhitespace<'_>, limit: usize| {
            words
                .next()
                .and_then(|word| word.parse::<usize>().ok())
                .filter(|size| (2..=limit).contains(size))
                .ok_or_else(bad)
        };
        match first {
            "TITLE" => {}
            "LUT_1D_SIZE" => curve = Some(side(&mut words, MAX_CURVE_SIZE)?),
            "LUT_3D_SIZE" => cube = Some(side(&mut words, MAX_FILE_SIZE)?),
            "DOMAIN_MIN" => min = numbers(&mut words).ok_or_else(bad)?,
            "DOMAIN_MAX" => max = numbers(&mut words).ok_or_else(bad)?,
            "LUT_1D_INPUT_RANGE" | "LUT_3D_INPUT_RANGE" => {
                let [low, high] = numbers(&mut words).ok_or_else(bad)?;
                (min, max) = ([low; 3], [high; 3]);
            }
            _ => {
                let row = numbers(&mut line.split_whitespace()).ok_or_else(bad)?;
                if rows.len() >= MAX_FILE_SIZE.pow(3) {
                    return Err("more rows than a table holds".to_owned());
                }
                rows.push(row);
            }
        }
    }
    if (0..3).any(|i| max[i] <= min[i]) {
        return Err("DOMAIN_MAX is not above DOMAIN_MIN".to_owned());
    }
    let within =
        |c: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| (c[i] - min[i]) / (max[i] - min[i])) };
    let expect = |rows: &[[f32; 3]], count: usize| {
        (rows.len() == count)
            .then_some(())
            .ok_or_else(|| format!("{} rows where the size asks for {count}", rows.len()))
    };
    match (curve, cube) {
        (None, Some(size)) => {
            expect(&rows, size.pow(3))?;
            let grid = Grid { size, texels: rows };
            Ok(resampled(|c| grid.sample(within(c))))
        }
        (Some(size), None) => {
            expect(&rows, size)?;
            Ok(resampled(|c| {
                let at = within(c);
                std::array::from_fn(|i| {
                    let p = at[i].clamp(0.0, 1.0) * (size - 1) as f32;
                    let low = (p.floor() as usize).min(size - 2);
                    let f = p - low as f32;
                    rows[low][i] + (rows[low + 1][i] - rows[low][i]) * f
                })
            }))
        }
        (Some(_), Some(_)) => Err("holds both a 1D and a 3D table; export one".to_owned()),
        (None, None) => Err("no LUT_3D_SIZE or LUT_1D_SIZE".to_owned()),
    }
}

/// The Autodesk / Lustre `.3dl` format: a line of input points, then integer
/// rows with **blue** fastest.
fn parse_3dl(text: &str) -> Result<ColorLut, String> {
    let mut size = None;
    let mut output_bits = None;
    let mut rows: Vec<[f32; 3]> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("3DMESH") {
            continue;
        }
        let bad = || format!("line {}: cannot read '{line}'", number + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first().is_some_and(|word| *word == "Mesh") {
            output_bits = words
                .get(2)
                .and_then(|word| word.parse::<u32>().ok())
                .filter(|bits| (8..=16).contains(bits));
            continue;
        }
        if words
            .first()
            .is_some_and(|word| word.parse::<f32>().is_err())
        {
            // Lustre's trailing `LUT8` / `gamma` lines.
            continue;
        }
        if size.is_none() && words.len() > 3 {
            if !(2..=MAX_FILE_SIZE).contains(&words.len()) {
                return Err(bad());
            }
            size = Some(words.len());
            continue;
        }
        let row = numbers(&mut line.split_whitespace()).ok_or_else(bad)?;
        if rows.len() >= MAX_FILE_SIZE.pow(3) {
            return Err("more rows than a table holds".to_owned());
        }
        rows.push(row);
    }
    let size = size
        .or_else(|| (2..=MAX_FILE_SIZE).find(|n| n.pow(3) == rows.len()))
        .ok_or("no line of input points")?;
    if rows.len() != size.pow(3) {
        return Err(format!(
            "{} rows where the input points ask for {}",
            rows.len(),
            size.pow(3)
        ));
    }
    // Without a `Mesh` line, the output's bit depth is the least that holds
    // the largest value.
    let largest = rows.iter().flatten().fold(0.0f32, |a, b| a.max(*b));
    let bits = output_bits
        .or_else(|| {
            [8, 10, 12, 16]
                .into_iter()
                .find(|bits| largest <= ((1u32 << bits) - 1) as f32)
        })
        .ok_or("values past 16 bits")?;
    let scale = 1.0 / ((1u32 << bits) - 1) as f32;
    let mut texels = vec![[0.0; 3]; rows.len()];
    for (index, row) in rows.iter().enumerate() {
        let (r, g, b) = (index / (size * size), (index / size) % size, index % size);
        texels[r + size * (g + size * b)] = row.map(|v| v * scale);
    }
    let grid = Grid { size, texels };
    Ok(resampled(|c| grid.sample(c)))
}

/// A strip image, `n * n` wide and `n` high (the layout Unreal and Unity
/// use, 256x16 or 1024x32): `n` squares side by side, red to the right and
/// green down in each, blue from square to square.
fn parse_strip(bytes: &[u8]) -> Result<ColorLut, String> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some((MAX_FILE_SIZE * MAX_FILE_SIZE) as u32);
    limits.max_image_height = Some(MAX_FILE_SIZE as u32);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| format!("not a table strip: {error}"))?
        .into_rgb32f();
    let size = image.height() as usize;
    if size < 2 || image.width() as usize != size * size {
        return Err(format!(
            "a table strip is n*n wide and n high (256x16), this is {}x{}",
            image.width(),
            image.height()
        ));
    }
    let mut texels = Vec::with_capacity(size * size * size);
    for b in 0..size {
        for g in 0..size {
            for r in 0..size {
                texels.push(image.get_pixel((b * size + r) as u32, g as u32).0);
            }
        }
    }
    let grid = Grid { size, texels };
    Ok(resampled(|c| grid.sample(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colour a table holds at the grid point (r, g, b).
    fn at(table: &ColorLut, r: usize, g: usize, b: usize) -> [f32; 3] {
        table.texels[r + TABLE_SIZE * (g + TABLE_SIZE * b)]
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 2e-3)
    }

    /// Red and blue swapped, so a wrong row order shows.
    const SWAPPED: [[f32; 3]; 8] = [
        [0., 0., 0.],
        [0., 0., 1.],
        [0., 1., 0.],
        [0., 1., 1.],
        [1., 0., 0.],
        [1., 0., 1.],
        [1., 1., 0.],
        [1., 1., 1.],
    ];

    fn assert_swapped(table: &ColorLut) {
        let last = TABLE_SIZE - 1;
        assert_eq!(table.texels.len(), TABLE_SIZE.pow(3));
        assert!(near(at(table, last, 0, 0), [0., 0., 1.]));
        assert!(near(at(table, 0, 0, last), [1., 0., 0.]));
        assert!(near(at(table, 0, last, 0), [0., 1., 0.]));
        assert!(near(at(table, 8, 16, 24), [0.75, 0.5, 0.25]));
    }

    #[test]
    fn a_cube_file_runs_red_fastest() {
        let mut text = "TITLE \"swap\"\n# comment\nLUT_3D_SIZE 2\n\n".to_owned();
        for [r, g, b] in SWAPPED {
            text.push_str(&format!("{r} {g} {b}\n"));
        }
        assert_swapped(&parse("cube", text.as_bytes()).unwrap());
    }

    #[test]
    fn a_cube_domain_is_where_its_points_sit() {
        let text = "LUT_1D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\n0 0 0\n2 2 2\n";
        let table = parse("cube", text.as_bytes()).unwrap();
        assert!(near(at(&table, 16, 32, 0), [0.5, 1.0, 0.0]));
    }

    #[test]
    fn a_3dl_file_runs_blue_fastest() {
        let mut text = "# made by hand\n0 256 512 768 1023\n".to_owned();
        for r in 0..5 {
            for g in 0..5 {
                for b in 0..5 {
                    let v = |i: usize| i * 1023 / 4;
                    text.push_str(&format!("{} {} {}\n", v(b), v(g), v(r)));
                }
            }
        }
        assert_swapped(&parse("3dl", text.as_bytes()).unwrap());
    }

    #[test]
    fn a_strip_holds_one_square_per_blue() {
        let strip = image::RgbImage::from_fn(4, 2, |x, y| {
            let (r, g, b) = (x % 2, y, x / 2);
            image::Rgb([b as u8 * 255, g as u8 * 255, r as u8 * 255])
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        strip.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        assert_swapped(&parse("png", bytes.get_ref()).unwrap());
    }

    #[test]
    fn a_wrong_file_says_why() {
        let short = parse("cube", b"LUT_3D_SIZE 2\n0 0 0\n").unwrap_err();
        assert!(short.contains("1 rows"), "{short}");
        assert!(parse("cube", b"0 0 0\n").is_err());
        assert!(parse("cube", b"LUT_3D_SIZE 100000\n").is_err());
        assert!(parse("3dl", b"0 1023\n1 2 3\n").is_err());
        let square = image::RgbImage::new(16, 16);
        let mut bytes = std::io::Cursor::new(Vec::new());
        square
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        assert!(parse("png", bytes.get_ref()).unwrap_err().contains("n*n"));
    }
}

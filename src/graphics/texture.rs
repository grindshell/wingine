use std::{
    fmt,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU32, Ordering},
    },
};

use super::Sprite;
use crate::math::Rect;

/// An image uploaded to the GPU: a file's, loaded with
/// [`Context::load_texture`](crate::Context::load_texture), or pixels a game worked out, made
/// one with [`Context::create_texture`](crate::Context::create_texture). Either can be written
/// again ([`Context::write_texture`](crate::Context::write_texture)).
///
/// Cloning is cheap; clones share the same GPU texture.
#[derive(Clone)]
pub struct Texture {
    inner: Arc<TextureInner>,
}

/// How a texture loaded from a file is sampled, given when it's loaded
/// ([`Context::load_texture_with`](crate::Context::load_texture_with)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextureSettings {
    /// Whether it's filtered where it's drawn larger or smaller than its texels, as painted art
    /// is, or each pixel takes the texel nearest it, so pixel art stays crisp: the default.
    ///
    /// A smooth texture keeps copies of itself at half its size, a quarter, and so on down to a
    /// texel (its mipmaps), a third as many texels again, and drawn smaller than its texels it
    /// shows a blend of the two nearest in size, so it neither shimmers nor breaks up. Its texels
    /// blend with those beside them, so the sprites of a smooth sheet show a little of their
    /// neighbors along their edges unless each has a clear margin: smooth is for a picture to a
    /// file. A clear texel beside others shades to their color, not its own.
    pub smooth: bool,
}

impl TextureSettings {
    /// A texture that's filtered, with mipmaps.
    pub const SMOOTH: Self = Self { smooth: true };
}

struct TextureInner {
    /// Binds the texture and its sampler for the quad shader. Keeps the GPU texture alive.
    bind_group: wgpu::BindGroup,
    /// For showing the texture in egui: a view without sRGB decoding, since egui reads colors as
    /// they're stored.
    #[cfg_attr(not(feature = "egui"), expect(dead_code))]
    gui_view: wgpu::TextureView,
    width: u32,
    height: u32,
    /// Whether it's filtered, with mipmaps ([`TextureSettings::smooth`]), which writing it makes
    /// again.
    smooth: bool,
    /// For a texture of pixels, which can be written again: what writing it takes. Textures
    /// rendered into have none.
    writes: Option<Writes>,
}

/// What a texture of pixels needs to be written again.
struct Writes {
    texture: wgpu::Texture,
    /// The pixels written last, until the renderer uploads them.
    pending: Mutex<Option<Vec<u8>>>,
    /// How many times it's been written, which egui's copies of it follow.
    count: AtomicU32,
    /// Where the renderer finds the textures written since it last uploaded.
    written: Written,
}

/// The textures written since the renderer last uploaded what was written to them, which it
/// does before it renders: so a texture written however often between frames uploads only its
/// last pixels, and one written with no frame rendered, as in a simulation, uploads nothing and
/// holds only its last.
#[derive(Clone, Default)]
pub(crate) struct Written(Arc<Mutex<Vec<Weak<TextureInner>>>>);

impl Written {
    /// Uploads the pixels written last to each texture written since this last did, for the
    /// next commands submitted to `queue`.
    pub fn upload(&self, queue: &wgpu::Queue) {
        let written = std::mem::take(&mut *lock(&self.0));
        for inner in written.iter().filter_map(Weak::upgrade) {
            let Some(writes) = &inner.writes else {
                continue;
            };
            let Some(rgba) = lock(&writes.pending).take() else {
                continue;
            };
            let size = [inner.width, inner.height];
            if inner.smooth {
                for (level, rgba) in (0..).zip(smooth_levels(&rgba, size)) {
                    write_level(
                        queue,
                        &writes.texture,
                        level,
                        level_size(size, level),
                        &rgba,
                    );
                }
            } else {
                write_level(queue, &writes.texture, 0, size, &rgba);
            }
        }
    }
}

/// Writes `rgba`, tightly packed rows of `[width, height]` texels, over `texture`'s mipmap `level`.
fn write_level(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    level: u32,
    [width, height]: [u32; 2],
    rgba: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

/// How many mipmap levels a smooth texture of `size` has: itself, and each half of the last down
/// to a texel.
pub(crate) fn level_count([width, height]: [u32; 2]) -> u32 {
    u32::BITS - width.max(height).max(1).leading_zeros()
}

/// The size of a texture of `size`'s mipmap `level`: halved that many times, rounding down, and
/// at least a texel each way, as the GPU has it.
pub(crate) fn level_size(size: [u32; 2], level: u32) -> [u32; 2] {
    size.map(|side| (side >> level).max(1))
}

/// The mipmap levels of a smooth texture whose pixels are `rgba`, sRGB with alpha apart, the
/// first its own size and each after half the last ([`level_size`]), [`level_count`] of them.
///
/// Each level's texel is the average of the texels of the level above that it covers, by how
/// much of each it covers, taken in linear light and by their alpha, so a clear texel's color
/// counts for nothing. And in every level a clear texel beside ones that aren't takes their
/// color, since filtering shades between texels' colors before multiplying by alpha: left its
/// own, often black, a sprite's edge would darken. So the first level differs from `rgba` in
/// the colors of clear texels alone.
pub(crate) fn smooth_levels(rgba: &[u8], size: [u32; 2]) -> Vec<Vec<u8>> {
    let linear = linear_light();
    let count = level_count(size);
    let mut levels = Vec::with_capacity(count as usize);
    let mut level = rgba.to_vec();
    bleed(&mut level, size, &linear);
    for next in 1..count {
        let [from, to] = [level_size(size, next - 1), level_size(size, next)];
        let mut halved = halve(&level, from, to, &linear);
        bleed(&mut halved, to, &linear);
        levels.push(std::mem::replace(&mut level, halved));
    }
    levels.push(level);
    levels
}

/// What each sRGB byte is in linear light, from 0 to 1. Worked out with `libm`, so the levels
/// are the same bytes on every platform.
fn linear_light() -> [f32; 256] {
    std::array::from_fn(|byte| {
        let c = byte as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            libm::powf((c + 0.055) / 1.055, 2.4)
        }
    })
}

/// The sRGB byte nearest `light` in linear light, of those `linear` lists.
fn srgb_byte(light: f32, linear: &[f32; 256]) -> u8 {
    let above = linear.partition_point(|&byte| byte < light);
    match above {
        0 => 0,
        256.. => 255,
        _ if linear[above] - light < light - linear[above - 1] => above as u8,
        _ => (above - 1) as u8,
    }
}

/// For each texel of a row `to` long, the texels of a row `from` long that it covers, up to
/// three, and how much of what it covers each is. A row is halved rounding down, so each covers
/// two, or with an odd length two and a part of a third.
fn covered(from: u32, to: u32) -> Vec<[(usize, f32); 3]> {
    let span = from as f32 / to as f32;
    (0..to)
        .map(|texel| {
            let start = texel as f32 * span;
            let end = start + span;
            let first = start as usize;
            let mut shares = [(first, 0.0); 3];
            for (offset, (index, share)) in shares.iter_mut().enumerate() {
                let at = first + offset;
                if at >= from as usize {
                    break;
                }
                *index = at;
                *share = (end.min((at + 1) as f32) - start.max(at as f32)).max(0.0);
            }
            // Of what it covers, which rounding can leave a hair off the span.
            let whole: f32 = shares.iter().map(|(_, share)| share).sum();
            shares.map(|(index, share)| (index, share / whole))
        })
        .collect()
}

/// The level below `rgba`, which is `from` in size: `to` in size, each texel the average of
/// those it covers, as [`smooth_levels`] says. A texel covering only clear ones is clear, with
/// their colors' plain average.
fn halve(rgba: &[u8], from: [u32; 2], to: [u32; 2], linear: &[f32; 256]) -> Vec<u8> {
    let [across, down] = [covered(from[0], to[0]), covered(from[1], to[1])];
    let mut halved = Vec::with_capacity(to[0] as usize * to[1] as usize * 4);
    for rows in &down {
        for columns in &across {
            // The colors by their alpha, and the alpha; and the colors whatever their alpha.
            let mut sum = [0.0f32; 4];
            let mut plain = [0.0f32; 3];
            for &(row, of_rows) in rows {
                for &(column, of_columns) in columns {
                    let share = of_rows * of_columns;
                    let at = (row * from[0] as usize + column) * 4;
                    let alpha = share * f32::from(rgba[at + 3]) / 255.0;
                    for channel in 0..3 {
                        let light = linear[usize::from(rgba[at + channel])];
                        sum[channel] += alpha * light;
                        plain[channel] += share * light;
                    }
                    sum[3] += alpha;
                }
            }
            let alpha = sum[3];
            for channel in 0..3 {
                let light = if alpha > 0.0 {
                    sum[channel] / alpha
                } else {
                    plain[channel]
                };
                halved.push(srgb_byte(light, linear));
            }
            halved.push((alpha * 255.0 + 0.5) as u8);
        }
    }
    halved
}

/// Gives each clear texel of `rgba`, which is `[width, height]` in size, the color of the texels
/// around it that aren't clear, averaged by their alpha, and leaves the rest as they are.
fn bleed(rgba: &mut [u8], [width, height]: [u32; 2], linear: &[f32; 256]) {
    let [width, height] = [width as usize, height as usize];
    for y in 0..height {
        let rows = y.saturating_sub(1)..(y + 2).min(height);
        for x in 0..width {
            let at = (y * width + x) * 4;
            if rgba[at + 3] != 0 {
                continue;
            }
            let mut sum = [0.0f32; 4];
            for row in rows.clone() {
                for column in x.saturating_sub(1)..(x + 2).min(width) {
                    // Only texels that aren't clear, whose colors this never changes, so the
                    // order texels are reached in doesn't matter.
                    let beside = (row * width + column) * 4;
                    let alpha = f32::from(rgba[beside + 3]);
                    if alpha == 0.0 {
                        continue;
                    }
                    for channel in 0..3 {
                        sum[channel] += alpha * linear[usize::from(rgba[beside + channel])];
                    }
                    sum[3] += alpha;
                }
            }
            if sum[3] > 0.0 {
                for channel in 0..3 {
                    rgba[at + channel] = srgb_byte(sum[channel] / sum[3], linear);
                }
            }
        }
    }
}

/// `mutex`'s value, even if a thread panicked holding it: what it guards is whole after every
/// change.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Texture {
    /// A texture rendered into, which can't be written.
    pub(crate) fn new(
        bind_group: wgpu::BindGroup,
        gui_view: wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Self {
        Self::made(bind_group, gui_view, width, height, false, None)
    }

    /// A texture of RGBA pixels, `texture`, which can be written, and which `written` lists
    /// once it is: `smooth` if it has the mipmap levels of one ([`smooth_levels`]) and a sampler
    /// that filters.
    pub(crate) fn of_pixels(
        bind_group: wgpu::BindGroup,
        gui_view: wgpu::TextureView,
        texture: wgpu::Texture,
        written: Written,
        smooth: bool,
    ) -> Self {
        let [width, height] = [texture.width(), texture.height()];
        let writes = Writes {
            texture,
            pending: Mutex::new(None),
            count: AtomicU32::new(0),
            written,
        };
        Self::made(bind_group, gui_view, width, height, smooth, Some(writes))
    }

    fn made(
        bind_group: wgpu::BindGroup,
        gui_view: wgpu::TextureView,
        width: u32,
        height: u32,
        smooth: bool,
        writes: Option<Writes>,
    ) -> Self {
        Self {
            inner: Arc::new(TextureInner {
                bind_group,
                gui_view,
                width,
                height,
                smooth,
                writes,
            }),
        }
    }

    /// Whether it's filtered, with mipmaps ([`TextureSettings::smooth`]).
    pub fn is_smooth(&self) -> bool {
        self.inner.smooth
    }

    /// Width in texels.
    pub fn width(&self) -> u32 {
        self.inner.width
    }

    /// Height in texels.
    pub fn height(&self) -> u32 {
        self.inner.height
    }

    /// A sprite covering the whole texture.
    pub fn sprite(&self) -> Sprite {
        let region = Rect::new(0.0, 0.0, self.width() as f32, self.height() as f32);
        Sprite::new(self.clone(), region)
    }

    /// Writes `rgba` over its pixels, as [`Context::write_texture`](crate::Context::write_texture)
    /// does, or says why it can't.
    pub(crate) fn write(&self, rgba: &[u8]) -> Result<(), String> {
        let Some(writes) = &self.inner.writes else {
            return Err("a texture rendered into can't be written".to_owned());
        };
        let [width, height] = [self.width(), self.height()];
        let bytes = width as usize * height as usize * 4;
        if rgba.len() != bytes {
            return Err(format!(
                "{width}x{height} pixels are {bytes} bytes of RGBA, not {}",
                rgba.len()
            ));
        }
        let mut pending = lock(&writes.pending);
        match &mut *pending {
            Some(was) => was.copy_from_slice(rgba),
            None => {
                *pending = Some(rgba.to_vec());
                let mut written = lock(&writes.written.0);
                // Those dropped since, in a game that renders no frames, go before they pile up.
                if written.len() >= 32 {
                    written.retain(|texture| texture.strong_count() > 0);
                }
                written.push(Arc::downgrade(&self.inner));
            }
        }
        writes.count.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// How many times it's been written, which changes as it is.
    #[cfg(feature = "egui")]
    pub(crate) fn writes(&self) -> u32 {
        let writes = self.inner.writes.as_ref();
        writes.map_or(0, |writes| writes.count.load(Ordering::Relaxed))
    }

    pub(crate) fn bind_group(&self) -> &wgpu::BindGroup {
        &self.inner.bind_group
    }

    /// Whether both handles refer to the same GPU texture.
    pub(crate) fn same_as(&self, other: &Texture) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// What tells the GPU texture from others while handles to it are kept, as
    /// [`Texture::same_as`] does. Never 0.
    pub(crate) fn id(&self) -> usize {
        Arc::as_ptr(&self.inner).addr()
    }

    #[cfg(feature = "egui")]
    pub(crate) fn gui_view(&self) -> &wgpu::TextureView {
        &self.inner.gui_view
    }

    /// A handle that doesn't keep the texture alive, for telling when it's gone.
    #[cfg(any(feature = "egui", feature = "models"))]
    pub(crate) fn downgrade(&self) -> WeakTexture {
        WeakTexture(Arc::downgrade(&self.inner))
    }
}

/// A [`Texture`] that may have been dropped.
#[cfg(any(feature = "egui", feature = "models"))]
pub(crate) struct WeakTexture(Weak<TextureInner>);

#[cfg(any(feature = "egui", feature = "models"))]
impl WeakTexture {
    #[cfg(feature = "egui")]
    pub fn is(&self, texture: &Texture) -> bool {
        self.0.as_ptr() == Arc::as_ptr(&texture.inner)
    }

    /// Whether some handle still holds the texture.
    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }

    /// The texture, unless it's gone.
    #[cfg(feature = "models")]
    pub fn upgrade(&self) -> Option<Texture> {
        self.0.upgrade().map(|inner| Texture { inner })
    }
}

impl fmt::Debug for Texture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Texture")
            .field("width", &self.width())
            .field("height", &self.height())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: [u8; 4] = [0, 0, 0, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];
    /// Clear, and green underneath, as an image editor may leave it.
    const CLEAR: [u8; 4] = [0, 255, 0, 0];

    fn pixels(texels: &[[u8; 4]]) -> Vec<u8> {
        texels.concat()
    }

    #[test]
    fn a_smooth_texture_has_levels_down_to_a_texel() {
        assert_eq!(level_count([1, 1]), 1);
        assert_eq!(level_count([2, 1]), 2);
        assert_eq!(level_count([1024, 1536]), 11);
        assert_eq!(level_size([1024, 1536], 1), [512, 768]);
        assert_eq!(level_size([5, 3], 1), [2, 1]);
        assert_eq!(level_size([5, 3], 2), [1, 1]);

        let levels = smooth_levels(&[128; 5 * 3 * 4], [5, 3]);
        let sizes: Vec<usize> = levels.iter().map(Vec::len).collect();
        assert_eq!(sizes, [5 * 3 * 4, 2 * 4, 4]);
        assert!(levels.iter().flatten().all(|&byte| byte == 128));
    }

    #[test]
    fn a_level_averages_the_one_above_in_linear_light() {
        let levels = smooth_levels(&pixels(&[BLACK, WHITE, WHITE, BLACK]), [2, 2]);
        // Half the light of white is sRGB 188, not 128.
        assert_eq!(levels[1], [188, 188, 188, 255]);
    }

    #[test]
    fn an_odd_row_is_halved_by_how_much_of_each_texel_is_covered() {
        // Three texels to one: a third of each.
        let levels = smooth_levels(&pixels(&[WHITE, BLACK, BLACK]), [3, 1]);
        let third = srgb_byte(1.0 / 3.0, &linear_light());
        assert_eq!(levels[1], [third, third, third, 255]);

        // Five to two: two and a half each, the middle one shared.
        let shares = covered(5, 2);
        let rounded = |shares: [(usize, f32); 3]| {
            shares.map(|(index, share)| (index, (share * 100.0).round()))
        };
        assert_eq!(rounded(shares[0]), [(0, 40.0), (1, 40.0), (2, 20.0)]);
        assert_eq!(rounded(shares[1]), [(2, 20.0), (3, 40.0), (4, 40.0)]);
    }

    #[test]
    fn a_clear_texels_color_counts_for_nothing() {
        let levels = smooth_levels(&pixels(&[RED, CLEAR]), [2, 1]);
        assert_eq!(levels[1], [255, 0, 0, 128], "half as opaque, and as red");
    }

    #[test]
    fn a_clear_texel_takes_the_color_of_those_beside_it() {
        let levels = smooth_levels(&pixels(&[RED, CLEAR, CLEAR, CLEAR]), [4, 1]);
        let first: Vec<&[u8]> = levels[0].chunks(4).collect();
        assert_eq!(first[0], RED);
        assert_eq!(first[1], [255, 0, 0, 0], "beside red");
        assert_eq!(first[2], CLEAR, "beside nothing");
        // And in the level below, where the second texel covers only clear ones.
        assert_eq!(levels[1], [255, 0, 0, 128, 255, 0, 0, 0]);
    }

    #[test]
    fn every_srgb_byte_survives_the_trip_through_linear_light() {
        let linear = linear_light();
        for byte in 0..=255 {
            assert_eq!(srgb_byte(linear[usize::from(byte)], &linear), byte);
        }
        assert_eq!(srgb_byte(-1.0, &linear), 0);
        assert_eq!(srgb_byte(2.0, &linear), 255);
    }
}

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

struct TextureInner {
    /// Binds the texture and its sampler for the quad shader. Keeps the GPU texture alive.
    bind_group: wgpu::BindGroup,
    /// For showing the texture in egui: a view without sRGB decoding, since egui reads colors as
    /// they're stored.
    #[cfg_attr(not(feature = "egui"), expect(dead_code))]
    gui_view: wgpu::TextureView,
    width: u32,
    height: u32,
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
            let [width, height] = [inner.width, inner.height];
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &writes.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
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
        Self::made(bind_group, gui_view, width, height, None)
    }

    /// A texture of RGBA pixels, `texture`, which can be written, and which `written` lists
    /// once it is.
    pub(crate) fn of_pixels(
        bind_group: wgpu::BindGroup,
        gui_view: wgpu::TextureView,
        texture: wgpu::Texture,
        written: Written,
    ) -> Self {
        let [width, height] = [texture.width(), texture.height()];
        let writes = Writes {
            texture,
            pending: Mutex::new(None),
            count: AtomicU32::new(0),
            written,
        };
        Self::made(bind_group, gui_view, width, height, Some(writes))
    }

    fn made(
        bind_group: wgpu::BindGroup,
        gui_view: wgpu::TextureView,
        width: u32,
        height: u32,
        writes: Option<Writes>,
    ) -> Self {
        Self {
            inner: Arc::new(TextureInner {
                bind_group,
                gui_view,
                width,
                height,
                writes,
            }),
        }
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

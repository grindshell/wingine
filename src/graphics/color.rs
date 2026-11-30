/// An RGBA color with components in `0.0..=1.0`.
///
/// Components are in sRGB space, the space colors are normally authored in (color pickers, hex
/// codes, image files). The renderer converts to linear space before blending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);
    pub const RED: Self = Self::rgb(1.0, 0.0, 0.0);
    pub const GREEN: Self = Self::rgb(0.0, 1.0, 0.0);
    pub const BLUE: Self = Self::rgb(0.0, 0.0, 1.0);

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::rgba(r, g, b, 1.0)
    }

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::rgba8(r, g, b, 255)
    }

    pub const fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::rgba(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }

    /// The components as bytes, still in sRGB, each clamped to `0.0..=1.0` and rounded.
    pub(crate) fn to_rgba8(self) -> [u8; 4] {
        // Adding a half and truncating rounds, without `f32::round`, which is a function call
        // where the CPU has no instruction for it.
        [self.r, self.g, self.b, self.a].map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
    }

    /// Its components in linear space, as the GPU blends them and as light adds up: what a game
    /// that mixes or lights colors itself works in. Alpha is already linear. Components outside
    /// `0.0..=1.0` are converted as they are.
    pub fn to_linear(self) -> [f32; 4] {
        [
            srgb_to_linear(self.r),
            srgb_to_linear(self.g),
            srgb_to_linear(self.b),
            self.a,
        ]
    }

    /// The color of linear-space components, as model files give them, a sky mixes them, and a
    /// game has them that works a color out in linear light: the inverse of
    /// [`Color::to_linear`]. Alpha is already linear. Components outside `0.0..=1.0` are
    /// converted as they are, so light past white stays past it.
    pub fn from_linear([r, g, b, a]: [f32; 4]) -> Self {
        Self::rgba(linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b), a)
    }

    /// The color multiplied by `other` as the renderer multiplies a tint by what it tints: in
    /// linear space, and their alphas as they are. White leaves the other as it is, to the bit.
    pub(crate) fn times(self, other: Self) -> Self {
        if other == Self::WHITE {
            return self;
        }
        if self == Self::WHITE {
            return other;
        }
        let [a, b] = [self.to_linear(), other.to_linear()];
        Self::from_linear([0, 1, 2, 3].map(|c| a[c] * b[c]))
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_conversion_keeps_endpoints_and_alpha() {
        assert_eq!(
            Color::rgba(0.0, 1.0, 0.0, 0.5).to_linear(),
            [0.0, 1.0, 0.0, 0.5]
        );
    }

    #[test]
    fn bytes_round_and_clamp() {
        assert_eq!(
            Color::rgba(0.5, 1.5, -1.0, 0.25).to_rgba8(),
            [128, 255, 0, 64]
        );
        assert_eq!(
            Color::rgb8(0xf2, 0xc1, 0x4e).to_rgba8(),
            [0xf2, 0xc1, 0x4e, 0xff]
        );
    }

    #[test]
    fn linear_conversion_darkens_midtones() {
        let [r, ..] = Color::rgb(0.5, 0.0, 0.0).to_linear();
        assert!((r - 0.214).abs() < 0.001);
    }

    #[test]
    fn linear_conversion_goes_both_ways() {
        for c in [0.0, 0.002, 0.04, 0.25, 0.5, 0.8, 1.0] {
            let color = Color::rgba(c, c / 2.0, 1.0 - c, c);
            let back = Color::from_linear(color.to_linear());
            let [r, g, b, a] = [back.r, back.g, back.b, back.a];
            assert!(
                (r - c).abs() < 1e-5 && (g - c / 2.0).abs() < 1e-5,
                "{back:?}"
            );
            assert!((b - (1.0 - c)).abs() < 1e-5 && a == c, "{back:?}");
        }
    }

    #[test]
    fn colors_multiply_in_linear_light() {
        let wood = Color::rgba(0.5, 0.25, 0.75, 0.5);
        assert_eq!(wood.times(Color::WHITE), wood);
        assert_eq!(Color::WHITE.times(wood), wood);
        // Half of sRGB is 0.214 of linear light, and that twice over is sRGB 0.237.
        let grey = Color::rgba(0.5, 0.5, 0.5, 0.5);
        let both = grey.times(grey);
        assert!((both.r - 0.237).abs() < 0.001, "{both:?}");
        assert_eq!(both.a, 0.25, "alphas multiply as they are");
        assert_eq!(wood.times(Color::BLACK).to_rgba8(), [0, 0, 0, 128]);
    }

    #[test]
    fn linear_light_past_white_stays_past_it() {
        // Half of linear light is sRGB 0.735, and twice white is past 1 both ways.
        let color = Color::from_linear([0.5, 2.0, 0.0, 1.0]);
        assert!((color.r - 0.735).abs() < 0.001, "{color:?}");
        assert!(color.g > 1.3, "{color:?}");
        let [_, g, ..] = color.to_linear();
        assert!((g - 2.0).abs() < 1e-5, "{g}");
    }
}

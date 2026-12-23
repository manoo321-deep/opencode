//! ManooCode fork: the owner's theme wallpaper behind the whole window.
//!
//! Upstream Rune has no background-image mechanism, so this is a fork-only
//! layer: the embedded `assets/manoocode/background.png` drawn cover-fit
//! (`SurfaceFit::Fill`) as the root's first child, under a black scrim, with
//! the shell's opaque ground fills washed translucent in dark themes (see
//! [`wash`]) so the art actually shows through. Light themes keep the
//! upstream opaque grounds and draw no layer: a near-black wallpaper under a
//! light UI would only muddy it.
//!
//! The source art is small (728x471, upscaled to 2184x1413), so it reads as a
//! soft backdrop rather than a sharp photo; the scrim keeps text readable
//! over its one bright area.

use std::sync::OnceLock;

use rune::{Color, El, Pixels, SurfaceFit, Transition, el};

const PNG: &[u8] = include_bytes!("../../../assets/manoocode/background.png");

/// Decoded once, on first dark-theme frame; `None` if the embedded PNG ever
/// fails to decode, in which case the window keeps its plain ground.
fn pixels() -> Option<&'static Pixels> {
    static PIXELS: OnceLock<Option<Pixels>> = OnceLock::new();
    PIXELS
        .get_or_init(|| {
            let img = rune::image::png_rgba8(PNG).ok()?;
            let (w, h) = img.dimensions();
            if w == 0 || h == 0 {
                return None;
            }
            Some(Pixels::from_rgba(w, h, img.into_raw()))
        })
        .as_ref()
}

/// The full-window background layer, or an inert empty element in light
/// themes. Never takes input or focus: it sits behind the shell.
pub(super) fn layer(dark: bool) -> El {
    let base = el()
        .key("manoocode-background")
        .a11y_hidden()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .transition(Transition::none());
    if !dark {
        return base;
    }
    match pixels() {
        Some(px) => base.pixels_fit(px, SurfaceFit::Fill).child(
            el()
                .key("manoocode-background-scrim")
                .a11y_hidden()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .fill(Color::BLACK.alpha(0.55))
                .transition(Transition::none()),
        ),
        None => base,
    }
}

/// A shell ground fill (`bg_base` panel, `bg_deep` sidebar/titlebar) washed
/// translucent in dark themes so the wallpaper shows through it; unchanged
/// in light themes, where no layer is drawn.
pub(super) fn wash(ground: Color, dark: bool, alpha: f32) -> Color {
    if dark { ground.alpha(alpha) } else { ground }
}

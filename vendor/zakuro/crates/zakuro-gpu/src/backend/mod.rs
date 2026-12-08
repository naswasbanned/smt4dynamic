//! presentation backends.

#[cfg(feature = "opengl")]
pub mod gl;
#[cfg(feature = "vulkan")]
pub mod vulkan;
#[cfg(feature = "vulkan")]
mod vulkan_overlay;

/// one screen's pixels, already converted to straight RGBA8, or where they
/// are on the GPU, for a presenter sharing the renderer's device.
pub struct ScreenImage<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
    pub gpu: Option<GpuScreen>,
}

impl ScreenImage<'_> {
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || (self.pixels.is_empty() && self.gpu.is_none())
    }
}

/// a screen's picture upright in an image of the renderer's, in the general
/// layout, which the Vulkan presenter draws straight from when the two share
/// a device.
#[derive(Debug, Clone, Copy)]
pub struct GpuScreen {
    #[cfg(feature = "vulkan")]
    pub(crate) view: ash::vk::ImageView,
    /// where the screen's pixels lie in the image, as texture coordinates,
    /// the corner and the size, then the corners inset by half a texel,
    /// which filtering keeps within.
    pub(crate) area: [f32; 4],
    pub(crate) bounds: [f32; 4],
}

/// what is drawn over the screens, a user interface, as textured triangles
/// in window pixels.
#[derive(Default)]
pub struct Overlay {
    /// textures to make or change before drawing.
    pub textures: Vec<OverlayTexture>,
    pub meshes: Vec<OverlayMesh>,
    /// textures that go away once this frame is drawn.
    pub free: Vec<u64>,
}

/// pixels for a texture of the overlay.
pub struct OverlayTexture {
    pub id: u64,
    /// where the pixels go in a texture that exists, none to make it anew at
    /// this size.
    pub offset: Option<[u32; 2]>,
    pub size: [u32; 2],
    /// RGBA, premultiplied by alpha, in sRGB.
    pub pixels: Vec<u8>,
    /// filtered when scaled, rather than nearest.
    pub linear: bool,
}

/// one corner of an overlay triangle.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct OverlayVertex {
    /// window pixels from the top left.
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// premultiplied sRGB.
    pub color: [u8; 4],
}

/// triangles of the overlay that share a texture and a clip.
pub struct OverlayMesh {
    pub texture: u64,
    /// the part of the window they may draw in, left, top, right, bottom.
    pub clip: [u32; 4],
    pub vertices: Vec<OverlayVertex>,
    pub indices: Vec<u32>,
}

/// where a screen goes in the window, in pixels from the top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// how the screens are arranged in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenLayout {
    /// the top screen over the bottom one, as on the console.
    #[default]
    Stacked,
    /// next to each other, the top screen on the left.
    SideBySide,
    /// the top screen alone.
    TopOnly,
    /// the bottom screen alone.
    BottomOnly,
    /// the top screen big, the bottom one small at its lower right.
    LargeTop,
    /// single-screen exploration: full top screen with a compact bottom PiP
    /// overlay in the lower-right corner (minimap + party HP/MP).
    OverlayExplore,
    /// single-screen battle: full top screen with a larger bottom HUD overlay
    /// in the lower-right corner (commands, skills, party status).
    OverlayBattle,
    /// single-screen menu/fusion: both screens fitted inside one widescreen
    /// frame with the bottom screen prioritized large on the right and top
    /// screen preview on the left.
    OverlayMenu,
}

/// how the screens' pixels are drawn when scaled to the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenFilter {
    /// blended between pixels.
    #[default]
    Smooth,
    /// whole pixels kept sharp and blended only where two meet, so that a
    /// screen scaled by an odd amount stays crisp without stairs.
    Sharp,
    /// every pixel a square of the nearest one.
    Pixels,
}

impl ScreenFilter {
    /// the number the present shaders know it by.
    pub(crate) fn mode(self) -> i32 {
        match self {
            ScreenFilter::Smooth => 0,
            ScreenFilter::Pixels => 1,
            ScreenFilter::Sharp => 2,
        }
    }
}

impl ScreenLayout {
    /// the size the screens take up together at the console's resolution,
    /// with the top screen top_width wide.
    pub fn size(self, top_width: f32) -> (u32, u32) {
        let (width, height) = self.size_f(top_width);
        (width.ceil() as u32, height as u32)
    }

    fn size_f(self, top_width: f32) -> (f32, f32) {
        match self {
            ScreenLayout::Stacked => (top_width.max(320.0), 480.0),
            ScreenLayout::SideBySide => (top_width + 320.0, 240.0),
            ScreenLayout::TopOnly => (top_width, 240.0),
            ScreenLayout::BottomOnly => (320.0, 240.0),
            ScreenLayout::LargeTop => (top_width + LARGE_TOP_BOTTOM.0 as f32, 240.0),
            ScreenLayout::OverlayExplore | ScreenLayout::OverlayBattle | ScreenLayout::OverlayMenu => (top_width, 240.0),
        }
    }
}

/// the top screen's width at the console's resolution, its own shape. a
/// wider one shows a game that a widescreen code makes draw a wider scene
/// into the same 400x240.
pub const TOP_WIDTH: f32 = 400.0;

/// the bottom screen's size next to the big top one, half the console's.
const LARGE_TOP_BOTTOM: (u32, u32) = (160, 120);

/// works out where the screens go inside a window, keeping the 3DS's
/// aspect ratio, or the top screen top_w wide, and centring them, scaled by
/// a whole number when integer asks and the window has room. a screen that
/// does not show has no place.
pub fn layout(window_width: u32, window_height: u32, arrangement: ScreenLayout, top_w: f32, integer: bool) -> (Option<Viewport>, Option<Viewport>) {
    let (total_width, total_height) = arrangement.size_f(top_w);

    let mut scale = (window_width as f32 / total_width).min(window_height as f32 / total_height);
    if integer && scale >= 1.0 {
        scale = scale.floor();
    }
    let mut offset_x = (window_width as f32 - total_width * scale) / 2.0;
    let mut offset_y = (window_height as f32 - total_height * scale) / 2.0;
    if integer {
        // whole pixels, or every texel would not get the same size
        offset_x = offset_x.floor();
        offset_y = offset_y.floor();
    }

    let top_w_px = top_w * scale;
    let top_h_px = 240.0 * scale;

    if arrangement == ScreenLayout::OverlayMenu {
        // Fit both screens inside the single widescreen frame (top_w_px x top_h_px),
        // prioritizing the bottom screen (interactive menus/fusion/shop) on the right
        // and keeping the top screen (artwork/stats) on the left.
        let gap = (top_w_px * 0.015).max(4.0);
        let usable_w = (top_w_px - gap * 3.0).max(1.0);
        let bottom_max_w = usable_w * 0.56;
        let top_max_w = usable_w * 0.44;
        let max_h = top_h_px * 0.96;

        let bottom_scale = (bottom_max_w / 320.0).min(max_h / 240.0);
        let bw = 320.0 * bottom_scale;
        let bh = 240.0 * bottom_scale;

        let top_scale = (top_max_w / top_w).min(max_h / 240.0);
        let tw = top_w * top_scale;
        let th = 240.0 * top_scale;

        let group_w = tw + gap + bw;
        let start_x = offset_x + (top_w_px - group_w) / 2.0;

        let top = Some(Viewport {
            x: start_x,
            y: offset_y + (top_h_px - th) / 2.0,
            width: tw,
            height: th,
        });
        let bottom = Some(Viewport {
            x: start_x + tw + gap,
            y: offset_y + (top_h_px - bh) / 2.0,
            width: bw,
            height: bh,
        });
        return (top, bottom);
    }

    let top = (arrangement != ScreenLayout::BottomOnly).then_some(Viewport {
        x: offset_x,
        y: offset_y,
        width: top_w_px,
        height: top_h_px,
    });
    let bottom = match arrangement {
        // the bottom screen is narrower, so it is centered under the top one.
        ScreenLayout::Stacked => Some(Viewport {
            x: offset_x + (total_width - 320.0) / 2.0 * scale,
            y: offset_y + 240.0 * scale,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
        ScreenLayout::SideBySide => Some(Viewport {
            x: offset_x + top_w * scale,
            y: offset_y,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
        ScreenLayout::LargeTop => {
            // half the top screen's scale, a whole number of it when the
            // screens are scaled by whole numbers
            let half = (LARGE_TOP_BOTTOM.0 as f32 / 320.0) * scale;
            let small = if integer && half >= 1.0 { half.floor() } else { half };
            Some(Viewport {
                x: offset_x + top_w * scale,
                y: offset_y + 240.0 * scale - 240.0 * small,
                width: 320.0 * small,
                height: 240.0 * small,
            })
        }
        ScreenLayout::OverlayExplore | ScreenLayout::OverlayBattle => {
            let height_ratio = if arrangement == ScreenLayout::OverlayExplore { 0.34 } else { 0.39 };
            let max_w_ratio = if arrangement == ScreenLayout::OverlayExplore { 0.30 } else { 0.34 };
            let bh = top_h_px * height_ratio;
            let bw = (bh * (320.0 / 240.0)).min(top_w_px * max_w_ratio);
            let bh = bw * (240.0 / 320.0);
            let pad = (top_h_px * 0.018).max(4.0);
            if arrangement == ScreenLayout::OverlayExplore {
                Some(Viewport {
                    x: offset_x + top_w_px - bw - pad,
                    y: offset_y + top_h_px * 0.24,
                    width: bw,
                    height: bh,
                })
            } else {
                Some(Viewport {
                    x: offset_x + pad,
                    y: offset_y + top_h_px - bh - pad,
                    width: bw,
                    height: bh,
                })
            }
        }
        ScreenLayout::OverlayMenu => unreachable!(),
        ScreenLayout::TopOnly => None,
        ScreenLayout::BottomOnly => Some(Viewport {
            x: offset_x,
            y: offset_y,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
    };
    (top, bottom)
}

/// how the top screen's two pictures, one for each eye, are shown when the
/// title draws in 3D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StereoMode {
    /// the left eye's picture alone, as with the 3D slider down.
    #[default]
    Off,
    /// the eyes mixed into red for the left one and cyan for the right, for
    /// glasses of those colors.
    Anaglyph,
    /// each eye in its half of the window, for 3D TVs and headsets.
    SideBySide,
    /// the same squeezed to half width, which a 3D TV stretches back.
    HalfSideBySide,
    /// the eyes on alternate rows of the window, for passive 3D monitors.
    Interlaced,
}

/// the 3D a presenter shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stereo {
    pub mode: StereoMode,
    /// the right eye's picture where the left one's goes, for viewing cross
    /// eyed, glasses worn the other way round or rows counted the other way.
    pub swap: bool,
}

/// which picture a place in the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// the top screen, as the left eye sees it.
    Top,
    /// the top screen as the right eye sees it.
    Right,
    Bottom,
    /// the top screen's two pictures mixed the way the stereo mode does.
    Both,
}

/// Normalized sub-rectangle inside a screen's texture (0.0..1.0): [u, v, width, height].
pub type UvRect = [f32; 4];

/// The whole screen texture without cropping.
pub const FULL_UV: UvRect = [0.0, 0.0, 1.0, 1.0];

/// One screen (or cropped slice of a screen) to draw into the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenDraw {
    pub viewport: Viewport,
    pub shown: Shown,
    pub uv: UvRect,
    /// Base opacity (1.0 = solid).
    pub opacity: f32,
    /// Smart Dark-Fade strength (0.0 = uniform opacity, 0.0..1.0 = dark pixels fade toward `opacity * (1.0 - dark_fade)`).
    pub dark_fade: f32,
}

impl ScreenDraw {
    pub fn solid(viewport: Viewport, shown: Shown) -> ScreenDraw {
        ScreenDraw { viewport, shown, uv: FULL_UV, opacity: 1.0, dark_fade: 0.0 }
    }
}

/// Dynamic per-frame single-screen layout override, aspect-ratio independent
/// (works accurately at 5:3, 16:9, and 21:9 without stretching either screen).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicScreen {
    /// [x, y, max_width, max_height] in normalized 0..1 coordinates of the window's
    /// top-screen frame. The top screen fits inside this box preserving its aspect ratio.
    pub top: [f32; 4],
    /// Whether the whole (unsplit) 4:3 bottom screen is visible.
    pub bottom_visible: bool,
    /// Horizontal anchor within the available travel (0.0 = left edge, 0.5 = center, 1.0 = right edge).
    pub bottom_x: f32,
    /// Vertical anchor within the available travel (0.0 = top edge, 0.5 = center, 1.0 = bottom edge).
    pub bottom_y: f32,
    /// Desired bottom-screen height as a fraction of the top-screen frame height (0..1).
    pub bottom_h: f32,
    /// Maximum bottom-screen width as a fraction of the top-screen frame width (0..1).
    pub bottom_max_w: f32,
    /// Opacity of the bottom screen (0.0 = hidden, 1.0 = solid).
    pub bottom_opacity: f32,
    /// Smart Dark-Fade strength for the bottom screen (0.0 = uniform, 0.0..1.0 = fade dark BG + auto-hide pure black).
    pub bottom_dark_fade: f32,
}

/// Computes all screen draws for a frame, supporting either a smooth dynamic
/// single-screen layout (driven by game RAM state) or static presets.
pub fn place_slices(
    window_width: u32,
    window_height: u32,
    arrangement: ScreenLayout,
    top_width: f32,
    integer: bool,
    stereo: Stereo,
    right: bool,
    dynamic: Option<DynamicScreen>,
) -> Vec<ScreenDraw> {
    if let Some(d) = dynamic {
        if stereo.mode == StereoMode::Off {
            let (base_opt, _) = layout(window_width, window_height, ScreenLayout::TopOnly, top_width, integer);
            let Some(base) = base_opt else { return Vec::new() };

            // Fit top screen inside d.top box preserving base's exact aspect ratio (5:3, 16:9, or 21:9)
            let box_x = base.x + d.top[0] * base.width;
            let box_y = base.y + d.top[1] * base.height;
            let box_w = (d.top[2] * base.width).max(1.0);
            let box_h = (d.top[3] * base.height).max(1.0);
            let top_scale = (box_w / base.width).min(box_h / base.height);
            let tw = (base.width * top_scale).max(1.0);
            let th = (base.height * top_scale).max(1.0);
            let top_vp = Viewport {
                x: box_x + (box_w - tw) * 0.5,
                y: box_y + (box_h - th) * 0.5,
                width: tw,
                height: th,
            };

            let mut draws = vec![ScreenDraw::solid(top_vp, Shown::Top)];
            if d.bottom_visible && d.bottom_opacity > 0.01 {
                // Always compute exact 4:3 (320:240) bottom screen dimensions from real pixel size
                let mut bh = (base.height * d.bottom_h).max(1.0);
                let mut bw = bh * (320.0 / 240.0);
                let max_bw = (base.width * d.bottom_max_w).max(1.0);
                if bw > max_bw {
                    bw = max_bw;
                    bh = (bw * (240.0 / 320.0)).max(1.0);
                }
                let pad_x = (base.width * 0.012).max(4.0);
                let pad_y = (base.height * 0.016).max(4.0);
                let avail_x = (base.width - bw - pad_x * 2.0).max(0.0);
                let avail_y = (base.height - bh - pad_y * 2.0).max(0.0);
                let bottom_vp = Viewport {
                    x: base.x + pad_x + d.bottom_x.clamp(0.0, 1.0) * avail_x,
                    y: base.y + pad_y + d.bottom_y.clamp(0.0, 1.0) * avail_y,
                    width: bw,
                    height: bh,
                };
                draws.push(ScreenDraw {
                    viewport: bottom_vp,
                    shown: Shown::Bottom,
                    uv: FULL_UV,
                    opacity: d.bottom_opacity.clamp(0.0, 1.0),
                    dark_fade: d.bottom_dark_fade.clamp(0.0, 1.0),
                });
            }
            return draws;
        }
    }

    if matches!(arrangement, ScreenLayout::OverlayExplore | ScreenLayout::OverlayBattle)
        && stereo.mode == StereoMode::Off
    {
        let (top_opt, _) = layout(window_width, window_height, ScreenLayout::TopOnly, top_width, integer);
        let Some(top) = top_opt else { return Vec::new() };
        let pad = (top.height * 0.018).max(4.0);
        let mut draws = vec![ScreenDraw::solid(top, Shown::Top)];

        let fit_4x3 = |target_h_ratio: f32, max_w_ratio: f32| -> (f32, f32) {
            let aspect = 320.0 / 240.0;
            let mut h = top.height * target_h_ratio;
            let mut w = h * aspect;
            let max_w = top.width * max_w_ratio;
            if w > max_w {
                w = max_w;
                h = w / aspect;
            }
            (w, h)
        };

        if arrangement == ScreenLayout::OverlayExplore {
            // Explore / Dialogue: whole 4:3 bottom screen at Right-Center
            // (well above bottom chat/choice box)
            let (bw, bh) = fit_4x3(0.34, 0.30);
            draws.push(ScreenDraw {
                viewport: Viewport {
                    x: top.x + top.width - bw - pad,
                    y: top.y + top.height * 0.24,
                    width: bw,
                    height: bh,
                },
                shown: Shown::Bottom,
                uv: FULL_UV,
                opacity: 0.88,
                dark_fade: 0.55,
            });
        } else {
            // Battle: whole 4:3 bottom screen at Bottom-Left empty spot
            let (bw, bh) = fit_4x3(0.39, 0.34);
            draws.push(ScreenDraw {
                viewport: Viewport {
                    x: top.x + pad,
                    y: top.y + top.height - bh - pad,
                    width: bw,
                    height: bh,
                },
                shown: Shown::Bottom,
                uv: FULL_UV,
                opacity: 0.94,
                dark_fade: 0.42,
            });
        }
        return draws;
    }

    place(window_width, window_height, arrangement, top_width, integer, stereo, right)
        .into_iter()
        .map(|(viewport, shown)| ScreenDraw::solid(viewport, shown))
        .collect()
}

/// Maps a window pointer position (cursor_x, cursor_y) to 3DS bottom-screen
/// touch coordinates (0..320, 0..240), accounting for dynamic overlays.
pub fn touch_point(
    window_width: u32,
    window_height: u32,
    arrangement: ScreenLayout,
    top_width: f32,
    integer: bool,
    dynamic: Option<DynamicScreen>,
    cursor_x: f32,
    cursor_y: f32,
) -> Option<(u16, u16)> {
    let draws = place_slices(window_width, window_height, arrangement, top_width, integer, Stereo::default(), false, dynamic);
    for draw in draws.into_iter().rev() {
        if draw.shown != Shown::Bottom || draw.opacity < 0.05 {
            continue;
        }
        let vp = draw.viewport;
        let x = cursor_x - vp.x;
        let y = cursor_y - vp.y;
        if x >= 0.0 && y >= 0.0 && x < vp.width && y < vp.height {
            let u = draw.uv[0] + (x / vp.width) * draw.uv[2];
            let v = draw.uv[1] + (y / vp.height) * draw.uv[3];
            let tx = (u * 320.0).clamp(0.0, 319.0) as u16;
            let ty = (v * 240.0).clamp(0.0, 239.0) as u16;
            return Some((tx, ty));
        }
    }
    None
}

/// the screens a frame draws, where and from which picture. the 3D shows
/// when the title drew a picture for the right eye, side by side shows the
/// left one's twice otherwise, so a 3D TV keeps its halves.
pub fn place(window_width: u32, window_height: u32, arrangement: ScreenLayout, top_width: f32, integer: bool, stereo: Stereo, right: bool) -> Vec<(Viewport, Shown)> {
    let screens = |(top, bottom): (Option<Viewport>, Option<Viewport>), eye: Shown| {
        top.map(|viewport| (viewport, eye)).into_iter().chain(bottom.map(|viewport| (viewport, Shown::Bottom)))
    };
    let (first, second) = match (right, stereo.swap) {
        (false, _) => (Shown::Top, Shown::Top),
        (true, false) => (Shown::Top, Shown::Right),
        (true, true) => (Shown::Right, Shown::Top),
    };
    match stereo.mode {
        StereoMode::Off => screens(layout(window_width, window_height, arrangement, top_width, integer), Shown::Top).collect(),
        StereoMode::Anaglyph | StereoMode::Interlaced => {
            let top = if right { Shown::Both } else { Shown::Top };
            screens(layout(window_width, window_height, arrangement, top_width, integer), top).collect()
        }
        StereoMode::SideBySide => {
            // each half a window of its own
            let half = window_width / 2;
            let places = layout(half, window_height, arrangement, top_width, integer);
            let moved = |(viewport, shown): (Viewport, Shown)| (Viewport { x: viewport.x + half as f32, ..viewport }, shown);
            screens(places, first).chain(screens(places, second).map(moved)).collect()
        }
        StereoMode::HalfSideBySide => {
            // the whole window's places, squeezed into each half
            let places = layout(window_width, window_height, arrangement, top_width, integer);
            let half = window_width as f32 / 2.0;
            let squeezed = |by: f32| move |(viewport, shown): (Viewport, Shown)| {
                (Viewport { x: viewport.x / 2.0 + by, width: viewport.width / 2.0, ..viewport }, shown)
            };
            screens(places, first).map(squeezed(0.0)).chain(screens(places, second).map(squeezed(half))).collect()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PresentError {
    #[error("{0}")]
    Backend(String),
    #[error("the swapchain is out of date and was recreated")]
    OutOfDate,
}

pub trait Presenter {
    fn name(&self) -> &'static str;

    /// draws both screens into the window, and the overlay over them. right
    /// is the top screen's picture for the right eye, empty when the title
    /// draws no 3D or none is shown.
    fn present(
        &mut self,
        top: ScreenImage<'_>,
        bottom: ScreenImage<'_>,
        right: ScreenImage<'_>,
        overlay: &Overlay,
    ) -> Result<(), PresentError>;

    /// the window changed size.
    fn resize(&mut self, width: u32, height: u32);

    /// how the screens are arranged from the next frame on.
    fn set_layout(&mut self, arrangement: ScreenLayout);

    /// optional smooth dynamic single-screen layout override.
    fn set_dynamic(&mut self, _dynamic: Option<DynamicScreen>) {}

    /// when true and stereo is Off, blends `top` and `right` 50/50 for 120 FPS sub-frames.
    fn set_subframe_blend(&mut self, _on: bool) {}

    /// how wide the top screen shows, TOP_WIDTH for the console's shape.
    fn set_top_width(&mut self, width: f32);

    /// how the screens are filtered, and whether they are scaled by whole
    /// numbers, from the next frame on.
    fn set_scaling(&mut self, filter: ScreenFilter, integer: bool);

    /// how the 3D shows from the next frame on.
    fn set_stereo(&mut self, stereo: Stereo);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_keeps_the_aspect_ratio_and_centers() {
        // a window exactly 400x480 needs no scaling or offset.
        let (top, bottom) = layout(400, 480, ScreenLayout::Stacked, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!(top.x, 0.0);
        assert_eq!(top.y, 0.0);
        assert_eq!(top.width, 400.0);
        assert_eq!(bottom.y, 240.0);
        assert_eq!(bottom.x, 40.0);
        assert_eq!(bottom.width, 320.0);

        // doubling both dimensions doubles the scale.
        let top = layout(800, 960, ScreenLayout::Stacked, TOP_WIDTH, false).0.unwrap();
        assert_eq!(top.width, 800.0);
        assert_eq!(top.height, 480.0);

        // a window that is too wide letterboxes horizontally.
        let top = layout(1000, 480, ScreenLayout::Stacked, TOP_WIDTH, false).0.unwrap();
        assert_eq!(top.width, 400.0);
        assert_eq!(top.x, 300.0);
    }

    #[test]
    fn the_other_layouts_place_the_screens_their_way() {
        // side by side, the bottom screen starts where the top one ends
        let (top, bottom) = layout(1440, 480, ScreenLayout::SideBySide, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.y, top.width), (0.0, 0.0, 800.0));
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (800.0, 0.0, 640.0, 480.0));

        // the top screen alone fills a window of its shape, and a taller
        // one centers it
        let (top, bottom) = layout(800, 960, ScreenLayout::TopOnly, TOP_WIDTH, false);
        assert!(bottom.is_none());
        let top = top.unwrap();
        assert_eq!((top.x, top.y, top.width, top.height), (0.0, 240.0, 800.0, 480.0));

        // and so does the bottom screen alone, a wider window centering it
        let (top, bottom) = layout(800, 480, ScreenLayout::BottomOnly, TOP_WIDTH, false);
        assert!(top.is_none());
        let bottom = bottom.unwrap();
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (80.0, 0.0, 640.0, 480.0));
    }

    #[test]
    fn the_large_top_screen_takes_most_of_the_window() {
        // the bottom screen at half size sits at the top one's lower right
        let (top, bottom) = layout(1120, 480, ScreenLayout::LargeTop, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.y, top.width, top.height), (0.0, 0.0, 800.0, 480.0));
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (800.0, 240.0, 320.0, 240.0));
    }

    /// a wider top screen fills a window of its shape, and the screens
    /// around it move over to make room.
    #[test]
    fn a_wider_top_screen_takes_its_shape() {
        let wide = 240.0 * 16.0 / 9.0;
        let (top, _) = layout(1920, 1080, ScreenLayout::TopOnly, wide, false);
        let top = top.unwrap();
        assert_eq!((top.x, top.y, top.width.round(), top.height), (0.0, 0.0, 1920.0, 1080.0));

        // stacked, the bottom screen stays centered under it
        let (top, bottom) = layout(560, 480, ScreenLayout::Stacked, 560.0, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.width), (0.0, 560.0));
        assert_eq!((bottom.x, bottom.width), (120.0, 320.0));

        // side by side, it starts where the top screen ends
        let (_, bottom) = layout(880, 240, ScreenLayout::SideBySide, 560.0, false);
        assert_eq!(bottom.unwrap().x, 560.0);
        assert_eq!(ScreenLayout::TopOnly.size(wide), (427, 240));
    }

    /// the screens each stereo mode draws, from which picture and where.
    #[test]
    fn the_stereo_modes_place_the_eyes() {
        let on = |mode| Stereo { mode, swap: false };
        let shown = |places: &[(Viewport, Shown)]| places.iter().map(|(_, shown)| *shown).collect::<Vec<_>>();
        let at = |places: &[(Viewport, Shown)], index: usize| {
            let viewport = places[index].0;
            (viewport.x, viewport.y, viewport.width, viewport.height)
        };

        // off, or a title drawing no 3D, the screens as ever
        let off = place(400, 480, ScreenLayout::Stacked, TOP_WIDTH, false, on(StereoMode::Off), true);
        assert_eq!(shown(&off), [Shown::Top, Shown::Bottom]);
        let flat = place(400, 480, ScreenLayout::Stacked, TOP_WIDTH, false, on(StereoMode::Anaglyph), false);
        assert_eq!(shown(&flat), [Shown::Top, Shown::Bottom]);

        // red and cyan or rows, both pictures where the top screen goes
        let mixed = place(400, 480, ScreenLayout::Stacked, TOP_WIDTH, false, on(StereoMode::Interlaced), true);
        assert_eq!(shown(&mixed), [Shown::Both, Shown::Bottom]);
        assert_eq!(at(&mixed, 0), (0.0, 0.0, 400.0, 240.0));

        // side by side, each half a window of its own
        let halves = place(800, 480, ScreenLayout::Stacked, TOP_WIDTH, false, on(StereoMode::SideBySide), true);
        assert_eq!(shown(&halves), [Shown::Top, Shown::Bottom, Shown::Right, Shown::Bottom]);
        assert_eq!(at(&halves, 0), (0.0, 0.0, 400.0, 240.0));
        assert_eq!(at(&halves, 2), (400.0, 0.0, 400.0, 240.0));
        assert_eq!(at(&halves, 3), (440.0, 240.0, 320.0, 240.0));

        // squeezed, the whole window's places at half width in each half
        let squeezed = place(800, 480, ScreenLayout::Stacked, TOP_WIDTH, false, on(StereoMode::HalfSideBySide), true);
        assert_eq!(shown(&squeezed), [Shown::Top, Shown::Bottom, Shown::Right, Shown::Bottom]);
        assert_eq!(at(&squeezed, 0), (100.0, 0.0, 200.0, 240.0));
        assert_eq!(at(&squeezed, 1), (120.0, 240.0, 160.0, 240.0));
        assert_eq!(at(&squeezed, 2), (500.0, 0.0, 200.0, 240.0));

        // swapped, the right eye on the left, and with no 3D drawn both
        // halves the left eye's
        let swapped = place(800, 480, ScreenLayout::Stacked, TOP_WIDTH, false, Stereo { mode: StereoMode::SideBySide, swap: true }, true);
        assert_eq!(shown(&swapped), [Shown::Right, Shown::Bottom, Shown::Top, Shown::Bottom]);
        let flat = place(800, 480, ScreenLayout::TopOnly, TOP_WIDTH, false, on(StereoMode::SideBySide), false);
        assert_eq!(shown(&flat), [Shown::Top, Shown::Top]);
    }

    #[test]
    fn integer_scaling_keeps_whole_multiples() {
        // 2.5 times fits, 2 is used, and the rest is border
        let top = layout(1000, 1200, ScreenLayout::Stacked, TOP_WIDTH, true).0.unwrap();
        assert_eq!((top.width, top.height), (800.0, 480.0));
        assert_eq!((top.x, top.y), (100.0, 120.0));
        // a window smaller than the console's screens still shows them whole
        let top = layout(200, 240, ScreenLayout::Stacked, TOP_WIDTH, true).0.unwrap();
        assert_eq!(top.width, 200.0);
        // an odd window puts the screens on whole pixels
        let (top, bottom) = layout(1001, 961, ScreenLayout::Stacked, TOP_WIDTH, true);
        assert_eq!((top.unwrap().x, top.unwrap().y), (100.0, 0.0));
        assert_eq!(bottom.unwrap().x, 180.0);
        // the small bottom screen of the big top layout keeps a whole scale
        let (top, bottom) = layout(1680, 720, ScreenLayout::LargeTop, TOP_WIDTH, true);
        assert_eq!(top.unwrap().width, 1200.0);
        assert_eq!((bottom.unwrap().width, bottom.unwrap().height), (320.0, 240.0));
    }

    #[test]
    fn dynamic_screen_keeps_exact_aspect_and_no_menu_overlap() {
        let menu = DynamicScreen {
            top: [0.012, 0.04, 0.42, 0.92],
            bottom_visible: true,
            bottom_x: 1.0,
            bottom_y: 0.50,
            bottom_h: 0.78,
            bottom_max_w: 0.54,
            bottom_opacity: 1.0,
            bottom_dark_fade: 0.0,
        };
        for (w, h, top_w) in [(800u32, 480u32, 400.0f32), (1920, 1080, 240.0 * 16.0 / 9.0), (2520, 1080, 560.0)] {
            let draws = place_slices(w, h, ScreenLayout::TopOnly, top_w, false, Stereo::default(), false, Some(menu));
            assert_eq!(draws.len(), 2);
            let top = draws[0].viewport;
            let bot = draws[1].viewport;
            // Top preserves exact top_w/240 aspect ratio
            let top_aspect = top.width / top.height;
            assert!((top_aspect - top_w / 240.0).abs() < 0.02, "top aspect mismatch: {top_aspect}");
            // Bottom preserves exact 4:3 aspect ratio
            let bot_aspect = bot.width / bot.height;
            assert!((bot_aspect - 4.0 / 3.0).abs() < 0.02, "bottom aspect mismatch: {bot_aspect}");
            // Zero overlap between top and bottom in Menu mode
            assert!(top.x + top.width <= bot.x + 0.5, "menu overlap at {w}x{h}");
        }
    }
}

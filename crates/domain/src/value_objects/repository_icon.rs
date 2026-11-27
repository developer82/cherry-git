//! The repository icon: its file at the repository root and how a chosen
//! image is framed (zoomed and panned) inside the round icon.

/// File name of a repository's icon, at the root of its working tree.
pub const REPOSITORY_ICON_FILE_NAME: &str = "icon.gitcherry.png";

/// Width and height, in pixels, of a saved repository icon. Large enough to
/// stay sharp in the sidebar on high-density displays, small enough to load
/// instantly and to keep the committed file small.
pub const REPOSITORY_ICON_SIZE: u32 = 128;

/// Largest zoom factor of the framing (1 is "cover": the image's shorter
/// side fills the circle).
pub const MAX_ICON_ZOOM: f64 = 8.0;

/// A square region of the source image, in source pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropRect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width and height.
    pub side: u32,
}

/// Where the source image lies relative to the square viewport around the
/// circle, in viewport widths (0..1 is the viewport). The image usually
/// extends past the viewport, so `x` and `y` are zero or negative.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconView {
    /// Left edge of the image.
    pub x: f64,
    /// Top edge of the image.
    pub y: f64,
    /// Width of the image.
    pub width: f64,
    /// Height of the image.
    pub height: f64,
}

/// How an image is framed inside the round icon.
///
/// The visible part is a square of the source (the circle's bounding box).
/// At zoom 1 its side is the image's shorter side; zooming in shrinks it.
/// The square never leaves the image, so the circle never shows empty space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconFraming {
    width: f64,
    height: f64,
    zoom: f64,
    center_x: f64,
    center_y: f64,
}

impl IconFraming {
    /// Centered, unzoomed framing of a `width` × `height` image, or `None`
    /// if a dimension is zero.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let (width, height) = (f64::from(width), f64::from(height));
        Some(Self {
            width,
            height,
            zoom: 1.0,
            center_x: width / 2.0,
            center_y: height / 2.0,
        })
    }

    /// The zoom factor, from 1 to [`max_zoom`](Self::max_zoom).
    #[must_use]
    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    /// The largest zoom for this image: [`MAX_ICON_ZOOM`], or less for tiny
    /// images so the visible square stays at least one pixel.
    #[must_use]
    pub fn max_zoom(&self) -> f64 {
        self.shorter_side().clamp(1.0, MAX_ICON_ZOOM)
    }

    fn shorter_side(&self) -> f64 {
        self.width.min(self.height)
    }

    /// Side of the visible square, in source pixels.
    fn side(&self) -> f64 {
        self.shorter_side() / self.zoom
    }

    /// Back to centered and unzoomed.
    pub fn reset(&mut self) {
        self.zoom = 1.0;
        self.center_x = self.width / 2.0;
        self.center_y = self.height / 2.0;
    }

    /// Moves the image by `dx`, `dy` viewport widths (positive: right and
    /// down), as far as the image allows.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let side = self.side();
        self.center_x -= dx * side;
        self.center_y -= dy * side;
        self.clamp_center();
    }

    /// Zooms to `zoom` (clamped) keeping the image point under the viewport
    /// point (`anchor_x`, `anchor_y`), in viewport widths, where it is.
    pub fn zoom_to(&mut self, zoom: f64, anchor_x: f64, anchor_y: f64) {
        if !zoom.is_finite() || !anchor_x.is_finite() || !anchor_y.is_finite() {
            return;
        }
        let anchor_x = anchor_x.clamp(0.0, 1.0);
        let anchor_y = anchor_y.clamp(0.0, 1.0);
        let side = self.side();
        let point_x = self.center_x - side / 2.0 + anchor_x * side;
        let point_y = self.center_y - side / 2.0 + anchor_y * side;
        self.zoom = zoom.clamp(1.0, self.max_zoom());
        let side = self.side();
        self.center_x = point_x + side / 2.0 - anchor_x * side;
        self.center_y = point_y + side / 2.0 - anchor_y * side;
        self.clamp_center();
    }

    fn clamp_center(&mut self) {
        let half = self.side() / 2.0;
        self.center_x = self.center_x.clamp(half, self.width - half);
        self.center_y = self.center_y.clamp(half, self.height - half);
    }

    /// The image's position relative to the viewport.
    #[must_use]
    pub fn view(&self) -> IconView {
        let side = self.side();
        IconView {
            x: -(self.center_x - side / 2.0) / side,
            y: -(self.center_y - side / 2.0) / side,
            width: self.width / side,
            height: self.height / side,
        }
    }

    /// The visible square in whole source pixels, inside the image.
    #[must_use]
    pub fn crop(&self) -> CropRect {
        // Values are within the image's u32 dimensions, so the casts are
        // exact after rounding and clamping.
        let max_side = self.shorter_side();
        let side = self.side().round().clamp(1.0, max_side);
        let x = (self.center_x - side / 2.0)
            .round()
            .clamp(0.0, self.width - side);
        let y = (self.center_y - side / 2.0)
            .round()
            .clamp(0.0, self.height - side);
        CropRect {
            x: to_pixels(x),
            y: to_pixels(y),
            side: to_pixels(side),
        }
    }
}

/// A rounded pixel count; callers clamp it to the image's `u32` dimensions
/// first, so the cast is exact.
fn to_pixels(value: f64) -> u32 {
    value as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn empty_images_cannot_be_framed() {
        assert!(IconFraming::new(0, 10).is_none());
        assert!(IconFraming::new(10, 0).is_none());
    }

    #[test]
    fn landscape_images_cover_the_circle_centered() {
        let framing = IconFraming::new(400, 200).expect("framing");
        assert_eq!(
            framing.crop(),
            CropRect {
                x: 100,
                y: 0,
                side: 200
            }
        );
        let view = framing.view();
        assert!(close(view.x, -0.5));
        assert!(close(view.y, 0.0));
        assert!(close(view.width, 2.0));
        assert!(close(view.height, 1.0));
    }

    #[test]
    fn portrait_and_square_images_are_centered() {
        let portrait = IconFraming::new(100, 300).expect("framing");
        assert_eq!(
            portrait.crop(),
            CropRect {
                x: 0,
                y: 100,
                side: 100
            }
        );
        let square = IconFraming::new(50, 50).expect("framing");
        assert_eq!(
            square.crop(),
            CropRect {
                x: 0,
                y: 0,
                side: 50
            }
        );
    }

    #[test]
    fn panning_moves_the_image_and_stops_at_its_edges() {
        let mut framing = IconFraming::new(400, 200).expect("framing");
        // Drag right by a quarter viewport: the crop moves left 50 px.
        framing.pan(0.25, 0.0);
        assert_eq!(framing.crop().x, 50);
        // Far past the edge: stops at the left edge.
        framing.pan(10.0, 10.0);
        assert_eq!(
            framing.crop(),
            CropRect {
                x: 0,
                y: 0,
                side: 200
            }
        );
        framing.pan(-10.0, -10.0);
        assert_eq!(framing.crop().x, 200);
        let view = framing.view();
        assert!(close(view.x + view.width, 1.0));
    }

    #[test]
    fn non_finite_input_is_ignored() {
        let mut framing = IconFraming::new(400, 200).expect("framing");
        let before = framing;
        framing.pan(f64::NAN, 0.0);
        framing.zoom_to(f64::INFINITY, 0.5, 0.5);
        framing.zoom_to(2.0, f64::NAN, 0.5);
        assert_eq!(framing, before);
    }

    #[test]
    fn zoom_is_clamped_and_keeps_the_anchor_in_place() {
        let mut framing = IconFraming::new(400, 400).expect("framing");
        framing.zoom_to(2.0, 0.5, 0.5);
        assert!(close(framing.zoom(), 2.0));
        assert_eq!(
            framing.crop(),
            CropRect {
                x: 100,
                y: 100,
                side: 200
            }
        );
        // Zoom around the top-left corner: that point stays put.
        let mut corner = IconFraming::new(400, 400).expect("framing");
        corner.zoom_to(4.0, 0.0, 0.0);
        assert_eq!(
            corner.crop(),
            CropRect {
                x: 0,
                y: 0,
                side: 100
            }
        );
        framing.zoom_to(100.0, 0.5, 0.5);
        assert!(close(framing.zoom(), MAX_ICON_ZOOM));
        framing.zoom_to(0.1, 0.5, 0.5);
        assert!(close(framing.zoom(), 1.0));
    }

    #[test]
    fn zooming_out_near_an_edge_pulls_the_image_back_in() {
        let mut framing = IconFraming::new(400, 400).expect("framing");
        framing.zoom_to(4.0, 1.0, 1.0);
        assert_eq!(framing.crop().x, 300);
        framing.zoom_to(1.0, 0.0, 0.0);
        assert_eq!(
            framing.crop(),
            CropRect {
                x: 0,
                y: 0,
                side: 400
            }
        );
    }

    #[test]
    fn tiny_images_limit_the_zoom() {
        let mut framing = IconFraming::new(3, 5).expect("framing");
        assert!(close(framing.max_zoom(), 3.0));
        framing.zoom_to(8.0, 0.5, 0.5);
        assert_eq!(framing.crop().side, 1);
        let one = IconFraming::new(1, 1).expect("framing");
        assert!(close(one.max_zoom(), 1.0));
    }

    #[test]
    fn reset_restores_the_centered_framing() {
        let mut framing = IconFraming::new(400, 200).expect("framing");
        framing.zoom_to(3.0, 0.1, 0.9);
        framing.pan(0.3, -0.2);
        framing.reset();
        assert_eq!(framing, IconFraming::new(400, 200).expect("framing"));
    }
}

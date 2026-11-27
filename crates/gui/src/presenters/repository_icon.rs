//! The repository icon editor: framing to view model, and wheel zooming.

use cherry_git_domain::IconFraming;

use crate::view_models::IconEditorView;

/// How fast the wheel zooms: the zoom multiplies by `e` per this many
/// wheel pixels. One notch (about 60 px) zooms by about 13%.
const WHEEL_PIXELS_PER_E: f64 = 500.0;

/// The editor view of `framing`.
#[must_use]
pub fn present_icon_editor(framing: &IconFraming) -> IconEditorView {
    let view = framing.view();
    // Narrowing to Slint's `float` (f32) is intended: values are small.
    IconEditorView {
        x: view.x as f32,
        y: view.y as f32,
        width: view.width as f32,
        height: view.height as f32,
        zoom: framing.zoom() as f32,
        max_zoom: framing.max_zoom() as f32,
    }
}

/// The zoom after `steps` wheel pixels (positive: in) from `zoom`. The
/// framing clamps the result.
#[must_use]
pub fn zoom_after_wheel(zoom: f64, steps: f64) -> f64 {
    if steps.is_finite() {
        zoom * (steps / WHEEL_PIXELS_PER_E).exp()
    } else {
        zoom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_follow_the_framing() {
        let mut framing = IconFraming::new(400, 200).expect("framing");
        let view = present_icon_editor(&framing);
        assert_eq!(
            view,
            IconEditorView {
                x: -0.5,
                y: 0.0,
                width: 2.0,
                height: 1.0,
                zoom: 1.0,
                max_zoom: 8.0,
            }
        );
        framing.zoom_to(2.0, 0.5, 0.5);
        let view = present_icon_editor(&framing);
        assert_eq!((view.width, view.height, view.zoom), (4.0, 2.0, 2.0));
    }

    #[test]
    fn the_wheel_zooms_in_and_out_smoothly() {
        let notch = zoom_after_wheel(1.0, 60.0);
        assert!(notch > 1.1 && notch < 1.15, "{notch}");
        assert!((zoom_after_wheel(notch, -60.0) - 1.0).abs() < 1e-9);
        assert_eq!(zoom_after_wheel(2.0, 0.0), 2.0);
        assert_eq!(zoom_after_wheel(2.0, f64::NAN), 2.0);
    }
}

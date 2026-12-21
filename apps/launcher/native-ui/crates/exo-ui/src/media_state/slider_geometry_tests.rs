use super::slider_live_geometry_h;

#[test]
fn slider_live_geometry_leaves_the_saved_degenerate_tracks_empty() {
    for (width, fraction) in [(2.183212e38, 436103.28), (1.9235255e38, 515860.66)] {
        let (fill, thumb) = slider_live_geometry_h(width, fraction, 0.0);
        assert_eq!(fill, [0.0; 4]);
        assert_eq!(thumb[0], 0.0);
        assert!(thumb[1].is_finite());
    }
    for width in [0.0, f32::MIN_POSITIVE] {
        let (fill, thumb) = slider_live_geometry_h(width, 1.0, exo_kit::SLIDER_TRACK);
        assert_eq!(fill[2], 0.0);
        assert_eq!(thumb[0], 0.0);
    }
}

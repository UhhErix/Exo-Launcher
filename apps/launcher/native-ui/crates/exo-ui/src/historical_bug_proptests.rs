use crate::image_cache::{bucket_dim, budget_for_scale, scale_bucket};
use proptest::prelude::*;

fn edge_f32(lo: f32, hi: f32) -> impl Strategy<Value = f32> {
    prop_oneof![
        1 => Just(f32::NAN),
        1 => Just(f32::INFINITY),
        1 => Just(f32::NEG_INFINITY),
        1 => Just(0.0_f32),
        1 => Just(-0.0_f32),
        1 => Just(f32::MIN_POSITIVE),
        1 => Just(f32::MAX),
        1 => Just(f32::MIN),
        6 => lo..=hi,
    ]
}

fn check_image_cache_scale(scale: f32, dim: f32) {
    let b = scale_bucket(scale);
    assert!(b <= 2, "scale_bucket({scale}) = {b} > 2");
    let (max_bytes, max_entries) = budget_for_scale(scale);
    assert!(
        max_bytes > 0 && max_bytes <= (512 << 20) && max_entries > 0 && max_entries <= 1024,
        "bad budget ({max_bytes}, {max_entries}) for scale {scale}"
    );
    let bd = bucket_dim(dim);
    assert!(
        bd.is_finite() && (64.0..=3840.0).contains(&bd),
        "bad bucket_dim({dim}) = {bd}"
    );
}

#[test]
fn prop_ui_historical_edge_seeds() {
    for (s, d) in [
        (f32::NAN, f32::NAN),
        (f32::INFINITY, f32::NEG_INFINITY),
        (0.0, 0.0),
        (-2.0, -500.0),
        (1.0, 1920.0),
        (4.0, 8192.0),
    ] {
        check_image_cache_scale(s, d);
    }
}

proptest! {
    #[test]
    fn prop_image_cache_scale_and_dim_bucketing_safe_across_extreme_dpi(
        scale in edge_f32(-5.0, 8.0),
        dim in edge_f32(-100.0, 4000.0),
    ) {
        check_image_cache_scale(scale, dim);
    }

}

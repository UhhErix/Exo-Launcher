#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use crate::discord_md::{lift_accent_color, parse_inline};
use crate::image_cache::{bucket_dim, budget_for_scale, scale_bucket};
use prop::{PropSpec, for_all, shrink_f32, shrink_string};
use rune::Color;

#[test]
fn prop_image_cache_scale_and_dim_bucketing_safe_across_extreme_dpi() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#231)",
            subsystem: "NativeUI/exo-ui-image-cache",
            bug_class: "Image cache unbounded memory or NaN/zero DPI scaling",
            invariant: "scale_bucket is in 0..=2, budget_for_scale returns bounded positive (bytes, entries), and bucket_dim is always finite and in [64, 1920] for any f32 including NaN/Inf/negative",
        },
        2000,
        0x494D_4701,
        vec![
            (f32::NAN, f32::NAN),
            (f32::INFINITY, f32::NEG_INFINITY),
            (0.0, 0.0),
            (-2.0, -500.0),
            (1.0, 1920.0),
            (4.0, 8192.0),
        ],
        |rng| (rng.edge_f32(-5.0, 8.0), rng.edge_f32(-100.0, 4000.0)),
        |&(s, d)| {
            shrink_f32(s)
                .into_iter()
                .take(2)
                .map(|ss| (ss, d))
                .collect()
        },
        |&(scale, dim)| {
            let b = scale_bucket(scale);
            if b > 2 {
                return Err(format!("scale_bucket({scale}) = {b} > 2"));
            }
            let (max_bytes, max_entries) = budget_for_scale(scale);
            if max_bytes == 0 || max_bytes > (512 << 20) || max_entries == 0 || max_entries > 1024 {
                return Err(format!(
                    "bad budget ({max_bytes}, {max_entries}) for scale {scale}"
                ));
            }
            let bd = bucket_dim(dim);
            if !bd.is_finite() || !(64.0..=1920.0).contains(&bd) {
                return Err(format!("bad bucket_dim({dim}) = {bd}"));
            }
            Ok(())
        },
    );
}

#[test]
fn prop_discord_markdown_valid_utf8_spans_linear_time_and_never_panics() {
    for_all(
        PropSpec {
            commit: "3.15.1 / dc328fb0 (#127/#269)",
            subsystem: "NativeUI/Discord-Markdown",
            bug_class: "Discord markdown parser panic, quadratic emoji freeze, or out-of-bounds span indices",
            invariant: "parse_inline never panics on arbitrary adversarial Unicode/markdown/emoji/timestamp strings, and every emitted span/link/strike/emoji range is a valid char-boundary slice within plain",
        },
        1500,
        0x444D_4401,
        vec![
            String::new(),
            "🎮".repeat(40) + " word",
            "**_~~||`nested`||~~_**".into(),
            "<t:1700000000:R> <t:0:f>".into(),
            "<t:-9223372036854775808:R>".into(),
            "[link](https://example.com) <@12345> <#67890> <@&999> <:x:123> <a:y:456>".into(),
            "```rs\nfn main() {}\n```".into(),
        ],
        |rng| rng.adversarial_string(96),
        |s| shrink_string(s),
        |input| {
            let parsed = parse_inline(input, &[], false);
            let len = parsed.plain.len();
            for &(s, e) in &parsed.strikes {
                if s > e
                    || e > len
                    || !parsed.plain.is_char_boundary(s)
                    || !parsed.plain.is_char_boundary(e)
                {
                    return Err(format!("invalid strike range {s}..{e} in plain len {len}"));
                }
            }
            for (s, e, _) in &parsed.links {
                if *s > *e
                    || *e > len
                    || !parsed.plain.is_char_boundary(*s)
                    || !parsed.plain.is_char_boundary(*e)
                {
                    return Err(format!("invalid link range {s}..{e} in plain len {len}"));
                }
            }
            for em in &parsed.custom_emojis {
                if em.start > em.end
                    || em.end > len
                    || !parsed.plain.is_char_boundary(em.start)
                    || !parsed.plain.is_char_boundary(em.end)
                {
                    return Err(format!(
                        "invalid custom_emoji range {}..{} in plain len {len}",
                        em.start, em.end
                    ));
                }
            }
            Ok(())
        },
    );

    // Accent contrast lift invariant (3.15.1 / dc328fb0 contrast over Void #000)
    for_all(
        PropSpec {
            commit: "3.15.1 / dc328fb0 (#269)",
            subsystem: "NativeUI/Discord-Contrast",
            bug_class: "Unreadable dark role/accent colors on Void black background",
            invariant: "lift_accent_color always outputs opaque finite RGB channels in [0, 1] that read at 4.5:1 on every ground a name sits on",
        },
        1000,
        0x444D_4402,
        vec![
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.2,
            },
            Color {
                r: 0.05,
                g: 0.05,
                b: 0.2,
                a: 1.0,
            },
        ],
        |rng| Color {
            r: rng.range_f32(0.0, 1.0),
            g: rng.range_f32(0.0, 1.0),
            b: rng.range_f32(0.0, 1.0),
            a: rng.range_f32(0.0, 1.0),
        },
        |_| Vec::new(),
        |c| {
            let lifted = lift_accent_color(*c);
            if ![lifted.r, lifted.g, lifted.b]
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            {
                return Err(format!("lifted color {lifted:?} is out of range"));
            }
            for (ground, g) in crate::discord_md::name_grounds() {
                let ratio = crate::discord_md::contrast(lifted, g);
                if ratio < 4.5 {
                    return Err(format!(
                        "lifted color {lifted:?} reads at {ratio} on {ground}"
                    ));
                }
            }
            if (lifted.a - 1.0).abs() > 1e-6 {
                return Err(format!("lifted color not opaque: a={}", lifted.a));
            }
            Ok(())
        },
    );
}

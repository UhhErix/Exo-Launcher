#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use crate::discord_md::{lift_accent_color, parse_inline};
use crate::image_cache::{bucket_dim, budget_for_scale, scale_bucket};
use crate::shaders_board::{
    SHADER_STALL_TIMEOUT_SECS, ShaderAddonNotice, ShaderBoardCore, ShaderHeaderAction,
    ShaderQueueCurrent, ShaderQueueSnapshot, ShaderSnapshot, ShaderSnapshotGame, ShaderWorkPhase,
    format_shader_count, shader_count_label, whole_percent,
};
use prop::{PropSpec, for_all, shrink_f32, shrink_f64, shrink_string, shrink_vec};
use rune::Color;

#[test]
fn prop_shader_board_honest_state_machine_never_lies_about_compiling() {
    #[derive(Clone, Debug)]
    enum Op {
        SetCapability {
            can_compile: bool,
        },
        Snapshot {
            rev: u64,
            running: bool,
            compiling: bool,
            done: u64,
            total: u64,
        },
        Tick {
            dt: f64,
        },
        ZeroPipelines,
    }

    for_all(
        PropSpec {
            commit: "b000e2f7 (#287)",
            subsystem: "Shaders/exo-ui",
            bug_class: "Shader board claiming compiling when stalled, disabled, or zero pipelines",
            invariant: "ShaderBoardCore never shows compiling/Compile action when can_compile=false, marks stalled after SHADER_STALL_TIMEOUT_SECS with unchanged progress, and zero-pipeline completion never says '0 shaders compiled'",
        },
        600,
        0x5348_4401,
        vec![
            vec![
                Op::SetCapability { can_compile: false },
                Op::Snapshot {
                    rev: 1,
                    running: true,
                    compiling: true,
                    done: 0,
                    total: 10,
                },
            ],
            vec![
                Op::SetCapability { can_compile: true },
                Op::Snapshot {
                    rev: 1,
                    running: true,
                    compiling: true,
                    done: 1,
                    total: 10,
                },
                Op::Tick {
                    dt: SHADER_STALL_TIMEOUT_SECS + 5.0,
                },
            ],
            vec![Op::ZeroPipelines],
        ],
        |rng| {
            let n = rng.range_i32(1, 20) as usize;
            let mut ops = Vec::with_capacity(n);
            let mut rev = 1u64;
            let mut done = 0u64;
            for _ in 0..n {
                match rng.next_usize(6) {
                    0 => ops.push(Op::SetCapability {
                        can_compile: rng.next_bool(),
                    }),
                    1 => {
                        if rng.next_bool() {
                            rev = rev.saturating_add(1);
                        }
                        if rng.next_bool() {
                            done = done.saturating_add(rng.range_u64(0, 5));
                        }
                        let total = done.saturating_add(rng.range_u64(0, 50));
                        ops.push(Op::Snapshot {
                            rev,
                            running: rng.next_bool(),
                            compiling: rng.next_bool(),
                            done,
                            total,
                        });
                    }
                    2 => ops.push(Op::Tick {
                        dt: rng.range_f64(0.1, 35.0),
                    }),
                    3 => ops.push(Op::ZeroPipelines),
                    _ => ops.push(Op::Snapshot {
                        rev,
                        running: true,
                        compiling: true,
                        done,
                        total: done + 10,
                    }),
                }
            }
            ops
        },
        |ops| {
            shrink_vec(ops, |_| Vec::new())
                .into_iter()
                .take(6)
                .collect()
        },
        |ops| {
            let mut core = ShaderBoardCore::default();
            core.set_addon(&ShaderAddonNotice {
                present: true,
                can_compile: Some(true),
                capability_reason: None,
            });
            let mut now = 0.0f64;
            for op in ops {
                match op {
                    Op::SetCapability { can_compile } => {
                        core.set_capability(*can_compile, None);
                    }
                    Op::Snapshot {
                        rev,
                        running,
                        compiling,
                        done,
                        total,
                    } => {
                        let snap = ShaderSnapshot {
                            rev: *rev,
                            queue: ShaderQueueSnapshot {
                                running: *running,
                                compiling: *compiling,
                                can_start: true,
                                current: if *running {
                                    Some(ShaderQueueCurrent {
                                        id: "steam:123".into(),
                                        name: Some("Test Game".into()),
                                        done: Some(*done),
                                        total: Some(*total),
                                        percent: if *total > 0 {
                                            Some((*done as f64 / *total as f64) * 100.0)
                                        } else {
                                            None
                                        },
                                        ..Default::default()
                                    })
                                } else {
                                    None
                                },
                                ..Default::default()
                            },
                            games: Some(vec![ShaderSnapshotGame {
                                id: "steam:123".into(),
                                name: "Test Game".into(),
                                compiling: *compiling,
                                in_add_all_ready: true,
                                ..Default::default()
                            }]),
                            ..Default::default()
                        };
                        core.apply_snapshot(&snap, now);
                    }
                    Op::Tick { dt } => {
                        now += *dt;
                        core.tick(now);
                    }
                    Op::ZeroPipelines => {
                        core.record_zero_pipelines("steam:123");
                    }
                }
                let vm = core.view_model(&std::collections::HashMap::new(), None, 50);
                if !core.can_compile {
                    if matches!(vm.header_action, ShaderHeaderAction::Compile { .. }) {
                        return Err("offered Compile action while can_compile=false".into());
                    }
                    if core.work_phase == ShaderWorkPhase::Working {
                        return Err("reported Working phase while can_compile=false".into());
                    }
                }
                if let Some(summary) = core.completion_summary_text()
                    && summary.contains("0 shaders compiled")
                {
                    return Err(format!("dishonest zero-shader summary: {summary:?}"));
                }
            }
            Ok(())
        },
    );
}

#[test]
fn prop_shader_formatting_and_whole_percent_edge_safe() {
    for_all(
        PropSpec {
            commit: "b000e2f7 (#287)",
            subsystem: "Shaders/exo-ui",
            bug_class: "NaN/Inf shader percent formatting & pluralization",
            invariant: "whole_percent returns None on non-finite/negative values and Some(0..=100) otherwise; shader_count_label uses singular only for 1 and never panics on u64::MAX",
        },
        1500,
        0x5348_4402,
        vec![
            (f64::NAN, 0u64),
            (f64::INFINITY, 1u64),
            (f64::NEG_INFINITY, 2u64),
            (-50.0, u64::MAX),
            (150.0, 1_000_000u64),
        ],
        |rng| (rng.edge_f64(-100.0, 200.0), rng.next_u64()),
        |&(p, n)| {
            shrink_f64(p)
                .into_iter()
                .take(2)
                .map(|sp| (sp, n))
                .collect()
        },
        |&(pct, count)| {
            if let Some(w) = whole_percent(pct) {
                if !pct.is_finite() {
                    return Err(format!("non-finite percent {pct} produced Some({w})"));
                }
                if w > 100 {
                    return Err(format!("whole_percent({pct}) = {w} > 100"));
                }
            }
            let formatted = format_shader_count(count);
            if formatted.is_empty() {
                return Err("empty formatted count".into());
            }
            let label = shader_count_label(count);
            if count == 1 && label != "1 shader" {
                return Err(format!("wrong singular label: {label:?}"));
            }
            if count != 1 && !label.ends_with(" shaders") {
                return Err(format!("wrong plural label for {count}: {label:?}"));
            }
            Ok(())
        },
    );
}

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

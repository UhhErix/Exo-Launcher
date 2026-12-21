// Parse Rust rather than scanning the formatted source: examples in docs, raw strings,
// geometry, and the value (rather than duration) of a keyframe aren't motion timings.
use std::path::Path;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, Lit, Meta, Token, punctuated::Punctuated};

fn test_only(attrs: &[Attribute]) -> bool {
    fn requires_test(meta: &Meta) -> bool {
        meta.path().is_ident("test")
            || matches!(meta, Meta::List(list) if list.path.is_ident("all") &&
                list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                    .is_ok_and(|parts| parts.iter().any(requires_test)))
    }
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|s| s.ident == "test")
            || (attr.path().is_ident("cfg")
                && attr.parse_args::<Meta>().is_ok_and(|m| requires_test(&m)))
    })
}

fn raw_time(expr: &Expr) -> bool {
    match expr {
        // A zero delay is the immediate path, including when Reduce motion is enabled.
        Expr::Lit(lit) => match &lit.lit {
            Lit::Float(value) => value.base10_parse::<f64>().ok() != Some(0.0),
            Lit::Int(value) => value.base10_digits() != "0",
            _ => false,
        },
        Expr::Paren(e) => raw_time(&e.expr),
        Expr::Unary(e) => raw_time(&e.expr),
        Expr::Cast(e) => raw_time(&e.expr),
        Expr::Binary(e) => raw_time(&e.left) || raw_time(&e.right),
        Expr::Call(e) => {
            matches!(&*e.func, Expr::Path(p) if p.path.segments.iter().any(|s| s.ident == "Duration" || s.ident == "f32" || s.ident == "f64"))
                && e.args.iter().any(raw_time)
        }
        Expr::If(e) => {
            e.then_branch
                .stmts
                .last()
                .is_some_and(|stmt| matches!(stmt, syn::Stmt::Expr(expr, _) if raw_time(expr)))
                || e.else_branch.as_ref().is_some_and(|(_, e)| raw_time(e))
        }
        Expr::Block(e) => e
            .block
            .stmts
            .last()
            .is_some_and(|stmt| matches!(stmt, syn::Stmt::Expr(expr, _) if raw_time(expr))),
        _ => false,
    }
}

#[derive(Default)]
struct Timings(Vec<String>);

impl<'ast> Visit<'ast> for Timings {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !test_only(&node.attrs) {
            visit::visit_item_mod(self, node);
        }
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        if !test_only(&node.attrs) {
            visit::visit_item_impl(self, node);
        }
    }

    fn visit_expr_block(&mut self, node: &'ast syn::ExprBlock) {
        if !test_only(&node.attrs) {
            visit::visit_expr_block(self, node);
        }
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if !test_only(&node.attrs) {
            visit::visit_item_fn(self, node);
        }
    }

    fn visit_item_const(&mut self, node: &'ast syn::ItemConst) {
        if test_only(&node.attrs) {
            return;
        }
        let name = node.ident.to_string();
        let mut words = name.rsplit('_');
        let mut last = words.next().unwrap();
        while matches!(last, "DURATION" | "DELAY" | "MS" | "S" | "SECS" | "SECONDS") {
            last = words.next().unwrap_or_default();
        }
        if matches!(
            last,
            "ANIM"
                | "MOTION"
                | "TWEEN"
                | "SPRING"
                | "SHAKE"
                | "EXIT"
                | "ENTER"
                | "STAGGER"
                | "TRANSITION"
                | "FLIGHT"
                | "FADE"
        ) && raw_time(&node.expr)
        {
            self.0.push(name);
        }
        visit::visit_item_const(self, node);
    }

    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        if let Some(ty) = node.path.segments.last()
            && matches!(
                ty.ident.to_string().as_str(),
                "Spring" | "Stagger" | "LoopSpec"
            )
        {
            self.0.push(ty.ident.to_string());
        }
        visit::visit_expr_struct(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*node.func {
            let mut parts = p.path.segments.iter().rev();
            let function = parts.next().unwrap().ident.to_string();
            let ty = parts
                .next()
                .map(|p| p.ident.to_string())
                .unwrap_or_default();
            let mut times = match (ty.as_str(), function.as_str()) {
                ("Spring" | "Curve" | "Easing" | "Stagger" | "LoopSpec", _)
                | ("Anim", "tween" | "spring") => {
                    self.0.push(format!("{ty}::{function}"));
                    0..0
                }
                ("Beat", "new") | (_, "motion_progress_linear" | "bake") => 0..1,
                (_, "baked") => 1..2,
                (_, "stagger") => 2..3,
                (_, "bell") if node.args.len() == 4 => 1..4,
                ("" | "ease" | "intro_score", "at") if node.args.len() == 4 => 2..4,
                _ => 0..0,
            };
            if times.any(|i| node.args.get(i).is_some_and(raw_time)) {
                self.0.push(function);
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        visit::visit_expr_method_call(self, node);
        let name = node.method.to_string();
        let mut times = match name.as_str() {
            "delay" | "help_delay" | "skip_delay" | "fade_out" | "transition_delay"
            | "enter_delay" | "exit_delay" | "tween" | "stagger" => 0..1,
            "fade" => 0..2,
            "linear" | "eased" | "spring_for" => 1..2,
            _ => 0..0,
        };
        if times.any(|i| node.args.get(i).is_some_and(raw_time)) {
            self.0.push(name);
        }
    }
}

fn violations(source: &str) -> Vec<String> {
    let mut timings = Timings::default();
    let file = syn::parse_file(source).expect("valid Rust source");
    if !test_only(&file.attrs) {
        timings.visit_file(&file);
    }
    timings.0
}

#[test]
fn motion_literals_belong_to_kit_tokens() {
    fn scan(dir: &Path, errors: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let stem = path.file_stem().unwrap().to_string_lossy();
            if stem.ends_with("_tests")
                || stem.ends_with("_proof")
                || matches!(
                    &*stem,
                    "test"
                        | "tests"
                        | "proof"
                        | "bench_harness"
                        | "historical_bug_proptests"
                        | "v4_proptests"
                )
            {
                continue;
            }
            if path.is_dir() {
                scan(&path, errors);
            } else if path.extension().is_some_and(|e| e == "rs")
                && !path.ends_with("exo-kit/src/tokens.rs")
                && !path.ends_with("exo-kit/src/tokens/intro_score.rs")
            {
                for api in violations(&std::fs::read_to_string(&path).unwrap()) {
                    errors.push(format!("{}: {api}", path.display()));
                }
            }
        }
    }
    let mut errors = Vec::new();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for dir in ["exo-ui/src", "exo-kit/src"] {
        scan(&crates.join(dir), &mut errors);
    }
    assert!(
        errors.is_empty(),
        "Use exo_kit motion tokens:\n{}",
        errors.join("\n")
    );
}

#[test]
fn motion_gate_distinguishes_time_from_values_and_test_scenes() {
    assert!(
        violations(
            r#"
        const EXIT_WIDTH: f32 = 10.0;
        const FADE_PERCENT: f32 = 50.0;
        const TRACK_DURATION: u64 = 180;
        #[cfg(all(windows, test))]
        mod scenes { fn example() { Spring::new(0.1, 0.0); } }
        #[test] fn test() { el().fade(0.1, 0.2, 1.0); }
        fn page() {
            #[cfg(test)] { el().enter_delay(0.3); }
            let label = "Spring::new(0.2, 0.3)";
            /* Curve::linear(1.0) */
            view.fade(FAST, FAST, 1.0).linear(42.0, STANDARD).duration("3:58");
        }
    "#
        )
        .is_empty()
    );
    assert_eq!(
        violations(
            r#"
        const ROOM_FADE_DURATION_MS: u64 =
            200;
        fn page() {
            el().enter_delay(/* comment */ 0.3).fade(TOKEN, (0.4 as f64), 1.0);
            baked(&TRACK, 0.5, pose);
            let _ = rune::Spring { bounce: 0.0, duration: 0.1 };
            rune::LoopSpec::rotation(1.0);
            ease::bell(time, START, 0.4, END);
            view.linear(42.0, 1.0 / 5.0);
        }
    "#
        ),
        [
            "ROOM_FADE_DURATION_MS",
            "enter_delay",
            "fade",
            "baked",
            "Spring",
            "LoopSpec::rotation",
            "bell",
            "linear"
        ]
    );
}

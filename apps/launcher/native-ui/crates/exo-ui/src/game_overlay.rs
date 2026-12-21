use rune::{Align, Cx, El, OverlayInput, OverlayOptions, OverlaySpec, ScreenEdge};

pub fn window<S: 'static>(
    name: &'static str,
    size: (f32, f32),
    view: fn(&S, &mut Cx<S>) -> El,
    margin: f32,
) -> OverlaySpec<S> {
    let mut spec = OverlaySpec::new(name, size, view);
    spec.edge = ScreenEdge::Top;
    spec.margin = margin;
    spec.align = Align::End;
    spec.inset = margin;
    spec.interactive = false;
    spec.options(OverlayOptions {
        exclude_from_capture: true,
        input: OverlayInput::None,
        ..OverlayOptions::default()
    })
    .release_gpu_when_hidden()
}

use super::*;

fn open(
    cx: &mut TestAppContext,
) -> (
    crate::app::tests::Fixture,
    Entity<HeronApp>,
    &mut VisualTestContext,
) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    (fixture, app, view)
}

fn right_click(view: &mut VisualTestContext, position: Point<Pixels>) {
    view.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
}

fn painted_point(app: &Entity<HeronApp>, view: &mut VisualTestContext, id: &str) -> Point<Pixels> {
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let routes = anchors.blocks.painted_routes.borrow();
        let route = routes
            .get(id)
            .unwrap_or_else(|| panic!("wire was not painted: {id}"));
        [64, 56, 72, 48, 80, 40, 84, 36, 88, 32, 92, 28]
            .into_iter()
            .find_map(|step| route.at(step as f32 / 100.))
            .unwrap_or_else(|| panic!("wire has no visible interior sample: {id}"))
    })
}

fn frame_bounds(app: &HeronApp, id: &str) -> Bounds<Pixels> {
    let layout = app
        .reading_pair
        .as_ref()
        .unwrap()
        .anchors
        .layout
        .get()
        .unwrap();
    let area = app
        .page_frames()
        .find(|(_, region, _)| *region == id)
        .map(|(area, _, _)| area)
        .unwrap_or_else(|| panic!("missing frame {id}"));
    layout.area(area)
}

fn draw_box(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    start: Point<Pixels>,
    end: Point<Pixels>,
) -> String {
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-paper-block");
    wait_saved(view, app);
    app.read_with(&*view, |app, _| app.selected_region.clone().unwrap())
}

fn region_parent(app: &Entity<HeronApp>, view: &VisualTestContext, id: &str) -> Option<String> {
    app.read_with(view, |app, _| {
        app.session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .iter()
            .find(|region| region.id == id)
            .unwrap()
            .parent_id
            .clone()
    })
}

fn region_ports(app: &HeronApp, region_id: &str) -> Vec<heron_domain::FramePort> {
    app.session
        .as_ref()
        .unwrap()
        .registry()
        .file
        .frame_ports_for_owner(&heron_domain::FrameOwner::Region {
            id: region_id.to_owned(),
        })
        .to_vec()
}

fn add_frame_port_at_menu(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    region_id: &str,
    frame: Bounds<Pixels>,
    position: Point<Pixels>,
) -> heron_domain::FramePort {
    let before: Vec<String> = app.read_with(&*view, |app, _| {
        region_ports(app, region_id)
            .into_iter()
            .map(|port| port.id)
            .collect()
    });
    right_click(view, position);
    assert!(
        view.debug_bounds("desk-inline-add-port").is_some(),
        "paper context menu lacks add-port at {position:?}"
    );
    click(view, "desk-inline-add-port");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let added: Vec<_> = region_ports(app, region_id)
            .into_iter()
            .filter(|port| !before.contains(&port.id))
            .collect();
        assert_eq!(added.len(), 1, "{}`", app.status.message);
        let (side, offset) = ports::snap_frame_port(frame, position).unwrap();
        assert_eq!(added[0].side, side);
        assert_eq!(added[0].offset_milli, offset);
        added[0].clone()
    })
}

mod editing;
mod linking;

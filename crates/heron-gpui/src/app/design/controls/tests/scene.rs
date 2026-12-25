use std::{cell::RefCell, io, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    px, size, AnyWindowHandle, App, AppContext, DevicePixels, HeadlessAppContext, HeadlessAtlas,
    MonochromeSprite, NoopTextSystem, PlatformAtlas, PlatformHeadlessRenderer, Quad, Render, Scene,
    Shadow, Size, Window,
};

mod card;
mod panel;

struct Commands {
    sprites: Vec<MonochromeSprite>,
    shadows: Vec<Shadow>,
    quads: Vec<Quad>,
}

// GPUI 0.3 exposes the full Scene to headless renderers under test-support.
// Window::painted_quads alone omits SVG transforms and drop shadows.
struct Recorder {
    atlas: Arc<HeadlessAtlas>,
    last: Rc<RefCell<Option<Commands>>>,
}

impl PlatformHeadlessRenderer for Recorder {
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.atlas.clone()
    }

    fn render_scene(&mut self, scene: &Scene, _: Size<DevicePixels>) -> gpui::Result<()> {
        self.last.replace(Some(Commands {
            sprites: scene.monochrome_sprites.clone(),
            shadows: scene.shadows.clone(),
            quads: scene.quads.clone(),
        }));
        Ok(())
    }

    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> gpui::Result<image::RgbaImage> {
        self.render_scene(scene, size)?;
        // HeadlessAtlas stores tile identities only. Pixel readback is unavailable.
        Err(io::Error::from(io::ErrorKind::Unsupported).into())
    }
}

struct Desk {
    app: HeadlessAppContext,
    handle: AnyWindowHandle,
    last: Rc<RefCell<Option<Commands>>>,
}

impl Desk {
    fn open(root: impl Render + 'static) -> Self {
        let last = Rc::new(RefCell::new(None));
        let sink = last.clone();
        let mut app =
            HeadlessAppContext::with_platform(Arc::new(NoopTextSystem), Arc::new(()), move || {
                Ok(Some(Box::new(Recorder {
                    atlas: Arc::new(HeadlessAtlas::default()),
                    last: sink.clone(),
                })))
            });
        let handle = app
            .open_window(size(px(240.), px(120.)), |_, cx| cx.new(|_| root))
            .unwrap()
            .into();
        let mut desk = Self { app, handle, last };
        desk.activate();
        desk
    }

    fn update<T>(&mut self, action: impl FnOnce(&mut Window, &mut App) -> T) -> T {
        let result = self
            .app
            .update_window(self.handle, |_, window, cx| action(window, cx))
            .unwrap();
        self.app.run_until_parked();
        result
    }

    fn activate(&mut self) {
        self.update(|window, _| window.activate_window());
        assert!(self.update(|window, _| window.is_window_active()));
    }

    fn frame(&mut self, millis: u64) -> usize {
        self.app.advance_clock(Duration::from_millis(millis));
        self.update(|window, cx| window.simulate_next_frame(cx))
    }

    fn assert_idle(&mut self) {
        assert_eq!(self.frame(16), 0);
        assert_eq!(self.frame(16), 0);
    }

    fn commands(&mut self) -> (Commands, f32) {
        drop(self.last.take());
        let (result, scale) =
            self.update(|window, _| (window.render_to_image(), window.scale_factor()));
        let error = result.unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::Unsupported
        );
        let commands = self
            .last
            .take()
            .expect("GPUI did not submit the current scene");
        (commands, scale)
    }
}

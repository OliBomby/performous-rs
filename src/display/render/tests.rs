use super::*;
use crate::{
    display::{transforms, viewport::set_canvas},
    settings::{blank_item, registry},
};
use std::cell::RefCell;

#[derive(Default)]
struct Buffer {
    size: Extent,
    bound: Cell<bool>,
    events: RefCell<Vec<&'static str>>,
    fail_depth: bool,
}

impl Images for Buffer {
    fn ready(&self) -> bool {
        self.size.height != 0.
    }
    fn size(&self) -> Extent {
        self.size
    }
    fn allocate_image(&mut self, part: Attachment) -> AssetResult<()> {
        assert!(!self.bound.get());
        assert_eq!(self.size.height, 1200.);
        let depth = match part.target {
            0x8ce0 => {
                assert_eq!((part.format, part.element), (0x1908, 0x1406));
                false
            }
            0x8d00 => {
                assert_eq!((part.format, part.element), (0x1902, 0x1405));
                true
            }
            _ => panic!("unexpected attachment {part:?}"),
        };
        self.events
            .borrow_mut()
            .push(if depth { "depth" } else { "color" });
        if depth && self.fail_depth {
            return Err("Depth failed".into());
        }
        Ok(())
    }
    fn bind(&self) {
        assert!(!self.bound.replace(true));
    }
    fn attach(&self, part: Attachment) {
        assert!(self.bound.get());
        self.events.borrow_mut().push(if part == Attachment::DEPTH {
            "bind depth"
        } else {
            "bind color"
        });
    }
    fn unbind(&self) {
        assert!(self.bound.replace(false));
    }
}

struct Draw {
    steps: Vec<&'static str>,
    stack: RefCell<Transforms>,
    config: Box<Registry>,
    settings: DisplaySettings,
    supported: bool,
    depth: usize,
    nested: bool,
    slot: Buffer,
    allocations: usize,
    released: usize,
    failure: &'static str,
}

impl Draw {
    fn new() -> Self {
        set_canvas(super::super::drawable(800, 600));
        let mut config = registry();
        for (name, kind) in [
            ("graphic/fullscreen", "bool"),
            ("graphic/stereo3d", "bool"),
            ("graphic/stereo3dtype", "uint"),
            ("graphic/stereo3dseparation", "float"),
        ] {
            *config.setup_item(name.into()) = blank_item(kind);
        }
        config
            .setup_item("graphic/stereo3dseparation".into())
            .value
            .current
            .decimal = 25.;
        Self {
            steps: vec![],
            stack: RefCell::new(transforms()),
            settings: DisplaySettings::new(&config),
            config,
            supported: true,
            depth: 0,
            nested: false,
            slot: Buffer::default(),
            allocations: 0,
            released: 0,
            failure: "",
        }
    }
    fn frame(
        &mut self,
        layer: SceneLayer,
        enabled: bool,
        supported: bool,
        mode: u16,
        full: bool,
    ) -> AssetResult<()> {
        self.config
            .setting("graphic/stereo3d")
            .edit()
            .set_flag(enabled)?;
        self.config
            .setting("graphic/stereo3dtype")
            .edit()
            .set_count(mode)?;
        self.supported = supported;
        self.config
            .setting("graphic/fullscreen")
            .edit()
            .set_flag(full)?;
        let result = render(self, layer);
        assert_eq!(self.depth, 0);
        self.check_restored();
        result
    }
    fn check_restored(&self) {
        assert_eq!(self.stack.borrow().projections.len(), self.depth);
        assert!(self.stack.borrow().colors.is_empty());
        assert!(!self.slot.bound.get());
    }
}

impl Target for Draw {
    type Buffer = Buffer;
    fn begin_draw(&mut self) -> DisplayMode {
        assert!(self.depth == 0 || (self.nested && self.depth == 1));
        self.depth += 1;
        self.steps.push("clear");
        DisplayMode {
            fullscreen: self.settings.fullscreen.get().flag().unwrap(),
            viewport_array: self.supported,
        }
    }
    fn end_draw(&mut self) {
        assert!(self.depth > 0);
        self.depth -= 1;
        self.check_restored();
    }
    fn present(&mut self) -> AssetResult<()> {
        self.check_restored();
        self.steps.push("swap");
        Ok(())
    }
    fn layers(&mut self) -> impl DerefMut<Target = Transforms> {
        self.stack.borrow_mut()
    }
    fn sync_layers(&mut self, _: bool) {}
    fn bind_color(&mut self) -> AssetResult<Change> {
        assert!(!self.slot.bound.get());
        if self.failure == "bind" {
            return Err("Color texture binding failed".into());
        }
        Ok(Change {
            previous: 13,
            generation: 7,
            changed: true,
        })
    }
    fn restore_program(&mut self, saved: &Change) {
        assert_eq!(
            (saved.previous, saved.generation, saved.changed),
            (13, 7, true)
        );
        assert!(self.stack.borrow().colors.is_empty());
        assert_eq!(self.stack.borrow().projections.len(), 1);
        self.released += 1;
    }
    fn notice(&mut self, _: &str) {
        self.steps.push("warn");
    }
    fn settings(&mut self) -> &DisplaySettings {
        &self.settings
    }
    fn setup(&mut self, params: &StereoParams, _: bool) -> AssetResult<()> {
        if params.separation != 0. {
            assert!((params.separation - 0.025).abs() < 1e-8);
            self.steps.push("stereo")
        } else {
            self.steps.push("mono")
        }
        Ok(())
    }
    fn direct(&mut self, split: bool) -> AssetResult<()> {
        self.steps.push(if split { "split" } else { "direct" });
        Ok(())
    }
    fn draw_screen(&mut self) -> AssetResult<()> {
        self.steps.push("screen");
        if self.nested {
            assert_eq!(self.stack.borrow().projections.len(), 1);
            render(self, SceneLayer::Loading)?;
            assert_eq!(self.stack.borrow().projections.len(), 1);
        }
        if self.failure == "scene" {
            return Err("Scene failed".into());
        }
        Ok(())
    }
    fn draw_banners(&mut self, layer: SceneLayer) -> AssetResult<()> {
        self.steps.push(if layer == SceneLayer::Loading {
            "loading"
        } else {
            "banners"
        });
        Ok(())
    }
    fn buffer(&mut self) -> impl DerefMut<Target = Buffer> {
        &mut self.slot
    }
    fn make_buffer(&mut self, size: Extent) -> AssetResult<Buffer> {
        self.allocations += 1;
        Ok(Buffer {
            size,
            fail_depth: self.failure == "depth",
            ..Default::default()
        })
    }
    fn render_buffer(&mut self, eye: Extent) -> AssetResult<()> {
        assert!(self.slot.bound.get());
        assert_eq!(
            eye,
            Extent {
                width: 800.,
                height: 600.
            }
        );
        self.steps.push("buffer");
        Ok(())
    }
    fn composite(&mut self, params: &StereoParams) -> AssetResult<()> {
        assert_eq!(params.separation, 0.);
        assert!(!self.slot.bound.get());
        self.steps.push("composite");
        if self.failure == "setup" {
            return Err("Stereo setup failed".into());
        }
        Ok(())
    }
    fn draw_eye(&mut self, eye: &Eye) -> AssetResult<()> {
        assert_eq!(self.stack.borrow().colors.len(), 1);
        assert_eq!(self.stack.borrow().projections.len(), 1);
        self.steps.push(if eye.additive { "right" } else { "left" });
        if self.failure == "right" && eye.additive {
            return Err("Right eye upload failed".into());
        }
        Ok(())
    }
}

#[test]
fn one_scene_per_frame_and_left_eye_first() -> AssetResult<()> {
    let mut draw = Draw::new();
    draw.frame(SceneLayer::Screen, false, false, 0, false)?;
    draw.frame(SceneLayer::Screen, true, false, 0, false)?;
    draw.frame(SceneLayer::Screen, true, false, 0, false)?;
    draw.frame(SceneLayer::Screen, true, true, 2, true)?;
    draw.frame(SceneLayer::Screen, true, true, 1, false)?;
    draw.frame(SceneLayer::Loading, false, false, 0, false)?;
    draw.frame(SceneLayer::Loading, true, true, 1, false)?;
    assert_eq!(
        draw.steps,
        [
            "clear",
            "mono",
            "direct",
            "screen",
            "banners",
            "clear",
            "warn",
            "mono",
            "direct",
            "screen",
            "banners",
            "clear",
            "mono",
            "direct",
            "screen",
            "banners",
            "clear",
            "stereo",
            "split",
            "screen",
            "banners",
            "clear",
            "stereo",
            "buffer",
            "screen",
            "banners",
            "composite",
            "left",
            "right",
            "clear",
            "mono",
            "direct",
            "loading",
            "swap",
            "clear",
            "stereo",
            "buffer",
            "loading",
            "composite",
            "left",
            "right",
            "swap"
        ]
    );
    assert_eq!(draw.allocations, 1);
    assert_eq!(
        *draw.slot.events.borrow(),
        ["color", "depth", "bind color", "bind depth"]
    );
    Ok(())
}

#[test]
fn restores_bindings_and_recovers_after_failed_draws() -> AssetResult<()> {
    let mut draw = Draw::new();
    draw.failure = "scene";
    assert!(
        draw.frame(SceneLayer::Screen, true, true, 1, false)
            .is_err()
    );
    assert_eq!(draw.released, 0);
    for (failure, released) in [("bind", 0), ("setup", 1)] {
        draw.failure = failure;
        assert!(
            draw.frame(SceneLayer::Screen, true, true, 1, false)
                .is_err()
        );
        assert_eq!(draw.released, released);
    }
    draw.failure = "right";
    for layer in [SceneLayer::Screen, SceneLayer::Loading] {
        assert!(draw.frame(layer, true, true, 1, false).is_err());
        assert_eq!(draw.steps.last(), Some(&"right"));
    }
    assert_eq!(draw.released, 3);
    draw.frame(SceneLayer::Screen, false, false, 0, false)?;
    assert_eq!(draw.steps.last(), Some(&"banners"));
    draw.slot = Buffer::default();
    draw.failure = "depth";
    assert!(
        draw.frame(SceneLayer::Loading, true, true, 1, false)
            .is_err()
    );
    assert!(!draw.slot.ready());
    draw.failure = "";
    draw.frame(SceneLayer::Loading, true, true, 1, false)?;
    assert_eq!(draw.allocations, 3);
    assert_eq!(draw.steps.last(), Some(&"swap"));
    Ok(())
}

#[test]
fn nested_loading_frame_releases_drawing_borrows_and_restores_outer_projection() -> AssetResult<()>
{
    let mut draw = Draw::new();
    draw.nested = true;
    draw.frame(SceneLayer::Screen, false, false, 0, false)?;
    assert_eq!(
        draw.steps,
        [
            "clear", "mono", "direct", "screen", "clear", "mono", "direct", "loading", "swap",
            "banners",
        ]
    );
    Ok(())
}

#[test]
fn stereo_storage_uses_distinct_color_and_depth_textures() {
    let names = BufferNames {
        color: 13,
        depth: 31,
        framebuffer: 7,
    };
    assert_eq!(names.image(Attachment::COLOR), 13);
    assert_eq!(names.image(Attachment::DEPTH), 31);
}

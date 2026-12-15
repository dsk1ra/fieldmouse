//! The mouse from above. It fills up to the battery level, its wheel glows like the real one, and its
//! buttons lead to their settings.

use std::cell::{Cell, OnceCell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use fieldmouse::protocol::{Effect, Light};
use gtk::{gdk, glib, graphene, gsk, pango};

const WIDTH: f32 = 200.0;
const HEIGHT: f32 = 324.0;

const BODY: &str = "M100 6 C134 6 160 12 166 42 C171 72 167 104 168 142 C169 186 180 220 172 258 \
                    C163 298 134 318 100 318 C66 318 37 298 28 258 C20 220 31 186 32 142 C33 104 29 72 34 42 \
                    C40 12 66 6 100 6 Z";
/// In the order of protocol::BUTTONS. The wheel is all of middle, wheel-up and wheel-down.
const PARTS: [&str; 8] = [
    "M95 9 C68 10 44 15 39 43 C34 72 38 104 37 136 C54 148 74 152 95 152 Z",
    "M105 9 C132 10 156 15 161 43 C166 72 162 104 163 136 C146 148 126 152 105 152 Z",
    "M100 34 C107 34 110 38 110 45 L110 81 C110 88 107 92 100 92 C93 92 90 88 90 81 L90 45 C90 38 93 34 100 34 Z",
    "M30.5 180 C22 180 19 185 18 192 L16 212 C15 221 18 226 25.5 226 Z",
    "M32 130 C23 130 21 135 21 142 L20 162 C20 170 23 174 31 174 Z",
    "M100 108 C105 108 108 111 108 116 L108 132 C108 137 105 140 100 140 C95 140 92 137 92 132 L92 116 C92 111 95 108 100 108 Z",
    "M100 14 L109 25 L91 25 Z",
    "M100 106 L91 97 L109 97 Z",
];
const WHEEL: usize = 2;

#[derive(Clone, PartialEq)]
pub struct Look {
    pub battery: Option<u8>,
    pub awake: bool,
    /// What the wheel shows right now, or None if that isn't known.
    pub light: Option<Light>,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Drawing {
        pub look: RefCell<Option<Look>>,
        pub chosen: Cell<Option<usize>>,
        pub hovered: Cell<Option<usize>>,
        pub shown: Cell<[u8; 3]>,
        pub started: Cell<i64>,
        pub tick: RefCell<Option<gtk::TickCallbackId>>,
        pub paths: OnceCell<(gsk::Path, Vec<gsk::Path>)>,
        pub clicked: OnceCell<Box<dyn Fn(usize)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Drawing {
        const NAME: &'static str = "FieldmouseDrawing";
        type Type = super::Drawing;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Drawing {}

    impl WidgetImpl for Drawing {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let natural = if orientation == gtk::Orientation::Horizontal { 150 } else { 243 };
            (natural, natural, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct Drawing(ObjectSubclass<imp::Drawing>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Drawing {
    /// `clicked` gets the number of a button.
    pub fn new(clicked: impl Fn(usize) + 'static) -> Self {
        let this: Self = glib::Object::new();
        let _ = this.imp().clicked.set(Box::new(clicked));
        let path = |text| gsk::Path::parse(text).expect("a valid path");
        let _ = this.imp().paths.set((path(BODY), PARTS.into_iter().map(path).collect()));

        let motion = gtk::EventControllerMotion::new();
        let drawing = this.downgrade();
        motion.connect_motion(move |_, x, y| {
            if let Some(drawing) = drawing.upgrade() {
                drawing.hover(drawing.part_at(x, y));
            }
        });
        let drawing = this.downgrade();
        motion.connect_leave(move |_| {
            if let Some(drawing) = drawing.upgrade() {
                drawing.hover(None);
            }
        });
        this.add_controller(motion);

        let click = gtk::GestureClick::new();
        let drawing = this.downgrade();
        click.connect_released(move |_, _, x, y| {
            let Some(drawing) = drawing.upgrade() else { return };
            if let (Some(part), Some(clicked)) = (drawing.part_at(x, y), drawing.imp().clicked.get()) {
                clicked(part);
            }
        });
        this.add_controller(click);
        this
    }

    pub fn show(&self, look: Look) {
        let label = match look.battery {
            Some(level) => format!("Mouse, battery {level}%"),
            None => "Mouse".into(),
        };
        self.update_property(&[gtk::accessible::Property::Label(&label)]);
        if self.imp().look.replace(Some(look.clone())).as_ref() != Some(&look) {
            self.imp().started.set(0);
            self.animate();
            self.queue_draw();
        }
    }

    /// Point out a button.
    pub fn choose(&self, part: Option<usize>) {
        if self.imp().chosen.replace(part) != part {
            self.queue_draw();
        }
    }

    fn hover(&self, part: Option<usize>) {
        if self.imp().hovered.replace(part) != part {
            self.set_cursor_from_name(part.map(|_| "pointer"));
            self.queue_draw();
        }
    }

    /// Runs only while there is something that moves and somebody who can see it.
    pub fn animate(&self) {
        let imp = self.imp();
        let light = imp.look.borrow().as_ref().and_then(|look| look.light.clone());
        let moves = light.is_some_and(|light| !matches!(light.effect, Effect::Off | Effect::Steady));
        let active = self.root().and_downcast::<gtk::Window>().is_some_and(|window| window.is_active());
        if !(moves && active && adw::is_animations_enabled(self)) {
            if let Some(tick) = imp.tick.take() {
                tick.remove();
            }
        } else if imp.tick.borrow().is_none() {
            let tick = self.add_tick_callback(|drawing, clock| {
                let imp = drawing.imp();
                if imp.started.get() == 0 {
                    imp.started.set(clock.frame_time());
                }
                if drawing.wheel_color(clock.frame_time()).is_some_and(|color| color != imp.shown.get()) {
                    drawing.queue_draw();
                }
                glib::ControlFlow::Continue
            });
            imp.tick.replace(Some(tick));
        }
    }

    fn wheel_color(&self, time: i64) -> Option<[u8; 3]> {
        let look = self.imp().look.borrow();
        let light = look.as_ref().filter(|look| look.awake)?.light.as_ref()?;
        let started = self.imp().started.get();
        let seconds = if started == 0 { 0.0 } else { (time - started) as f64 / 1e6 };
        let resting = self.imp().tick.borrow().is_none() && light.effect == Effect::Reactive;
        let color = light.at(if resting { 1.99 } else { seconds });
        Some(color.map(|part| (part * 255.0).round() as u8))
    }

    /// The scale and the corner of the drawing inside the widget.
    fn place(&self) -> (f32, f32, f32) {
        let (width, height) = (self.width() as f32, self.height() as f32);
        let scale = (width / WIDTH).min(height / HEIGHT);
        (scale, (width - WIDTH * scale) / 2.0, (height - HEIGHT * scale) / 2.0)
    }

    fn part_at(&self, x: f64, y: f64) -> Option<usize> {
        let (scale, left, top) = self.place();
        let point = graphene::Point::new((x as f32 - left) / scale, (y as f32 - top) / scale);
        let parts = &self.imp().paths.get()?.1;
        // The small parts lie on top of the two big ones.
        [5, 2, 3, 4, 0, 1].into_iter().find(|part| parts[*part].in_fill(&point, gsk::FillRule::Winding))
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let imp = self.imp();
        let Some((body, parts)) = imp.paths.get() else { return };
        let look = imp.look.borrow();
        let (awake, battery) = look.as_ref().map_or((false, None), |look| (look.awake, look.battery));
        let time = self.frame_clock().map_or(0, |clock| clock.frame_time());
        let light = self.wheel_color(time);
        let ink = self.color();
        let faint = |alpha: f32| gdk::RGBA::new(ink.red(), ink.green(), ink.blue(), alpha);
        let accent = adw::StyleManager::for_display(&self.display()).accent_color_rgba();
        let fill =
            |path: &gsk::Path, color: &gdk::RGBA| snapshot.append_fill(path, gsk::FillRule::Winding, color);
        let line = gsk::Stroke::new(1.6);

        let (scale, left, top) = self.place();
        snapshot.save();
        snapshot.translate(&graphene::Point::new(left, top));
        snapshot.scale(scale, scale);

        // The shell, and the battery inside it.
        for side in [3, 4] {
            fill(&parts[side], &faint(0.30));
        }
        fill(body, &faint(0.07));
        if let Some(level) = battery {
            let full = 6.0 + 312.0 * (1.0 - f32::from(level) / 100.0);
            let color = match level {
                0..=5 => gdk::RGBA::new(0.88, 0.11, 0.14, 0.45),
                6..=15 => gdk::RGBA::new(0.90, 0.38, 0.0, 0.45),
                _ => faint(0.13),
            };
            snapshot.push_clip(&graphene::Rect::new(0.0, full, WIDTH, HEIGHT - full));
            fill(body, &color);
            snapshot.pop();
        }
        for side in [0, 1] {
            snapshot.append_stroke(&parts[side], &line, &faint(0.22));
        }
        snapshot.append_stroke(body, &line, &faint(0.38));

        // The wheel, with its light.
        let slot = graphene::Rect::new(90.0, 34.0, 20.0, 58.0);
        let slot = gsk::RoundedRect::from_rect(slot, 10.0);
        match light.filter(|color| *color != [0; 3]) {
            Some(color) => {
                imp.shown.set(color);
                let [r, g, b] = color.map(|part| f32::from(part) / 255.0);
                let bright = r.max(g).max(b);
                snapshot.append_outset_shadow(
                    &slot,
                    &gdk::RGBA::new(r, g, b, 0.75 * bright),
                    0.0,
                    0.0,
                    3.0,
                    22.0,
                );
                fill(&parts[WHEEL], &gdk::RGBA::new(r, g, b, 1.0));
            }
            None => {
                imp.shown.set([0; 3]);
                fill(&parts[WHEEL], &faint(0.30));
            }
        }
        snapshot.append_stroke(&parts[WHEEL], &line, &faint(0.45));
        fill(&parts[5], &faint(0.30));

        // The button that is being pointed out.
        for (part, strength) in [(imp.hovered.get(), 0.25), (imp.chosen.get(), 0.45)] {
            let Some(part) = part else { continue };
            let color = gdk::RGBA::new(accent.red(), accent.green(), accent.blue(), strength);
            if part != WHEEL {
                fill(&parts[part], &if part > WHEEL { accent } else { color });
            }
            snapshot.append_stroke(&parts[part], &gsk::Stroke::new(3.0), &accent);
        }

        if let Some(level) = battery {
            let text = self.create_pango_layout(Some(&format!("{level}%")));
            let mut font = pango::FontDescription::new();
            font.set_weight(pango::Weight::Semibold);
            font.set_absolute_size(f64::from(38 * pango::SCALE));
            text.set_font_description(Some(&font));
            let (width, height) = text.pixel_size();
            snapshot
                .translate(&graphene::Point::new((WIDTH - width as f32) / 2.0, 226.0 - height as f32 / 2.0));
            snapshot.append_layout(&text, &faint(if awake { 0.95 } else { 0.5 }));
        }
        snapshot.restore();
    }
}

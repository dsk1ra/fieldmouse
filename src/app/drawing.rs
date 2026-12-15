//! The mouse from above. It fills up to the battery level, its wheel glows like the real one, and its
//! buttons lead to their settings.

use std::cell::{Cell, OnceCell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use fieldmouse::protocol::{Effect, Light};
use gtk::{gdk, glib, graphene, gsk, pango};

const WIDTH: f32 = 204.0;
const HEIGHT: f32 = 360.0;

// Traced from a photo of the mouse from above.
#[rustfmt::skip]
const BODY: &str = "M99.5 12.8 L99.5 2.1 L85.8 2.1 C80.3 4.2 62.7 10.4 53.1 14.3 C43.6 18.3 32.6 24.1 28.5 \
                    26.1 C27.4 27.1 23.4 29.5 21.5 32.5 C19.6 35.6 18.5 36.9 17.3 44.2 C16.1 51.6 15 67 \
                    14.3 76.8 C13.7 86.5 13.6 98.4 13.4 102.8 C13.1 106.2 11.9 116.6 11.2 123.5 C10.5 \
                    130.5 9.7 137.8 9.3 144.3 C8.8 150.8 8.7 159.5 8.6 162.6 L11.4 167 L8.1 171.7 C8.1 \
                    175.8 8.4 187.9 8.4 196.3 C8.5 204.8 8.3 218 8.3 222.3 C7.5 229.3 3.2 251.4 3.5 263.9 \
                    C3.8 276.5 5.9 286.9 10 297.8 C14.2 308.6 19.7 319.9 28.6 328.9 C37.4 338 50.8 347.2 \
                    63 352.2 C75.2 357.1 89 358.8 102 358.8 C115 358.8 128.8 357.1 141 352.2 C153.2 347.2 \
                    166.6 338 175.4 328.9 C184.3 319.9 189.8 308.6 194 297.8 C198.1 286.9 200.1 275.7 \
                    200.5 263.9 C200.8 252.2 197.5 243.6 196.2 227.6 C194.9 211.5 193.8 192.9 192.7 167.8 \
                    C191.6 142.6 190.6 97.3 189.7 76.8 C188.7 56.2 187.9 51.6 186.7 44.2 C185.5 36.9 184.4 \
                    35.6 182.5 32.5 C180.6 29.5 176.6 27.1 175.4 26.1 C171.4 24.1 160.4 18.3 150.9 14.3 \
                    C141.3 10.4 123.7 4.2 118.2 2.1 L104.5 2.1 L104.5 12.8 Z";
#[rustfmt::skip]
const SEAMS: &str = "M175.4 26.7 C176.3 31.4 179 40.9 180.4 54.6 C181.7 68.4 183.2 89.3 183.5 109.2 C183.8 \
                     129.2 183.7 151.5 182.3 174.2 C181 197 178.4 223.9 175.3 245.8 C172.2 267.6 167.3 \
                     288.9 163.6 305.6 C159.9 322.2 155 339.1 153.2 345.9 M28.5 26.7 C27.7 31.4 25 40.9 \
                     23.6 54.6 C22.3 68.4 20.8 89.3 20.5 109.2 C20.2 129.2 20.3 151.5 21.7 174.2 C23 197 \
                     25.6 223.9 28.7 245.8 C31.8 267.6 36.7 288.9 40.4 305.6 C44.1 322.2 49 339.1 50.8 \
                     345.9 M183.1 151.1 L160.5 158.4 L132.7 166.7 L118.9 163.3 L85.1 163.3 L71.3 166.7 \
                     L43.5 158.4 L20.9 151.1 M102.5 12.8 L102.5 33.9 M102.5 95 L102.5 126.2";
/// The opening for the wheel. The light shines out around the wheel.
const SLOT: [f32; 4] = [87.7, 34.5, 31.5, 60.2];
/// In the order of protocol::BUTTONS.
#[rustfmt::skip]
const PARTS: [&str; 8] = [
    // left
    "M99.5 2.1 L85.8 2.1 C80.3 4.2 62.7 10.4 53.1 14.3 C43.6 18.3 32.6 24.1 28.5 26.1 L28.5 26.7 C27.7 \
     31.4 25 40.9 23.6 54.6 C22.3 68.4 20.9 93.2 20.5 109.2 C20 125.3 20.8 144.1 20.9 151.1 L43.5 158.4 \
     L71.3 166.7 L85.1 163.3 L102.5 163.1 L102.5 12.8 L99.5 12.8 Z",
    // right
    "M104.5 2.1 L118.2 2.1 C123.7 4.2 141.3 10.4 150.9 14.3 C160.4 18.3 171.4 24.1 175.4 26.1 L175.4 26.7 \
     C176.3 31.4 179 40.9 180.4 54.6 C181.7 68.4 183.1 93.2 183.5 109.2 C184 125.3 183.2 144.1 183.1 151.1 \
     L160.5 158.4 L132.7 166.7 L118.9 163.3 L102.5 163.1 L102.5 12.8 L104.5 12.8 Z",
    // middle, the wheel
    "M99.1 39.7 L107.7 39.7 C111.3 39.7 114.2 42.6 114.2 46.2 L114.2 86.6 C114.2 90.2 111.3 93.1 107.7 \
     93.1 L99.1 93.1 C95.6 93.1 92.6 90.2 92.6 86.6 L92.6 46.2 C92.6 42.6 95.6 39.7 99.1 39.7 Z",
    // back
    "M8.1 171.7 C8.1 175.8 8.4 187.9 8.4 196.3 C8.5 204.8 8.3 218 8.3 222.3 C9.5 220.6 14.1 217.2 15.7 212 \
     C17.3 206.8 17.7 198.3 18 191.2 C18.4 184 17.8 172.7 17.8 169.1 L12.2 169.1 Z",
    // forward
    "M13.4 102.8 C13.1 106.2 11.9 116.6 11.2 123.5 C10.5 130.5 9.7 137.8 9.3 144.3 C8.8 150.8 8.7 159.5 \
     8.6 162.6 L11.4 167 L17.8 167 C17.8 162.8 17.9 149.9 18 141.8 C18.1 133.6 19.3 124.9 18.5 118.4 C17.8 \
     111.9 14.3 105.4 13.4 102.8 Z",
    // dpi
    "M96.8 162.8 L96.8 132.7 C96.8 128.8 98.9 126.2 102.3 126.2 C105.6 126.2 107.7 128.8 107.7 132.7 \
     L107.7 162.8 Z",
    // wheel-up
    "M102.5 17 L110.3 28 L94.7 28 Z",
    // wheel-down
    "M102.5 116.4 L110.3 105.4 L94.7 105.4 Z",
];
const TREAD: &str = "M96 47 Q108 48 111 55 M96 56 Q108 57 111 64 M96 65 Q108 66 111 73 M96 74 Q108 75 111 82";
const WHEEL: usize = 2;
const BACK: usize = 3;
const FORWARD: usize = 4;
const DPI: usize = 5;

#[derive(Clone, PartialEq)]
pub struct Look {
    pub battery: Option<u8>,
    pub awake: bool,
    /// What the wheel shows right now, or None if that isn't known.
    pub light: Option<Light>,
}

pub struct Paths {
    body: gsk::Path,
    seams: gsk::Path,
    /// The opening without the wheel.
    light: gsk::Path,
    tread: gsk::Path,
    parts: Vec<gsk::Path>,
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
        pub paths: OnceCell<Paths>,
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
            let natural = if orientation == gtk::Orientation::Horizontal { 150 } else { 264 };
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

fn slot() -> gsk::RoundedRect {
    let [x, y, width, height] = SLOT;
    gsk::RoundedRect::from_rect(graphene::Rect::new(x, y, width, height), 6.5)
}

impl Drawing {
    /// `clicked` gets the number of a button.
    pub fn new(clicked: impl Fn(usize) + 'static) -> Self {
        let this: Self = glib::Object::new();
        let _ = this.imp().clicked.set(Box::new(clicked));
        let path = |text| gsk::Path::parse(text).expect("a valid path");
        let parts: Vec<gsk::Path> = PARTS.into_iter().map(path).collect();
        let light = gsk::PathBuilder::new();
        light.add_rounded_rect(&slot());
        light.add_path(&parts[WHEEL]);
        let _ = this.imp().paths.set(Paths {
            body: path(BODY),
            seams: path(SEAMS),
            light: light.to_path(),
            tread: path(TREAD),
            parts,
        });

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
        let parts = &self.imp().paths.get()?.parts;
        // The small parts lie on top of the two big ones, and can be hit a little beside them.
        let beside = |part: &usize| parts[*part].closest_point(&point, 5.0).is_some();
        let inside = |part: &usize| parts[*part].in_fill(&point, gsk::FillRule::Winding);
        let small = [DPI, WHEEL, BACK, FORWARD];
        small
            .into_iter()
            .find(|part| inside(part) || beside(part))
            .or_else(|| [0, 1].into_iter().find(inside))
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let imp = self.imp();
        let Some(Paths { body, seams, light: ring, tread, parts }) = imp.paths.get() else { return };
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
        fill(body, &faint(0.07));
        if let Some(level) = battery {
            let (top, bottom) = (2.0, HEIGHT - 1.0);
            let full = top + (bottom - top) * (1.0 - f32::from(level) / 100.0);
            let color = match level {
                0..=5 => gdk::RGBA::new(0.88, 0.11, 0.14, 0.45),
                6..=15 => gdk::RGBA::new(0.90, 0.38, 0.0, 0.45),
                _ => faint(0.13),
            };
            snapshot.push_clip(&graphene::Rect::new(0.0, full, WIDTH, HEIGHT - full));
            fill(body, &color);
            snapshot.pop();
        }
        // The button that is being pointed out. The two big ones lie below the wheel.
        let point_out = |big: bool| {
            for (part, strength) in [(imp.hovered.get(), 0.25), (imp.chosen.get(), 0.45)] {
                let Some(part) = part.filter(|part| (*part < WHEEL) == big) else { continue };
                if part != WHEEL {
                    let strength = if big { strength } else { 1.0 };
                    fill(
                        &parts[part],
                        &gdk::RGBA::new(accent.red(), accent.green(), accent.blue(), strength),
                    );
                }
                snapshot.append_stroke(&parts[part], &gsk::Stroke::new(3.0), &accent);
            }
        };
        point_out(true);
        for small in [BACK, FORWARD, DPI] {
            fill(&parts[small], &faint(0.28));
        }
        snapshot.append_stroke(seams, &line, &faint(0.22));
        snapshot.append_stroke(body, &line, &faint(0.38));

        // The wheel, and the light around it.
        let shown = light.unwrap_or([0; 3]);
        imp.shown.set(shown);
        if shown == [0; 3] {
            snapshot.append_fill(ring, gsk::FillRule::EvenOdd, &faint(0.12));
        } else {
            let [r, g, b] = shown.map(|part| f32::from(part) / 255.0);
            let glow = gdk::RGBA::new(r, g, b, 0.8 * r.max(g).max(b));
            snapshot.append_outset_shadow(&slot(), &glow, 0.0, 0.0, 3.0, 24.0);
            snapshot.append_fill(ring, gsk::FillRule::EvenOdd, &gdk::RGBA::new(r, g, b, 1.0));
        }
        fill(&parts[WHEEL], &faint(0.28));
        snapshot.append_stroke(tread, &line, &faint(0.22));

        point_out(false);

        if let Some(level) = battery {
            let text = self.create_pango_layout(Some(&format!("{level}%")));
            let mut font = pango::FontDescription::new();
            font.set_weight(pango::Weight::Semibold);
            font.set_absolute_size(f64::from(42 * pango::SCALE));
            text.set_font_description(Some(&font));
            let (width, height) = text.pixel_size();
            snapshot
                .translate(&graphene::Point::new((WIDTH - width as f32) / 2.0, 258.0 - height as f32 / 2.0));
            snapshot.append_layout(&text, &faint(if awake { 0.95 } else { 0.5 }));
        }
        snapshot.restore();
    }
}

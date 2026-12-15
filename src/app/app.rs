//! The window: the mouse and the list of pages on the left, the page on the right.

use std::cell::{Cell, OnceCell, RefCell};
use std::mem::discriminant;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use adw::prelude::*;
use fieldmouse::change::Change;
use fieldmouse::config::Config;
use fieldmouse::device::{Error, State};
use fieldmouse::protocol::{Buttons, Effect, Event, Light};
use fieldmouse::watcher::{News, watch};
use fieldmouse::{APP_ID, VERSION};
use gtk::{gio, glib};

use crate::drawing::{Drawing, Look};
use crate::pages;
use crate::worker::{self, Request, Update};

/// What the window shows.
#[derive(Default)]
pub struct Model {
    /// The last thing the mouse said. It stays while the mouse sleeps.
    pub state: Option<State>,
    pub error: Option<Error>,
    pub config: Config,
    pub rate: Option<u16>,
    pub busy: bool,
}

impl Model {
    pub fn high_efficiency(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.power.high_efficiency)
    }

    /// Show a change right away. The mouse's own answer follows.
    fn expect(&mut self, change: &Change) {
        match change {
            Change::Light(light) => return self.config.light = Some(light.clone()),
            Change::Buttons(buttons) => return self.config.buttons = Some(buttons.clone()),
            _ => {}
        }
        let Some(state) = &mut self.state else { return };
        match change {
            Change::Dpi(dpi) => state.dpi = dpi.clone(),
            Change::Debounce(debounce) => state.debounce = *debounce,
            Change::Polling(hz) => state.polling = *hz,
            Change::HighEfficiency(true) => {
                self.config.polling = Some(state.polling);
                (state.power.high_efficiency, state.polling) = (true, 125);
            }
            Change::HighEfficiency(false) => {
                state.power.high_efficiency = false;
                state.polling = self.config.polling.unwrap_or(1000);
            }
            Change::SmartLight(on) => state.power.smart_light = if *on { 100 } else { 0 },
            Change::SleepMinutes(minutes) => state.power.sleep = minutes * 60,
            Change::Everything(settings) => {
                state.dpi = settings.dpi.clone();
                state.debounce = settings.debounce;
                state.power = settings.power;
                state.polling = if settings.power.high_efficiency { 125 } else { settings.polling };
                self.config.light = Some(settings.light.clone());
                self.config.buttons = Some(settings.buttons.clone());
            }
            Change::FactoryReset => {
                self.config.light = None;
                self.config.buttons = Some(Buttons::default());
            }
            Change::Light(_) | Change::Buttons(_) => {}
        }
    }
}

type Refresh = Box<dyn Fn(&Model)>;

pub struct App {
    pub window: adw::ApplicationWindow,
    pub drawing: Drawing,
    toasts: adw::ToastOverlay,
    places: gtk::ListBox,
    requests: mpsc::Sender<Request>,
    sent: Cell<u32>,
    /// A change waits for a moment, in case it is followed by a better one.
    waiting: RefCell<Option<(glib::SourceId, Change)>>,
    model: RefCell<Model>,
    /// Set while the widgets are being updated, so that this doesn't count as somebody changing them.
    updating: Cell<bool>,
    refreshes: RefCell<Vec<Refresh>>,
    /// Puts the focus on the setting of one of the mouse's buttons.
    pub focus_button: OnceCell<Box<dyn Fn(usize)>>,
    /// Keeps the program running until the last change is in the mouse.
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
}

impl App {
    pub fn on_refresh(&self, refresh: impl Fn(&Model) + 'static) {
        self.refreshes.borrow_mut().push(Box::new(refresh));
    }

    pub fn read<T>(&self, read: impl FnOnce(&Model) -> T) -> T {
        read(&self.model.borrow())
    }

    pub fn updating(&self) -> bool {
        self.updating.get()
    }

    fn update(&self, edit: impl FnOnce(&mut Model)) {
        edit(&mut self.model.borrow_mut());
        self.updating.set(true);
        let model = self.model.borrow();
        for refresh in self.refreshes.borrow().iter() {
            refresh(&model);
        }
        self.updating.set(false);
    }

    /// Put the widgets back to what the settings are.
    pub fn redraw(&self) {
        self.update(|_| ());
    }

    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(text).use_markup(false).timeout(6).build());
    }

    pub fn change(self: &Rc<Self>, change: Change) {
        self.update(|model| {
            model.expect(&change);
            model.busy = true;
        });
        if let Some((timer, old)) = self.waiting.take() {
            timer.remove();
            if discriminant(&old) != discriminant(&change) {
                self.send(Request::Change(old));
            }
        }
        let app = self.clone();
        let timer = glib::timeout_add_local_once(Duration::from_millis(200), move || {
            if let Some((_, change)) = app.waiting.take() {
                app.send(Request::Change(change));
            }
        });
        self.waiting.replace(Some((timer, change)));
    }

    pub fn send(&self, request: Request) {
        self.sent.set(self.sent.get() + 1);
        if !matches!(request, Request::Refresh) {
            self.update(|model| model.busy = true);
            self.hold.replace(self.window.application().map(|application| application.hold()));
        }
        let _ = self.requests.send(request);
    }

    fn flush(&self) {
        if let Some((timer, change)) = self.waiting.take() {
            timer.remove();
            self.send(Request::Change(change));
        }
    }

    fn receive(&self, update: Update) {
        match update {
            Update::Failed(error) => self.toast(&error.to_string()),
            Update::Message(text) => self.toast(text),
            // Older than what the window already shows.
            Update::Now { done, .. } if done < self.sent.get() || self.waiting.borrow().is_some() => {}
            Update::Now { state, config, .. } => {
                self.update(|model| {
                    model.busy = false;
                    model.error = state.as_ref().err().cloned();
                    model.state = state.ok().or(model.state.take());
                    match *config {
                        Ok(config) => model.config = config,
                        Err(error) => self.toast(&error.to_string()),
                    }
                });
                self.hold.take();
            }
            Update::News(News::Rate(rate)) => self.update(|model| model.rate = rate),
            Update::News(News::Mouse(Event::Dpi(preset)))
                if self.read(|model| {
                    let known =
                        model.state.as_ref().is_some_and(|s| usize::from(preset) <= s.dpi.presets.len());
                    known && model.error.is_none()
                }) =>
            {
                // The DPI button was pressed. While a change is under way this may be old news.
                if !self.read(|model| model.busy) {
                    self.update(|model| model.state.iter_mut().for_each(|state| state.dpi.active = preset));
                }
            }
            Update::News(_) => self.send(Request::Refresh),
        }
    }

    /// Go to a page, as if it was clicked.
    pub fn go(&self, page: usize) {
        if let Some(row) = self.places.row_at_index(page as i32) {
            self.places.select_row(Some(&row));
            row.activate();
        }
    }
}

fn status(model: &Model) -> &'static str {
    match &model.error {
        _ if model.busy => "Saving…",
        None if model.state.is_some() => "Connected",
        None => "Connecting…",
        Some(Error::Asleep) => "Asleep",
        Some(_) => "Not connected",
    }
}

pub fn open(application: &adw::Application) {
    let (updates, received) = async_channel::unbounded();
    let requests = worker::start(updates.clone());
    let measuring = Arc::new(AtomicBool::new(false));
    watch(Some(measuring.clone()), move |news| updates.send_blocking(Update::News(news)).is_ok());

    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title("Fieldmouse")
        .icon_name(APP_ID)
        .default_width(880)
        .default_height(660)
        .width_request(340)
        .height_request(360)
        .build();

    let app = Rc::new_cyclic(|app: &std::rc::Weak<App>| {
        let app = app.clone();
        App {
            drawing: Drawing::new(move |part| {
                if let Some(app) = app.upgrade() {
                    pages::show_button(&app, part);
                }
            }),
            window: window.clone(),
            toasts: adw::ToastOverlay::new(),
            places: gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::Browse)
                .css_classes(["navigation-sidebar", "places"])
                .build(),
            requests,
            sent: Cell::new(0),
            waiting: RefCell::default(),
            model: RefCell::default(),
            updating: Cell::new(false),
            refreshes: RefCell::default(),
            focus_button: OnceCell::new(),
            hold: RefCell::default(),
        }
    });

    // ---- the right side

    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    let pages = pages::all(&app);
    for (name, page) in &pages {
        stack.add_named(page, Some(name));
        let label = gtk::Label::builder().label(*name).xalign(0.0).build();
        app.places.append(&label);
    }
    let problem = adw::StatusPage::new();
    let allow = gtk::Button::builder().label("Allow access…").halign(gtk::Align::Center).build();
    allow.add_css_class("pill");
    allow.add_css_class("suggested-action");
    let weak = Rc::downgrade(&app);
    allow.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            app.send(Request::AllowAccess);
        }
    });
    problem.set_child(Some(&allow));
    let either = gtk::Stack::new();
    either.add_named(&stack, Some("pages"));
    either.add_named(&problem, Some("problem"));

    let banner = adw::Banner::new("The mouse is asleep. Move it to change its settings.");
    let right = adw::ToolbarView::new();
    right.add_top_bar(&adw::HeaderBar::new());
    right.add_top_bar(&banner);
    right.set_content(Some(&either));
    let content = adw::NavigationPage::new(&right, "Sensitivity");

    // ---- the left side

    let caption = gtk::Label::builder().css_classes(["dim-label", "status"]).build();
    let left_box =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_bottom(12).build();
    app.drawing.set_margin_top(6);
    app.drawing.set_halign(gtk::Align::Center);
    caption.set_margin_bottom(12);
    left_box.append(&app.drawing);
    left_box.append(&caption);
    left_box.append(&app.places);
    let scroll =
        gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&left_box).build();
    let menu = gio::Menu::new();
    menu.append(Some("_About Fieldmouse"), Some("win.about"));
    let menu = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .primary(true)
        .tooltip_text("Main menu")
        .build();
    let header = adw::HeaderBar::new();
    header.pack_end(&menu);
    let left = adw::ToolbarView::new();
    left.add_top_bar(&header);
    left.set_content(Some(&scroll));

    let split = adw::NavigationSplitView::builder()
        .sidebar(&adw::NavigationPage::new(&left, "Fieldmouse"))
        .content(&content)
        .min_sidebar_width(230.0)
        .max_sidebar_width(250.0)
        .build();
    app.toasts.set_child(Some(&split));
    window.set_content(Some(&app.toasts));
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        600.0,
        adw::LengthUnit::Sp,
    ));
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);

    let names: Vec<&str> = pages.iter().map(|(name, _)| *name).collect();
    let (shown, weak) = (stack.clone(), Rc::downgrade(&app));
    app.places.connect_row_selected(move |_, row| {
        let (Some(row), Some(app)) = (row, weak.upgrade()) else { return };
        let name = names[row.index() as usize];
        shown.set_visible_child_name(name);
        content.set_title(name);
        app.drawing.choose(None);
    });
    app.places.connect_row_activated(move |_, _| split.set_show_content(true));

    // ---- what changes

    let drawing = app.drawing.clone();
    app.on_refresh(move |model| {
        caption.set_label(status(model));
        let usable = matches!(model.error, None | Some(Error::Asleep)) && model.state.is_some();
        banner.set_revealed(usable && model.error.is_some());
        either.set_visible_child_name(if usable { "pages" } else { "problem" });
        allow.set_visible(model.error == Some(Error::NoAccess));
        let (title, icon) = match &model.error {
            None => ("", ""),
            Some(Error::Asleep) => ("The mouse is asleep", "input-mouse-symbolic"),
            Some(Error::NoReceiver) => ("No receiver", "input-mouse-symbolic"),
            Some(Error::Bluetooth) => ("Connected over Bluetooth", "bluetooth-symbolic"),
            Some(Error::NoAccess) => ("Access needed", "changes-prevent-symbolic"),
            Some(_) => ("Something went wrong", "dialog-warning-symbolic"),
        };
        problem.set_title(title);
        problem.set_icon_name(Some(icon).filter(|icon| !icon.is_empty()));
        problem.set_description(
            match &model.error {
                Some(Error::Asleep) => Some("Move it, or switch it on.".into()),
                Some(Error::NoAccess) => Some("Your account can't open the mouse's receiver yet.".into()),
                error => error.as_ref().map(ToString::to_string),
            }
            .as_deref(),
        );
        drawing.show(Look {
            battery: model.state.as_ref().map(|state| state.battery).filter(|_| usable),
            awake: model.error.is_none() && model.state.is_some(),
            light: if model.high_efficiency() {
                Some(Light { effect: Effect::Off, ..Light::default() })
            } else {
                model.config.light.clone()
            },
        });
    });

    // The rate is measured only while somebody is looking at it.
    let (seen, page) = (window.clone(), stack.clone());
    let measure = move || {
        let looking = seen.is_active() && page.visible_child_name().as_deref() == Some("Sensitivity");
        measuring.store(looking, Ordering::Relaxed);
    };
    let again = measure.clone();
    stack.connect_visible_child_name_notify(move |_| again());
    let weak = Rc::downgrade(&app);
    window.connect_is_active_notify(move |window| {
        measure();
        let Some(app) = weak.upgrade() else { return };
        app.drawing.animate();
        if window.is_active() {
            app.send(Request::Refresh); // the command line or the tray may have changed something
        }
    });
    let weak = Rc::downgrade(&app);
    window.connect_close_request(move |_| {
        weak.upgrade().inspect(|app| app.flush());
        glib::Propagation::Proceed
    });
    let about = gio::ActionEntry::builder("about").activate(|window, _, _| show_about(window)).build();
    window.add_action_entries([about]);

    app.places.select_row(app.places.row_at_index(0).as_ref());
    app.redraw();
    app.send(Request::Refresh);
    window.present();

    glib::spawn_future_local(async move {
        while let Ok(update) = received.recv().await {
            app.receive(update);
            // The window is gone and everything is saved.
            if app.hold.borrow().is_none() && app.window.application().is_none() {
                break;
            }
        }
    });
}

fn show_about(window: &adw::ApplicationWindow) {
    let about = adw::AboutDialog::builder()
        .application_name("Fieldmouse")
        .application_icon(APP_ID)
        .version(VERSION)
        .developer_name("dsk1ra")
        .license_type(gtk::License::MitX11)
        .website("https://github.com/dsk1ra/fieldmouse")
        .issue_url("https://github.com/dsk1ra/fieldmouse/issues")
        .comments(
            "Settings for the SteelSeries Rival 3 Wireless.\n\nNot affiliated with SteelSeries. Rival and \
             SteelSeries are trademarks of SteelSeries ApS.",
        )
        .build();
    about.add_acknowledgement_section(
        Some("Protocol research"),
        &[
            "Mousework https://github.com/mlkonrad/mousework",
            "ssmouse https://github.com/ViktorPetrov0605/ssmouse",
            "rivalcfg https://github.com/flozz/rivalcfg",
            "OpenRGB https://openrgb.org",
        ],
    );
    about.present(Some(window));
}

//! The pages. Each builds its widgets once and tells the app how to bring them up to date.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use fieldmouse::change::Change;
use fieldmouse::protocol::{
    ACTIONS, Action, BUTTONS, Buttons, CYCLE_SECONDS, Color, DEBOUNCE_MS, DPI_MAX, DPI_MIN, DPI_PRESETS,
    DPI_STEP, Debounce, Dpi, Effect, FADE_MS, Light, MEDIA, POLLING, RAINBOW, SLEEP_MINUTES, Settings,
};
use fieldmouse::startup;
use gtk::{gdk, gio};

use crate::app::{App, Model};
use crate::shortcut;
use crate::worker::Request;

const BUTTONS_PAGE: usize = 1;

pub fn all(app: &Rc<App>) -> [(&'static str, adw::PreferencesPage); 6] {
    [
        ("Sensitivity", sensitivity(app)),
        ("Buttons", buttons(app)),
        ("Light", light(app)),
        ("Power", power(app)),
        ("Profiles", profiles(app)),
        ("Connection", connection(app)),
    ]
}

// ---- small helpers

fn page(groups: &[&adw::PreferencesGroup]) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    groups.iter().for_each(|group| page.add(*group));
    page
}

fn group(title: &str, description: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder().title(title).description(description).build()
}

fn spin(title: &str, subtitle: &str, low: f64, high: f64, step: f64) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(low, high, step);
    row.set_title(title);
    row.set_subtitle(subtitle);
    row
}

fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    let button =
        gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).valign(gtk::Align::Center).build();
    button.add_css_class("flat");
    button
}

fn text_button(label: &str) -> gtk::Button {
    gtk::Button::builder().label(label).valign(gtk::Align::Center).build()
}

/// A row that only says something, with a button.
fn button_row(title: &str, subtitle: &str, button: &gtk::Button) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
    row.add_suffix(button);
    row
}

/// Runs when a widget is changed by a person and not by the app itself.
fn changed(app: &Rc<App>, run: impl Fn(&Rc<App>) + 'static) -> impl Fn() + 'static {
    let app = Rc::downgrade(app);
    move || {
        if let Some(app) = app.upgrade().filter(|app| !app.updating()) {
            run(&app);
        }
    }
}

/// Ask before something that can't be undone.
fn confirm(app: &Rc<App>, heading: &str, body: &str, verb: &str, run: impl Fn(&Rc<App>) + 'static) {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_responses(&[("cancel", "_Cancel"), ("do", verb)]);
    dialog.set_close_response("cancel");
    dialog.set_response_appearance("do", adw::ResponseAppearance::Destructive);
    let run = changed(app, run);
    dialog.connect_response(Some("do"), move |_, _| run());
    dialog.present(Some(&app.window));
}

// ---- sensitivity

fn sensitivity(app: &Rc<App>) -> adw::PreferencesPage {
    let set_dpi = |app: &Rc<App>, edit: &dyn Fn(&mut Dpi)| {
        if let Some(mut dpi) = app.read(|model| model.state.as_ref().map(|state| state.dpi.clone())) {
            edit(&mut dpi);
            app.change(Change::Dpi(dpi));
        }
    };

    let presets = group("DPI presets", "The button behind the wheel switches between them.");
    let add = icon_button("list-add-symbolic", "Add preset");
    add.connect_clicked({
        let run = changed(app, move |app| {
            set_dpi(app, &|dpi| {
                let next = dpi.presets.last().map_or(800, |last| (last * 2).min(DPI_MAX));
                dpi.presets.push(next);
            });
        });
        move |_| run()
    });
    presets.set_header_suffix(Some(&add));
    let first = gtk::CheckButton::new();
    let rows: Vec<_> = (0..DPI_PRESETS)
        .map(|i| {
            let row = spin(&format!("Preset {}", i + 1), "", DPI_MIN.into(), DPI_MAX.into(), DPI_STEP.into());
            row.adjustment().set_page_increment(1000.0);
            let active = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .tooltip_text("Use this preset now")
                .css_classes(["selection-mode"])
                .build();
            active.set_group(Some(&first));
            let remove = icon_button("user-trash-symbolic", "Remove preset");
            row.add_prefix(&active);
            row.add_suffix(&remove);
            row.connect_value_notify({
                let value = row.downgrade();
                let run = changed(app, move |app| {
                    if let Some(row) = value.upgrade() {
                        // Typed values can lie between two steps.
                        let dpi = (row.value() / f64::from(DPI_STEP)).round() as u16 * DPI_STEP;
                        set_dpi(app, &|all| all.presets[i] = dpi);
                    }
                });
                move |_| run()
            });
            active.connect_toggled({
                let run = changed(app, move |app| set_dpi(app, &|dpi| dpi.active = i as u8 + 1));
                move |check| {
                    if check.is_active() {
                        run();
                    }
                }
            });
            remove.connect_clicked({
                let run = changed(app, move |app| {
                    set_dpi(app, &|dpi| {
                        dpi.presets.remove(i);
                        if usize::from(dpi.active) > i + 1 || usize::from(dpi.active) > dpi.presets.len() {
                            dpi.active -= 1;
                        }
                    });
                });
                move |_| run()
            });
            presets.add(&row);
            (row, active, remove)
        })
        .collect();

    let rate = group("Polling rate", "How often the mouse reports its position. A lower rate saves battery.");
    let rates = adw::ToggleGroup::builder().homogeneous(true).css_classes(["wide"]).build();
    for hz in POLLING.iter().rev() {
        rates.add(adw::Toggle::builder().name(hz.to_string()).label(format!("{hz} Hz")).build());
    }
    rates.connect_active_name_notify({
        let rates = rates.downgrade();
        let run = changed(app, move |app| {
            let name = rates.upgrade().and_then(|rates| rates.active_name());
            if let Some(hz) = name.and_then(|name| name.parse().ok()) {
                app.change(Change::Polling(hz));
            }
        });
        move |_| run()
    });
    rate.add(&rates);
    let measured = adw::ActionRow::builder().title("Measured").margin_top(12).build();
    let measured_value = gtk::Label::builder().css_classes(["status", "dim-label"]).build();
    measured.add_suffix(&measured_value);
    let measured_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .margin_top(12)
        .build();
    measured.set_margin_top(0);
    measured_list.append(&measured);
    rate.add(&measured_list);

    let clicks = group("Click response", "Lower values react faster. Raise them if one click counts as two.");
    let (low, high) = (f64::from(*DEBOUNCE_MS.start()), f64::from(*DEBOUNCE_MS.end()));
    let press = spin("Press", "Milliseconds, 6 is normal", low, high, 1.0);
    let release = spin("Release", "Milliseconds, 20 is normal", low, high, 1.0);
    for row in [&press, &release] {
        let (press, release) = (press.downgrade(), release.downgrade());
        let run = changed(app, move |app| {
            if let (Some(press), Some(release)) = (press.upgrade(), release.upgrade()) {
                let debounce = Debounce { press: press.value() as u8, release: release.value() as u8 };
                app.change(Change::Debounce(debounce));
            }
        });
        row.connect_value_notify(move |_| run());
        clicks.add(row);
    }

    let built = page(&[&presets, &rate, &clicks]);
    app.on_refresh(move |model| {
        let Some(state) = &model.state else { return };
        add.set_sensitive(state.dpi.presets.len() < DPI_PRESETS);
        for (i, (row, active, remove)) in rows.iter().enumerate() {
            let dpi = state.dpi.presets.get(i);
            row.set_visible(dpi.is_some());
            remove.set_visible(state.dpi.presets.len() > 1);
            if let Some(dpi) = dpi {
                row.set_value(f64::from(*dpi));
            }
            active.set_active(usize::from(state.dpi.active) == i + 1);
        }
        rates.set_active_name(Some(&state.polling.to_string()));
        rates.set_sensitive(!state.power.high_efficiency);
        rate.set_description(Some(if state.power.high_efficiency {
            "High Efficiency Mode holds it at 125 Hz. You can turn that off under Power."
        } else {
            "How often the mouse reports its position. A lower rate saves battery."
        }));
        measured_value.set_label(&model.rate.map_or("Move the mouse".into(), |hz| format!("{hz} Hz")));
        press.set_value(state.debounce.press.into());
        release.set_value(state.debounce.release.into());
    });
    built
}

// ---- buttons

/// The mouse has no command to read its buttons and its light.
const NOT_REPORTED: &str = "As last set on this computer";
const SHORTCUT: &str = "Keyboard shortcut…";

/// Go to a button's setting, from the drawing.
pub fn show_button(app: &Rc<App>, part: usize) {
    app.go(BUTTONS_PAGE);
    app.drawing.choose(Some(part));
    if let Some(focus) = app.focus_button.get() {
        focus(part);
    }
}

fn buttons(app: &Rc<App>) -> adw::PreferencesPage {
    let set = |app: &Rc<App>, i: usize, action: Action| {
        let buttons = app.read(|model| model.config.buttons.clone().unwrap_or_default());
        match buttons.with(i, action) {
            Ok(buttons) => app.change(Change::Buttons(buttons)),
            Err(error) => {
                app.toast(&error.to_string());
                app.redraw();
            }
        }
    };
    let group = group("What the buttons do", NOT_REPORTED);
    let reset = text_button("Reset");
    reset.add_css_class("flat");
    reset.set_tooltip_text(Some("Back to the normal buttons"));
    let again = text_button("Apply again");
    again.add_css_class("flat");
    again.set_tooltip_text(Some("Send this to the mouse, in case another program changed it"));
    let tools = gtk::Box::builder().spacing(6).build();
    tools.append(&again);
    tools.append(&reset);
    group.set_header_suffix(Some(&tools));
    reset.connect_clicked({
        let run = changed(app, |app| app.change(Change::Buttons(Buttons::default())));
        move |_| run()
    });
    again.connect_clicked({
        let run = changed(app, |app| {
            let buttons = app.read(|model| model.config.buttons.clone().unwrap_or_default());
            app.change(Change::Buttons(buttons));
        });
        move |_| run()
    });

    // Every list holds the same actions, then this button's own shortcut if it has one.
    let known: Vec<&str> = ACTIONS.iter().chain(&MEDIA).map(|(name, ..)| *name).collect();
    let rows: Vec<_> = BUTTONS
        .iter()
        .enumerate()
        .map(|(i, (_, label, _))| {
            let labels: Vec<&str> = ACTIONS.iter().chain(&MEDIA).map(|(_, label, _)| *label).collect();
            let list = gtk::StringList::new(&labels);
            list.append(SHORTCUT);
            let row = adw::ComboRow::builder().title(*label).model(&list).build();
            row.connect_selected_notify({
                let (combo, list, known) = (row.downgrade(), list.clone(), known.clone());
                let run = changed(app, move |app| {
                    let Some(row) = combo.upgrade() else { return };
                    let choice = row.selected();
                    if let Some(name) = known.get(choice as usize) {
                        set(app, i, name.parse().expect("a known action"));
                    } else if choice + 1 == list.n_items() {
                        let weak = Rc::downgrade(app);
                        shortcut::ask(&app.window, move |action| {
                            let Some(app) = weak.upgrade() else { return };
                            match action {
                                Some(action) => set(&app, i, action),
                                None => app.redraw(), // back to what it was
                            }
                        });
                    }
                });
                move |_| run()
            });
            // Show on the drawing which button this is.
            let hover = gtk::EventControllerMotion::new();
            let (drawing, left) = (app.drawing.clone(), app.drawing.clone());
            hover.connect_enter(move |_, _, _| drawing.choose(Some(i)));
            hover.connect_leave(move |_| left.choose(None));
            row.add_controller(hover);
            let focus = gtk::EventControllerFocus::new();
            let (drawing, left) = (app.drawing.clone(), app.drawing.clone());
            focus.connect_enter(move |_| drawing.choose(Some(i)));
            focus.connect_leave(move |_| left.choose(None));
            row.add_controller(focus);
            group.add(&row);
            (row, list)
        })
        .collect();

    let targets: Vec<_> = rows.iter().map(|(row, _)| row.downgrade()).collect();
    let _ = app.focus_button.set(Box::new(move |part| {
        targets[part].upgrade().map(|row| row.grab_focus());
    }));

    let built = page(&[&group]);
    app.on_refresh(move |model| {
        let buttons = model.config.buttons.clone().unwrap_or_default();
        reset.set_sensitive(buttons != Buttons::default());
        for (i, (row, list)) in rows.iter().enumerate() {
            let action = buttons.get(i);
            let own = known.len() as u32;
            let choice = known.iter().position(|name| *name == action.as_str()).map(|at| at as u32);
            // The shortcut sits between the known actions and the last line.
            let wanted: &[&str] = &[&action.label()];
            let wanted = if choice.is_none() { wanted } else { &[] };
            let present = list.n_items() - own - 1;
            if present != wanted.len() as u32
                || (present == 1 && list.string(own).as_deref() != Some(wanted[0]))
            {
                list.splice(own, present, wanted);
            }
            row.set_selected(choice.unwrap_or(own));
        }
    });
    built
}

// ---- light

fn rgba(color: Color) -> gdk::RGBA {
    let [r, g, b] = color.0.map(|part| f32::from(part) / 255.0);
    gdk::RGBA::new(r, g, b, 1.0)
}

fn color_button(title: &str) -> gtk::ColorDialogButton {
    let dialog = gtk::ColorDialog::builder().title(title).with_alpha(false).build();
    gtk::ColorDialogButton::builder().dialog(&dialog).valign(gtk::Align::Center).build()
}

fn picked(button: &gtk::ColorDialogButton) -> Color {
    let color = button.rgba();
    Color([color.red(), color.green(), color.blue()].map(|part| (part * 255.0).round() as u8))
}

fn light(app: &Rc<App>) -> adw::PreferencesPage {
    fn set(app: &Rc<App>, edit: impl FnOnce(&mut Light)) {
        let mut light = app.read(|model| model.config.light.clone().unwrap_or_default());
        edit(&mut light);
        app.change(Change::Light(light));
    }

    let effect = group("Wheel light", "");
    let effects = adw::ToggleGroup::builder().homogeneous(true).css_classes(["wide"]).build();
    for (name, label) in [
        ("off", "Off"),
        ("steady", "Steady"),
        ("breathe", "Breathe"),
        ("shift", "Shift"),
        ("reactive", "Reactive"),
    ] {
        effects.add(adw::Toggle::builder().name(name).label(label).build());
    }
    effects.connect_active_name_notify({
        let effects = effects.downgrade();
        let run = changed(app, move |app| {
            let name = effects.upgrade().and_then(|effects| effects.active_name());
            let Some((effect, _)) = Effect::ALL.iter().find(|(_, effect)| Some(*effect) == name.as_deref())
            else {
                return;
            };
            set(app, |light| {
                light.effect = *effect;
                light.colors.truncate(effect.colors().max(1));
                if *effect == Effect::Shift && light.colors.len() < 2 {
                    light.colors = RAINBOW.into();
                }
            });
        });
        move |_| run()
    });
    effect.add(&effects);
    let again = text_button("Apply again");
    again.add_css_class("flat");
    again.set_tooltip_text(Some("Send this to the mouse, in case another program changed it"));
    again.connect_clicked({
        let run = changed(app, |app| set(app, |_| ()));
        move |_| run()
    });
    effect.set_header_suffix(Some(&again));

    let colors = group("Colors", "");
    let add = icon_button("list-add-symbolic", "Add color");
    let rainbow = text_button("Rainbow");
    rainbow.add_css_class("flat");
    let tools = gtk::Box::builder().spacing(6).build();
    tools.append(&rainbow);
    tools.append(&add);
    colors.set_header_suffix(Some(&tools));
    add.connect_clicked({
        let run = changed(app, |app| {
            set(app, |light| {
                let next = RAINBOW.into_iter().find(|color| !light.colors.contains(color));
                light.colors.push(next.unwrap_or(RAINBOW[0]));
            });
        });
        move |_| run()
    });
    rainbow.connect_clicked({
        let run = changed(app, |app| set(app, |light| light.colors = RAINBOW.into()));
        move |_| run()
    });
    let rows: Vec<_> = (0..Effect::Shift.colors())
        .map(|i| {
            let row = adw::ActionRow::new();
            let button = color_button("Wheel color");
            let remove = icon_button("user-trash-symbolic", "Remove color");
            row.add_suffix(&button);
            row.add_suffix(&remove);
            row.set_activatable_widget(Some(&button));
            button.connect_rgba_notify({
                let button = button.downgrade();
                let run = changed(app, move |app| {
                    if let Some(button) = button.upgrade() {
                        set(app, |light| light.colors[i] = picked(&button));
                    }
                });
                move |_| run()
            });
            remove.connect_clicked({
                let run = changed(app, move |app| set(app, |light| _ = light.colors.remove(i)));
                move |_| run()
            });
            colors.add(&row);
            (row, button, remove)
        })
        .collect();

    let flash_row = adw::ActionRow::builder().title("Click color").build();
    let flash = color_button("Click color");
    flash_row.add_suffix(&flash);
    flash_row.set_activatable_widget(Some(&flash));
    flash.connect_rgba_notify({
        let flash = flash.downgrade();
        let run = changed(app, move |app| {
            if let Some(flash) = flash.upgrade() {
                set(app, |light| light.flash = picked(&flash));
            }
        });
        move |_| run()
    });
    colors.add(&flash_row);

    let time = group("Timing", "");
    let cycle =
        spin("One cycle", "Seconds", f64::from(*CYCLE_SECONDS.start()), f64::from(*CYCLE_SECONDS.end()), 1.0);
    cycle.connect_value_notify({
        let cycle = cycle.downgrade();
        let run = changed(app, move |app| {
            if let Some(cycle) = cycle.upgrade() {
                set(app, |light| light.seconds = cycle.value() as u16);
            }
        });
        move |_| run()
    });
    let fade = spin(
        "Fade after a click",
        "Milliseconds",
        f64::from(*FADE_MS.start()),
        f64::from(*FADE_MS.end()),
        100.0,
    );
    fade.connect_value_notify({
        let fade = fade.downgrade();
        let run = changed(app, move |app| {
            if let Some(fade) = fade.upgrade() {
                set(app, |light| light.fade = fade.value() as u16);
            }
        });
        move |_| run()
    });
    time.add(&cycle);
    time.add(&fade);

    let built = page(&[&effect, &colors, &time]);
    app.on_refresh(move |model| {
        let light = model.config.light.clone().unwrap_or_default();
        let effect_name =
            Effect::ALL.iter().find(|(effect, _)| *effect == light.effect).map(|(_, name)| *name);
        effects.set_active_name(effect_name.filter(|_| model.config.light.is_some()));
        let reactive = light.effect == Effect::Reactive;
        let smart = model.state.as_ref().is_some_and(|state| state.power.smart_light > 0);
        effect.set_description(Some(if model.high_efficiency() {
            "High Efficiency Mode keeps the light off. You can turn that off under Power."
        } else if model.config.light.is_none() {
            "Not set from this computer yet"
        } else if reactive && smart {
            "Turn off smart illumination under Power to see the clicks."
        } else {
            NOT_REPORTED
        }));
        again.set_sensitive(model.config.light.is_some());
        let most = light.effect.colors();
        let single = most == 1;
        colors.set_visible(most > 0 && model.config.light.is_some());
        colors.set_title(if single { "Color" } else { "Colors" });
        tools.set_visible(!single);
        add.set_sensitive(light.colors.len() < most);
        for (i, (row, button, remove)) in rows.iter().enumerate() {
            let color = light.colors.get(i).filter(|_| i < most);
            row.set_visible(color.is_some());
            remove.set_visible(light.colors.len() > 1 && !single);
            if let Some(color) = color {
                button.set_rgba(&rgba(*color));
                row.set_title(&match (reactive, single) {
                    (true, _) => "Resting color".into(),
                    (_, true) => "Wheel color".into(),
                    _ => format!("Color {}", i + 1),
                });
                row.set_subtitle(&color.to_string());
            }
        }
        flash_row.set_visible(reactive);
        flash.set_rgba(&rgba(light.flash));
        flash_row.set_subtitle(&light.flash.to_string());
        time.set_visible((light.effect.loops() || reactive) && model.config.light.is_some());
        cycle.set_visible(light.effect.loops());
        cycle.set_value(light.seconds.into());
        fade.set_visible(reactive);
        fade.set_value(light.fade.into());
    });
    built
}

// ---- power

fn power(app: &Rc<App>) -> adw::PreferencesPage {
    let switch = |title: &str, subtitle: &str, run: fn(&Rc<App>, bool)| {
        let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).build();
        let state = row.downgrade();
        let run = changed(app, move |app| {
            if let Some(row) = state.upgrade() {
                run(app, row.is_active());
            }
        });
        row.connect_active_notify(move |_| run());
        row
    };
    let battery = group("Battery life", "");
    let efficiency =
        switch("High Efficiency Mode", "125 Hz and no light, for the longest battery life", |app, on| {
            app.change(Change::HighEfficiency(on))
        });
    let smart = switch("Smart illumination", "Turns the wheel light off while the mouse moves", |app, on| {
        app.change(Change::SmartLight(on))
    });
    let sleep = spin(
        "Sleep after",
        "Minutes without moving",
        f64::from(*SLEEP_MINUTES.start()),
        f64::from(*SLEEP_MINUTES.end()),
        1.0,
    );
    sleep.connect_value_notify({
        let sleep = sleep.downgrade();
        let run = changed(app, move |app| {
            if let Some(sleep) = sleep.upgrade() {
                app.change(Change::SleepMinutes(sleep.value() as u16));
            }
        });
        move |_| run()
    });
    let level = adw::ActionRow::builder().title("Battery").build();
    let percent = gtk::Label::builder().css_classes(["status", "dim-label"]).build();
    level.add_suffix(&percent);
    battery.add(&level);
    battery.add(&efficiency);
    battery.add(&smart);
    battery.add(&sleep);

    let background = group("In the background", "");
    let tray = switch(
        "Tray icon",
        "Shows the battery level and warns at 15% and 5%. Starts when you log in.",
        |app, on| app.send(Request::Tray(on)),
    );
    background.add(&tray);

    let built = page(&[&battery, &background]);
    app.on_refresh(move |model| {
        if !model.busy {
            tray.set_active(startup::tray_enabled());
        }
        let Some(state) = &model.state else { return };
        percent.set_label(&format!("{}%", state.battery));
        level.set_subtitle(&if state.battery_now == state.battery {
            "Measured by the mouse when it connects".into()
        } else {
            format!("Reads {}% under load. This is the highest of the last 24 hours.", state.battery_now)
        });
        efficiency.set_active(state.power.high_efficiency);
        smart.set_active(state.power.smart_light > 0);
        smart.set_sensitive(!state.power.high_efficiency);
        sleep.set_value(f64::from(state.power.sleep / 60));
    });
    built
}

// ---- profiles

fn summary(settings: &Settings) -> String {
    let rate = if settings.power.high_efficiency {
        "High Efficiency".into()
    } else {
        format!("{} Hz", settings.polling)
    };
    let effect =
        Effect::ALL.iter().find(|(effect, _)| *effect == settings.light.effect).map_or("", |(_, name)| *name);
    format!("{} DPI, {rate}, light {effect}", settings.dpi.current())
}

fn json_dialog(title: &str, name: &str) -> gtk::FileDialog {
    let filter = gtk::FileFilter::new();
    filter.add_suffix("json");
    filter.set_name(Some("Profiles"));
    gtk::FileDialog::builder().title(title).initial_name(name).default_filter(&filter).build()
}

fn profiles(app: &Rc<App>) -> adw::PreferencesPage {
    let group = group("Saved profiles", "Each one holds every setting on these pages.");
    let import = text_button("Import…");
    import.add_css_class("flat");
    group.set_header_suffix(Some(&import));
    import.connect_clicked({
        let run = changed(app, |app| {
            let weak = Rc::downgrade(app);
            json_dialog("Import a profile", "").open(
                Some(&app.window),
                gio::Cancellable::NONE,
                move |file| {
                    let (Some(app), Some(path)) = (weak.upgrade(), file.ok().and_then(|file| file.path()))
                    else {
                        return;
                    };
                    let read = std::fs::read_to_string(&path).map_err(|error| error.to_string());
                    match read.and_then(|text| Settings::from_json(&text).map_err(|error| error.to_string()))
                    {
                        Ok(settings) => {
                            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                            let name = app.read(|model| free_name(&name, model));
                            app.send(Request::Config(Box::new(move |config| {
                                config.profiles.insert(name, settings);
                            })));
                        }
                        Err(error) => app.toast(&error),
                    }
                },
            );
        });
        move |_| run()
    });

    let name = adw::EntryRow::builder().title("Save the current settings as").show_apply_button(true).build();
    name.connect_apply({
        let entry = name.downgrade();
        let run = changed(app, move |app| {
            let Some(entry) = entry.upgrade() else { return };
            let name = entry.text().trim().to_string();
            if !name.is_empty() {
                entry.set_text("");
                entry.set_show_apply_button(false); // hides it until the next letter
                entry.set_show_apply_button(true);
                if !app.read(|model| model.config.profiles.contains_key(&name)) {
                    return app.send(Request::SaveProfile(name));
                }
                let body = format!("“{name}” will hold the current settings instead.");
                confirm(app, "Replace this profile?", &body, "_Replace", move |app| {
                    app.send(Request::SaveProfile(name.clone()));
                });
            }
        });
        move |_| run()
    });
    let save = adw::PreferencesGroup::new();
    save.add(&name);

    type Shown = (String, Settings, adw::ActionRow);
    let shown: RefCell<Vec<Shown>> = RefCell::default();
    let empty = adw::ActionRow::builder().title("No profiles yet").css_classes(["dim-label"]).build();
    group.add(&empty);
    let weak = Rc::downgrade(app);
    let list = group.clone();
    let built = page(&[&group, &save]);
    app.on_refresh(move |model| {
        let same = |((name, settings), (old_name, old, _)): ((&String, &Settings), &Shown)| {
            name == old_name && settings == old
        };
        let mut shown = shown.borrow_mut();
        let Some(app) = weak.upgrade() else { return };
        if shown.len() == model.config.profiles.len()
            && model.config.profiles.iter().zip(shown.iter()).all(same)
        {
            return;
        }
        shown.drain(..).for_each(|(.., row)| list.remove(&row));
        empty.set_visible(model.config.profiles.is_empty());
        for (name, settings) in &model.config.profiles {
            let row = profile_row(&app, name, settings);
            list.add(&row);
            shown.push((name.clone(), settings.clone(), row));
        }
    });
    built
}

/// The name, or "name 2" if it is taken.
fn free_name(name: &str, model: &Model) -> String {
    let name = if name.trim().is_empty() { "Profile" } else { name.trim() };
    let taken = |name: &String| model.config.profiles.contains_key(name);
    let mut names = std::iter::once(name.to_string()).chain((2..).map(|i| format!("{name} {i}")));
    names.find(|name| !taken(name)).unwrap_or_default()
}

fn profile_row(app: &Rc<App>, name: &str, settings: &Settings) -> adw::ActionRow {
    let row = adw::ActionRow::builder().use_markup(false).title(name).subtitle(summary(settings)).build();
    let apply = text_button("Apply");
    let export = icon_button("document-save-symbolic", "Export");
    let delete = icon_button("user-trash-symbolic", "Delete");
    row.add_suffix(&export);
    row.add_suffix(&delete);
    row.add_suffix(&apply);
    let wanted = settings.clone();
    let run = changed(app, move |app| app.change(Change::Everything(Box::new(wanted.clone()))));
    apply.connect_clicked(move |_| run());
    let (file, text) = (format!("{name}.json"), settings.to_json());
    let run = changed(app, move |app| {
        let (weak, text) = (Rc::downgrade(app), text.clone());
        json_dialog("Export the profile", &file).save(
            Some(&app.window),
            gio::Cancellable::NONE,
            move |file| {
                let (Some(app), Some(path)) = (weak.upgrade(), file.ok().and_then(|file| file.path())) else {
                    return;
                };
                if let Err(error) = std::fs::write(path, &text) {
                    app.toast(&format!("Can't export the profile: {error}"));
                }
            },
        );
    });
    export.connect_clicked(move |_| run());
    let name = name.to_string();
    let run = changed(app, move |app| {
        let gone = name.clone();
        confirm(
            app,
            "Delete this profile?",
            &format!("“{name}” will be gone for good."),
            "_Delete",
            move |app| {
                let gone = gone.clone();
                app.send(Request::Config(Box::new(move |config| drop(config.profiles.remove(&gone)))));
            },
        );
    });
    delete.connect_clicked(move |_| run());
    row
}

// ---- connection

fn connection(app: &Rc<App>) -> adw::PreferencesPage {
    let info = group("This mouse", "");
    let firmware = adw::ActionRow::builder().title("Mouse firmware").css_classes(["property"]).build();
    let receiver = adw::ActionRow::builder().title("Receiver firmware").css_classes(["property"]).build();
    info.add(&firmware);
    info.add(&receiver);

    let link = group("Receiver", "");
    let pair = text_button("Pair…");
    pair.connect_clicked({
        let run = changed(app, |app| {
            let dialog = adw::AlertDialog::new(
                Some("Pair a mouse"),
                Some(
                    "Switch the mouse off. Then hold its DPI button while you switch it to 2.4 GHz, within 20 seconds \
                     of pressing Start.",
                ),
            );
            dialog.add_responses(&[("cancel", "_Cancel"), ("start", "_Start")]);
            dialog.set_close_response("cancel");
            dialog.set_response_appearance("start", adw::ResponseAppearance::Suggested);
            let start = changed(app, |app| app.send(Request::Pair));
            dialog.connect_response(Some("start"), move |_, _| start());
            dialog.present(Some(&app.window));
        });
        move |_| run()
    });
    link.add(&button_row("Pair a mouse", "If the mouse and this receiver don't find each other", &pair));
    let restart = text_button("Restart");
    restart.connect_clicked({
        let run = changed(app, |app| app.send(Request::RestartReceiver));
        move |_| run()
    });
    link.add(&button_row("Restart the receiver", "Like unplugging it and plugging it in again", &restart));

    let danger = group("Factory reset", "");
    let reset = text_button("Reset…");
    reset.add_css_class("destructive-action");
    reset.connect_clicked({
        let run = changed(app, |app| {
            confirm(
                app,
                "Reset the mouse?",
                "This erases all settings on the mouse. Your profiles on this computer stay.",
                "_Reset",
                |app| app.change(Change::FactoryReset),
            );
        });
        move |_| run()
    });
    danger.add(&button_row("Erase all settings on the mouse", "Your profiles on this computer stay", &reset));

    let built = page(&[&info, &link, &danger]);
    app.on_refresh(move |model| {
        let Some(state) = &model.state else { return };
        firmware.set_subtitle(&state.firmware);
        receiver.set_subtitle(&state.receiver_firmware);
        link.set_sensitive(!model.busy);
    });
    built
}

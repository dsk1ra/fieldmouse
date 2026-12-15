//! Asks for a keyboard shortcut: press it, or type its name.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use fieldmouse::protocol::{Action, key_name};
use gtk::{gdk, glib};

/// `chosen` gets the shortcut, or None if the dialog was cancelled.
pub fn ask(parent: &impl IsA<gtk::Widget>, chosen: impl Fn(Option<Action>) + 'static) {
    let keys = gtk::Label::builder().label("Press the keys").css_classes(["title-3"]).build();
    let pad = adw::Bin::builder().child(&keys).focusable(true).css_classes(["keys"]).build();
    let typed = adw::EntryRow::builder().title("Or type them, like ctrl+shift+f13").build();
    let list =
        gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.append(&typed);
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
    content.append(&pad);
    content.append(&list);
    let dialog = adw::AlertDialog::builder().heading("Keyboard shortcut").extra_child(&content).build();
    dialog.add_responses(&[("cancel", "_Cancel"), ("set", "_Set")]);
    dialog.set_close_response("cancel");
    dialog.set_default_response(Some("set"));
    dialog.set_response_appearance("set", adw::ResponseAppearance::Suggested);
    dialog.set_response_enabled("set", false);
    dialog.set_focus(Some(&pad));

    let action: Rc<RefCell<Option<Action>>> = Rc::default();
    let set = {
        let (action, keys, dialog) = (action.clone(), keys.clone(), dialog.downgrade());
        move |text: &str| {
            let new = format!("key:{}", text.replace(' ', "")).parse::<Action>().ok();
            keys.set_label(&new.as_ref().map_or("Press the keys".into(), Action::label));
            if let Some(dialog) = dialog.upgrade() {
                dialog.set_response_enabled("set", new.is_some());
            }
            action.replace(new);
        }
    };

    let press = gtk::EventControllerKey::new();
    press.set_propagation_phase(gtk::PropagationPhase::Capture);
    let show = set.clone();
    press.connect_key_pressed(move |_, _, keycode, held| {
        // X11 and Wayland key codes are the Linux ones plus 8.
        let Some(key) = keycode.checked_sub(8).and_then(|code| key_name(code as u16)) else {
            return glib::Propagation::Proceed;
        };
        let held = [
            (gdk::ModifierType::CONTROL_MASK, "ctrl+"),
            (gdk::ModifierType::SHIFT_MASK, "shift+"),
            (gdk::ModifierType::ALT_MASK, "alt+"),
            (gdk::ModifierType::SUPER_MASK, "super+"),
        ]
        .map(|(mask, name)| if held.contains(mask) { name } else { "" });
        show(&(held.concat() + key));
        glib::Propagation::Stop
    });
    pad.add_controller(press);
    let click = gtk::GestureClick::new();
    let target = pad.downgrade();
    click.connect_pressed(move |_, _, _, _| {
        target.upgrade().map(|pad| pad.grab_focus());
    });
    pad.add_controller(click);
    typed.connect_changed(move |typed| set(&typed.text()));

    // Let the window have shortcuts that the desktop would take, as far as the desktop allows it.
    let surface = parent.native().and_then(|native| native.surface()).and_downcast::<gdk::Toplevel>();
    if let Some(surface) = &surface {
        surface.inhibit_system_shortcuts(None::<&gdk::Event>);
    }
    dialog.connect_response(None, move |_, response| {
        if let Some(surface) = &surface {
            surface.restore_system_shortcuts();
        }
        chosen(action.take().filter(|_| response == "set"));
    });
    dialog.present(Some(parent));
}

//! One line of the machine list: status, name, Wake / Edit / Delete.

use adw::prelude::*;
use gtk::accessible::Property;
use gtk::{gdk, gio};

use crate::machine::{Machine, ProbeKind, Status};

pub struct MachineRow {
    pub widget: adw::ActionRow,
    indicator: gtk::Stack,
    dot: gtk::Box,
    menu: gtk::PopoverMenu,
}

impl MachineRow {
    /// `actions` must provide "wake", "edit" and "delete". The buttons and the
    /// context menu both go through it.
    pub fn new(machine: &Machine, actions: &gio::SimpleActionGroup) -> Self {
        let widget = adw::ActionRow::builder().use_markup(false).build();
        widget.insert_action_group("row", Some(actions));

        let dot = gtk::Box::builder()
            .css_classes(["status-dot"])
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        let indicator = gtk::Stack::builder().valign(gtk::Align::Center).build();
        indicator.add_named(&dot, Some("dot"));
        indicator.add_named(&adw::Spinner::new(), Some("spinner"));
        widget.add_prefix(&indicator);

        let wake = gtk::Button::builder()
            .label("Wake")
            .tooltip_text("Send a Wake-on-LAN magic packet")
            .action_name("row.wake")
            .css_classes(["suggested-action"])
            .valign(gtk::Align::Center)
            .build();
        widget.add_suffix(&wake);
        for (icon, tooltip, action, class) in [
            ("document-edit-symbolic", "Edit", "row.edit", None),
            ("user-trash-symbolic", "Delete", "row.delete", Some("error")),
        ] {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tooltip)
                .action_name(action)
                .css_classes(["flat"])
                .valign(gtk::Align::Center)
                .build();
            if let Some(class) = class {
                button.add_css_class(class);
            }
            widget.add_suffix(&button);
        }

        let model = gio::Menu::new();
        let main = gio::Menu::new();
        main.append(Some("Send Wake-on-LAN"), Some("row.wake"));
        main.append(Some("Edit…"), Some("row.edit"));
        model.append_section(None, &main);
        let danger = gio::Menu::new();
        danger.append(Some("Delete"), Some("row.delete"));
        model.append_section(None, &danger);
        let menu = gtk::PopoverMenu::from_model(Some(&model));
        menu.set_parent(&widget);
        menu.set_has_arrow(false);
        menu.set_halign(gtk::Align::Start);

        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let popup = menu.downgrade();
        click.connect_pressed(move |_, _, x, y| {
            if let Some(menu) = popup.upgrade() {
                menu.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                menu.popup();
            }
        });
        widget.add_controller(click);

        let row = Self {
            widget,
            indicator,
            dot,
            menu,
        };
        row.show(machine);
        row
    }

    pub fn show(&self, machine: &Machine) {
        self.widget.set_title(&machine.name);
        let probe = match machine.probe_kind {
            ProbeKind::Icmp => String::new(),
            ProbeKind::Tcp => format!("  •  TCP {}", machine.probe_port),
        };
        self.widget
            .set_subtitle(&format!("{}  •  {}{probe}", machine.mac, machine.host));
        self.show_status(machine);
    }

    pub fn show_status(&self, machine: &Machine) {
        let (class, text) = match (&machine.status, machine.probe_kind) {
            (Status::Online, _) => (Some("online"), "Online".to_owned()),
            (Status::Offline, ProbeKind::Icmp) => {
                (Some("offline"), "Offline / no ping reply".to_owned())
            }
            (Status::Offline, ProbeKind::Tcp) => (
                Some("offline"),
                format!("Offline / no connection on port {}", machine.probe_port),
            ),
            (Status::Checking, _) => (None, "Checking…".to_owned()),
            (Status::Unknown, _) => (None, "Status unknown".to_owned()),
            (Status::ProbeFailed(why), _) => (None, why.clone()),
        };
        for c in ["online", "offline"] {
            self.dot.remove_css_class(c);
        }
        if let Some(class) = class {
            self.dot.add_css_class(class);
        }
        self.dot.update_property(&[Property::Label(&text)]);
        self.indicator.set_tooltip_text(Some(&text));
        let page = if machine.status == Status::Checking {
            "spinner"
        } else {
            "dot"
        };
        self.indicator.set_visible_child_name(page);
    }

    /// Call before dropping the row: a popover must not outlive its parent.
    pub fn dispose(&self) {
        self.menu.unparent();
    }
}

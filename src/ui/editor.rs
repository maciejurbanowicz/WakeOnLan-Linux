//! Dialog for adding a machine or editing an existing one.

use adw::prelude::*;
use gtk::glib;

use crate::machine::{
    DEFAULT_BROADCAST, DEFAULT_PROBE_PORT, DEFAULT_WOL_PORT, Draft, Field, Machine, ProbeKind,
};

fn entry(title: &str, text: &str) -> adw::EntryRow {
    adw::EntryRow::builder()
        .title(title)
        .text(text)
        .activates_default(true)
        .build()
}

/// `existing` is `None` when adding. `on_save` gets a validated machine.
pub fn open(
    parent: &impl IsA<gtk::Widget>,
    existing: Option<&Machine>,
    on_save: impl Fn(Machine) + 'static,
) {
    let m = existing;
    let name = entry("Name", m.map_or("", |m| &m.name));
    let mac = entry("MAC address (AA:BB:CC:DD:EE:FF)", m.map_or("", |m| &m.mac));
    let host = entry(
        "Host or IP (for the status check)",
        m.map_or("", |m| &m.host),
    );
    let broadcast = entry(
        "Broadcast address",
        m.map_or(DEFAULT_BROADCAST, |m| &m.broadcast),
    );
    let port = entry("Port", &m.map_or(DEFAULT_WOL_PORT, |m| m.port).to_string());
    let kind = adw::ComboRow::builder()
        .title("Status check")
        .model(&gtk::StringList::new(&["ICMP ping", "TCP connect"]))
        .selected(u32::from(m.is_some_and(|m| m.probe_kind == ProbeKind::Tcp)))
        .build();
    let probe_port = entry(
        "TCP port (22 SSH, 445 SMB, 3389 RDP)",
        &m.map_or(DEFAULT_PROBE_PORT, |m| m.probe_port).to_string(),
    );
    kind.bind_property("selected", &probe_port, "visible")
        .transform_to(|_, selected: u32| Some(selected == 1))
        .sync_create()
        .build();

    let machine_group = adw::PreferencesGroup::new();
    for row in [&name, &mac, &host, &broadcast, &port] {
        machine_group.add(row);
    }
    let probe_group = adw::PreferencesGroup::new();
    probe_group.add(&kind);
    probe_group.add(&probe_port);

    let error = gtk::Label::builder()
        .css_classes(["error"])
        .wrap(true)
        .xalign(0.0)
        .visible(false)
        .accessible_role(gtk::AccessibleRole::Alert)
        .build();

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(12)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    content.append(&error);
    content.append(&machine_group);
    content.append(&probe_group);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&content)
        .build();

    let cancel = gtk::Button::with_label("Cancel");
    let save = gtk::Button::builder()
        .label(if existing.is_some() { "Save" } else { "Add" })
        .css_classes(["suggested-action"])
        .build();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    header.pack_start(&cancel);
    header.pack_end(&save);
    let view = adw::ToolbarView::builder().content(&scroller).build();
    view.add_top_bar(&header);

    let dialog = adw::Dialog::builder()
        .title(if existing.is_some() {
            "Edit machine"
        } else {
            "Add machine"
        })
        .content_width(460)
        .child(&view)
        .default_widget(&save)
        .focus_widget(&name)
        .build();

    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));

    let id = existing.map(|m| m.id.clone());
    save.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            let draft = Draft {
                name: name.text().into(),
                mac: mac.text().into(),
                host: host.text().into(),
                broadcast: broadcast.text().into(),
                port: port.text().into(),
                probe_kind: if kind.selected() == 1 {
                    ProbeKind::Tcp
                } else {
                    ProbeKind::Icmp
                },
                probe_port: probe_port.text().into(),
            };
            for row in [&name, &mac, &host, &broadcast, &port, &probe_port] {
                row.remove_css_class("error");
            }
            match draft.validate(id.as_deref()) {
                Ok(machine) => {
                    on_save(machine);
                    dialog.close();
                }
                Err((field, message)) => {
                    error.set_text(message);
                    error.set_visible(true);
                    let row = match field {
                        Field::Name => &name,
                        Field::Mac => &mac,
                        Field::Host => &host,
                        Field::Broadcast => &broadcast,
                        Field::Port => &port,
                        Field::ProbePort => &probe_port,
                    };
                    row.add_css_class("error");
                    row.grab_focus();
                }
            }
        }
    ));

    dialog.present(Some(parent));
}

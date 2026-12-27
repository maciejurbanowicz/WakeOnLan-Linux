//! Main window: the machine list, polling and actions.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

use super::row::MachineRow;
use super::{APP_ID, editor};
use crate::machine::{Machine, Status};
use crate::probe::probe;
use crate::store::MachineStore;
use crate::wol;

/// Pause between two checks of the same machine.
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Safety net so a wake can't hang on name resolution.
const WAKE_TIMEOUT: Duration = Duration::from_secs(3);

struct Ui {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    pages: gtk::Stack,
    list: gtk::ListBox,
    store: RefCell<MachineStore>,
    rows: RefCell<HashMap<String, MachineRow>>,
    /// One polling task per machine, so a slow host never delays the others.
    /// Aborting a task also drops its probe, so a result for an old host can't
    /// arrive after an edit.
    tickers: RefCell<HashMap<String, glib::JoinHandle<()>>>,
    paused: Cell<bool>,
}

pub fn open(app: &adw::Application) {
    let add = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add a machine")
        .action_name("win.add")
        .build();
    let header = adw::HeaderBar::new();
    header.pack_start(&add);

    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .valign(gtk::Align::Start)
        .build();
    let clamp = adw::Clamp::builder()
        .maximum_size(800)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(12)
        .margin_end(12)
        .child(&list)
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&clamp)
        .build();
    let empty = adw::StatusPage::builder()
        .icon_name("system-shutdown-symbolic")
        .title("No machines yet")
        .description("Add one with the + button in the toolbar.")
        .build();
    let pages = gtk::Stack::new();
    pages.add_named(&scroller, Some("list"));
    pages.add_named(&empty, Some("empty"));

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&pages));
    let view = adw::ToolbarView::builder().content(&toasts).build();
    view.add_top_bar(&header);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Wake on LAN")
        .icon_name(APP_ID)
        .default_width(640)
        .default_height(580)
        .width_request(360)
        .height_request(300)
        .content(&view)
        .build();

    let (store, warning) = MachineStore::open(MachineStore::default_path());
    let machines = store.machines.clone();
    let ui = Rc::new(Ui {
        window: window.clone(),
        toasts,
        pages,
        list,
        store: RefCell::new(store),
        rows: RefCell::default(),
        tickers: RefCell::default(),
        paused: Cell::new(false),
    });

    let add_action = gio::SimpleAction::new("add", None);
    add_action.connect_activate(glib::clone!(
        #[weak]
        ui,
        move |_, _| ui.add_machine()
    ));
    window.add_action(&add_action);
    app.set_accels_for_action("win.add", &["<Control>n"]);
    app.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);

    // "Suspended" means nobody can see the window: minimised, on another
    // workspace or fully covered (as far as the compositor reports it).
    window.connect_suspended_notify(glib::clone!(
        #[weak]
        ui,
        move |w| ui.set_paused(w.is_suspended())
    ));

    for machine in &machines {
        ui.append_row(machine);
        ui.start_ticker(&machine.id);
    }
    ui.update_page();
    window.present();
    if let Some(warning) = warning {
        ui.alert("Could not read saved machines", &warning);
    }

    // The window owns the state; everything else only holds weak references.
    let owner = RefCell::new(Some(ui));
    window.connect_destroy(move |_| {
        if let Some(ui) = owner.take() {
            ui.set_paused(true);
            for row in ui.rows.borrow().values() {
                row.dispose();
            }
        }
    });
}

impl Ui {
    // ----- list ------------------------------------------------------------

    fn append_row(self: &Rc<Self>, machine: &Machine) {
        let actions = gio::SimpleActionGroup::new();
        for (name, handler) in [
            ("wake", Self::wake as fn(&Rc<Self>, &str)),
            ("edit", Self::edit_machine),
            ("delete", Self::confirm_delete),
        ] {
            let action = gio::SimpleAction::new(name, None);
            let id = machine.id.clone();
            action.connect_activate(glib::clone!(
                #[weak(rename_to = ui)]
                self,
                move |_, _| handler(&ui, &id)
            ));
            actions.add_action(&action);
        }
        let row = MachineRow::new(machine, &actions);
        self.list.append(&row.widget);
        self.rows.borrow_mut().insert(machine.id.clone(), row);
    }

    fn update_page(&self) {
        let empty = self.store.borrow().machines.is_empty();
        self.pages
            .set_visible_child_name(if empty { "empty" } else { "list" });
    }

    fn machine(&self, id: &str) -> Option<Machine> {
        self.store.borrow().get(id).cloned()
    }

    // ----- add / edit / delete ----------------------------------------------

    fn add_machine(self: &Rc<Self>) {
        // Ctrl+N must not stack a second dialog on an open one.
        if self.window.visible_dialog().is_some() {
            return;
        }
        let ui = Rc::downgrade(self);
        editor::open(&self.window, None, move |machine| {
            let Some(ui) = ui.upgrade() else { return };
            let saved = ui.store.borrow_mut().add(machine.clone());
            ui.append_row(&machine);
            ui.update_page();
            ui.start_ticker(&machine.id);
            ui.report_save(saved);
        });
    }

    fn edit_machine(self: &Rc<Self>, id: &str) {
        let Some(machine) = self.machine(id) else {
            return;
        };
        let ui = Rc::downgrade(self);
        editor::open(&self.window, Some(&machine), move |machine| {
            let Some(ui) = ui.upgrade() else { return };
            let id = machine.id.clone();
            let saved = ui.store.borrow_mut().update(machine);
            if let (Some(row), Some(machine)) = (ui.rows.borrow().get(&id), ui.machine(&id)) {
                row.show(&machine);
            }
            ui.start_ticker(&id); // host may have changed
            ui.report_save(saved);
        });
    }

    fn confirm_delete(self: &Rc<Self>, id: &str) {
        let Some(machine) = self.machine(id) else {
            return;
        };
        let dialog = adw::AlertDialog::new(
            Some("Delete machine?"),
            Some(&format!(
                "“{}” will be removed from the list.",
                machine.name
            )),
        );
        dialog.add_responses(&[("cancel", "Cancel"), ("delete", "Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(
            Some("delete"),
            glib::clone!(
                #[weak(rename_to = ui)]
                self,
                move |_, _| ui.delete(&machine.id)
            ),
        );
        dialog.present(Some(&self.window));
    }

    fn delete(&self, id: &str) {
        self.stop_ticker(id);
        let saved = self.store.borrow_mut().remove(id);
        if let Some(row) = self.rows.borrow_mut().remove(id) {
            row.dispose();
            self.list.remove(&row.widget);
        }
        self.update_page();
        self.report_save(saved);
    }

    // ----- wake --------------------------------------------------------------

    fn wake(self: &Rc<Self>, id: &str) {
        let Some(machine) = self.machine(id) else {
            return;
        };
        let ui = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let Machine {
                name,
                mac,
                broadcast,
                port,
                ..
            } = machine;
            let send = gio::spawn_blocking(move || wol::send(&mac, &broadcast, port));
            let error = match glib::future_with_timeout(WAKE_TIMEOUT, send).await {
                Ok(Ok(Ok(()))) => None,
                Ok(Ok(Err(e))) => Some(e.to_string()),
                Ok(Err(_)) => Some("internal error".into()),
                Err(_) => Some(format!("timed out after {} s", WAKE_TIMEOUT.as_secs())),
            };
            let Some(ui) = ui.upgrade() else { return };
            match error {
                None => ui.toasts.add_toast(
                    adw::Toast::builder()
                        .title(format!("Magic packet sent to {name}"))
                        .use_markup(false)
                        .timeout(3)
                        .build(),
                ),
                Some(e) => ui.alert(
                    &format!("Could not wake {name}"),
                    &format!("Failed to send magic packet: {e}"),
                ),
            }
        });
    }

    // ----- polling -----------------------------------------------------------

    fn set_paused(self: &Rc<Self>, paused: bool) {
        if self.paused.replace(paused) == paused {
            return;
        }
        let ids: Vec<String> = self.rows.borrow().keys().cloned().collect();
        for id in ids {
            if paused {
                self.stop_ticker(&id);
            } else {
                self.start_ticker(&id);
            }
        }
    }

    /// (Re)starts polling, with an immediate first check.
    fn start_ticker(self: &Rc<Self>, id: &str) {
        self.stop_ticker(id);
        if self.paused.get() {
            return; // set_paused(false) will start it
        }
        let ui = Rc::downgrade(self);
        let key = id.to_owned();
        let task = glib::spawn_future_local(async move {
            loop {
                let Some(machine) = ui.upgrade().and_then(|ui| ui.begin_check(&key)) else {
                    return;
                };
                let status = probe(&machine).await;
                let Some(ui) = ui.upgrade() else { return };
                ui.set_status(&key, status);
                drop(ui);
                glib::timeout_future(POLL_INTERVAL).await;
            }
        });
        self.tickers.borrow_mut().insert(id.to_owned(), task);
    }

    fn stop_ticker(&self, id: &str) {
        if let Some(task) = self.tickers.borrow_mut().remove(id) {
            task.abort();
        }
    }

    fn begin_check(&self, id: &str) -> Option<Machine> {
        let machine = self.machine(id)?;
        // Only the very first check shows the spinner; otherwise the indicator
        // would blink every second.
        if machine.status == Status::Unknown {
            self.set_status(id, Status::Checking);
        }
        Some(machine)
    }

    fn set_status(&self, id: &str, status: Status) {
        let mut store = self.store.borrow_mut();
        let Some(machine) = store.get_mut(id) else {
            return;
        };
        if machine.status == status {
            return;
        }
        machine.status = status;
        if let Some(row) = self.rows.borrow().get(id) {
            row.show_status(machine);
        }
    }

    // ----- messages ----------------------------------------------------------

    fn report_save(&self, result: io::Result<()>) {
        if let Err(e) = result {
            self.alert("Could not save the machine list", &e.to_string());
        }
    }

    fn alert(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("ok", "OK");
        dialog.present(Some(&self.window));
    }
}

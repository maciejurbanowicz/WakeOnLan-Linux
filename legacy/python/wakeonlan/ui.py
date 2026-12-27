"""GTK 4 + libadwaita front-end for the Wake-on-LAN tool.

Structure:

- ``WolApp``: the Adw.Application.
- ``MainWindow``: holds the machine list, toolbar actions, and status label.
- ``MachineRow``: one row per machine (status dot, name/details, Wake button).
- ``MachineDialog``: add/edit form.

Background work (ping/TCP probes, UDP send) runs in threads. UI updates from
those threads are marshaled back to the main loop via ``GLib.idle_add``.
"""

from __future__ import annotations

import threading
from typing import Callable

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk  # noqa: E402

from .probe import IcmpPing, TcpProbe
from .store import Machine, MachineStore, ProbeKind, Status
from .wol import WOLError, WOLTarget, send_magic_packet


# ----- helpers ---------------------------------------------------------------


def _run_in_thread(fn: Callable[[], None]) -> None:
    threading.Thread(target=fn, daemon=True).start()


def _status_css(status: Status) -> str:
    # We attach CSS classes to a small "dot" label so theming stays consistent.
    return {
        Status.ONLINE: "wol-dot-online",
        Status.OFFLINE: "wol-dot-offline",
        Status.CHECKING: "wol-dot-checking",
        Status.UNKNOWN: "wol-dot-unknown",
    }[status]


# ----- machine row -----------------------------------------------------------


class MachineRow(Adw.ActionRow):
    """One row in the machine list."""

    def __init__(self, machine: Machine, on_wake, on_refresh, on_edit, on_delete):
        super().__init__()
        self.machine = machine
        self._on_wake = on_wake
        self._on_refresh = on_refresh
        self._on_edit = on_edit
        self._on_delete = on_delete

        self.set_title(GLib.markup_escape_text(machine.name))
        self._update_subtitle()

        # Status dot on the left
        self.dot = Gtk.Label(label="●")
        self.dot.add_css_class("wol-dot")
        self.dot.add_css_class(_status_css(machine.status))
        self.dot.set_valign(Gtk.Align.CENTER)
        self.add_prefix(self.dot)

        # Wake button
        wake_btn = Gtk.Button(label="Wake")
        wake_btn.add_css_class("suggested-action")
        wake_btn.set_valign(Gtk.Align.CENTER)
        wake_btn.connect("clicked", lambda _b: self._on_wake(self.machine))
        self.add_suffix(wake_btn)

        # Overflow menu: Refresh / Edit / Delete
        menu = Gtk.MenuButton()
        menu.set_icon_name("view-more-symbolic")
        menu.set_valign(Gtk.Align.CENTER)
        menu.add_css_class("flat")

        popover_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        popover_box.set_margin_top(4)
        popover_box.set_margin_bottom(4)

        for label, cb in (
            ("Ping now", lambda _b: self._on_refresh(self.machine)),
            ("Edit...", lambda _b: self._on_edit(self.machine)),
            ("Delete", lambda _b: self._on_delete(self.machine)),
        ):
            btn = Gtk.Button(label=label)
            btn.add_css_class("flat")
            btn.set_halign(Gtk.Align.FILL)
            btn.get_child().set_halign(Gtk.Align.START)
            btn.connect("clicked", cb)
            popover_box.append(btn)

        popover = Gtk.Popover()
        popover.set_child(popover_box)
        menu.set_popover(popover)
        self.add_suffix(menu)

    def _update_subtitle(self) -> None:
        m = self.machine
        probe = "ICMP" if m.probe_kind == ProbeKind.ICMP else f"TCP/{m.probe_port}"
        detail = f"  –  {m.status_detail}" if m.status_detail else ""
        subtitle = f"{m.mac} · {m.host} · probe: {probe}{detail}"
        self.set_subtitle(GLib.markup_escape_text(subtitle))

    def refresh_view(self) -> None:
        # Swap the status-class on the dot and refresh the subtitle.
        for cls in ("wol-dot-online", "wol-dot-offline",
                    "wol-dot-checking", "wol-dot-unknown"):
            self.dot.remove_css_class(cls)
        self.dot.add_css_class(_status_css(self.machine.status))
        self._update_subtitle()


# ----- add/edit dialog -------------------------------------------------------


class MachineDialog(Adw.Window):
    """Modal-ish dialog to create or edit a Machine."""

    def __init__(self, parent: Gtk.Window, machine: Machine | None,
                 on_save: Callable[[Machine], None]):
        super().__init__(transient_for=parent, modal=True)
        self.set_title("Edit machine" if machine else "Add machine")
        self.set_default_size(460, 0)
        self._machine = machine
        self._on_save = on_save

        header = Adw.HeaderBar()
        cancel_btn = Gtk.Button(label="Cancel")
        cancel_btn.connect("clicked", lambda _b: self.close())
        header.pack_start(cancel_btn)

        save_btn = Gtk.Button(label="Save")
        save_btn.add_css_class("suggested-action")
        save_btn.connect("clicked", self._on_save_clicked)
        header.pack_end(save_btn)

        self._error_label = Gtk.Label()
        self._error_label.add_css_class("error")
        self._error_label.set_halign(Gtk.Align.START)
        self._error_label.set_margin_start(12)
        self._error_label.set_margin_end(12)
        self._error_label.set_wrap(True)
        self._error_label.set_visible(False)

        # Form fields inside a PreferencesGroup for consistent Adwaita look.
        group = Adw.PreferencesGroup()

        self._name = Adw.EntryRow(title="Name")
        self._mac = Adw.EntryRow(title="MAC address")
        self._host = Adw.EntryRow(title="Hostname or IP")
        self._broadcast = Adw.EntryRow(title="Broadcast address")
        self._port = Adw.EntryRow(title="WOL port")

        # Probe kind: combo row with two options.
        self._probe_kind = Adw.ComboRow()
        self._probe_kind.set_title("Status probe")
        kinds = Gtk.StringList.new(["ICMP ping", "TCP connect"])
        self._probe_kind.set_model(kinds)

        self._probe_port = Adw.EntryRow(title="TCP probe port")

        if machine:
            self._name.set_text(machine.name)
            self._mac.set_text(machine.mac)
            self._host.set_text(machine.host)
            self._broadcast.set_text(machine.broadcast)
            self._port.set_text(str(machine.port))
            self._probe_kind.set_selected(
                0 if machine.probe_kind == ProbeKind.ICMP else 1
            )
            self._probe_port.set_text(str(machine.probe_port))
        else:
            self._broadcast.set_text("255.255.255.255")
            self._port.set_text("9")
            self._probe_port.set_text("22")

        self._probe_kind.connect("notify::selected",
                                 lambda *_: self._sync_probe_port_visibility())
        self._sync_probe_port_visibility()

        for row in (self._name, self._mac, self._host, self._broadcast,
                    self._port, self._probe_kind, self._probe_port):
            group.add(row)

        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        body.set_margin_top(12)
        body.set_margin_bottom(12)
        body.set_margin_start(12)
        body.set_margin_end(12)
        body.append(self._error_label)
        body.append(group)

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        root.append(header)
        root.append(body)
        self.set_content(root)

    def _sync_probe_port_visibility(self) -> None:
        is_tcp = self._probe_kind.get_selected() == 1
        self._probe_port.set_visible(is_tcp)

    def _show_error(self, msg: str) -> None:
        self._error_label.set_text(msg)
        self._error_label.set_visible(True)

    def _on_save_clicked(self, _btn) -> None:
        name = self._name.get_text().strip()
        mac = self._mac.get_text().strip()
        host = self._host.get_text().strip()
        broadcast = self._broadcast.get_text().strip() or "255.255.255.255"
        port_text = self._port.get_text().strip() or "9"
        probe_kind = (ProbeKind.ICMP if self._probe_kind.get_selected() == 0
                      else ProbeKind.TCP)
        probe_port_text = self._probe_port.get_text().strip() or "22"

        if not name:
            self._show_error("Name is required.")
            return
        if not mac:
            self._show_error("MAC address is required.")
            return
        if not host:
            self._show_error("Host is required.")
            return
        try:
            port = int(port_text)
            if not (0 < port < 65536):
                raise ValueError
        except ValueError:
            self._show_error("WOL port must be an integer between 1 and 65535.")
            return
        try:
            probe_port = int(probe_port_text)
            if not (0 < probe_port < 65536):
                raise ValueError
        except ValueError:
            self._show_error("TCP probe port must be between 1 and 65535.")
            return

        # Validate MAC immediately so the user sees the error here, not later.
        try:
            from .wol import parse_mac
            parse_mac(mac)
        except WOLError as e:
            self._show_error(str(e))
            return

        if self._machine is None:
            new = Machine(
                name=name, mac=mac, host=host,
                broadcast=broadcast, port=port,
                probe_kind=probe_kind, probe_port=probe_port,
            )
            self._on_save(new)
        else:
            # Preserve the existing id; overwrite the rest.
            updated = Machine(
                id=self._machine.id,
                name=name, mac=mac, host=host,
                broadcast=broadcast, port=port,
                probe_kind=probe_kind, probe_port=probe_port,
            )
            self._on_save(updated)
        self.close()


# ----- main window -----------------------------------------------------------


class MainWindow(Adw.ApplicationWindow):

    def __init__(self, app: "WolApp"):
        super().__init__(application=app)
        self.set_title("Wake on LAN")
        self.set_default_size(640, 480)

        self.store = MachineStore()
        self._rows: dict[str, MachineRow] = {}  # machine.id -> row

        self.icmp = IcmpPing(timeout_seconds=2.0)

        # Status-bar bookkeeping. _inflight counts background probes still
        # running; the status bar stays put while > 0 and auto-clears to
        # "Ready." a few seconds after the last one finishes.
        # _clear_timer_id is the handle of any pending auto-clear GLib
        # timeout, so we can cancel/replace it when new activity happens.
        self._inflight: int = 0
        self._clear_timer_id: int | None = None
        self._idle_text = "Ready."

        # ----- header bar -----
        header = Adw.HeaderBar()

        add_btn = Gtk.Button()
        add_btn.set_icon_name("list-add-symbolic")
        add_btn.set_tooltip_text("Add a machine")
        add_btn.connect("clicked", lambda _b: self._open_add_dialog())
        header.pack_start(add_btn)

        refresh_btn = Gtk.Button()
        refresh_btn.set_icon_name("view-refresh-symbolic")
        refresh_btn.set_tooltip_text("Refresh all")
        refresh_btn.connect("clicked", lambda _b: self._refresh_all())
        header.pack_end(refresh_btn)

        # ----- list -----
        self._list_group = Adw.PreferencesGroup()
        self._list_group.set_margin_top(12)
        self._list_group.set_margin_bottom(12)
        self._list_group.set_margin_start(12)
        self._list_group.set_margin_end(12)

        self._empty_label = Gtk.Label(
            label="No machines yet. Use the + button to add one."
        )
        self._empty_label.add_css_class("dim-label")
        self._empty_label.set_vexpand(True)
        self._empty_label.set_valign(Gtk.Align.CENTER)
        self._empty_label.set_halign(Gtk.Align.CENTER)

        self._stack = Gtk.Stack()
        self._stack.set_vexpand(True)

        scroller = Gtk.ScrolledWindow()
        scroller.set_child(self._list_group)
        scroller.set_vexpand(True)
        self._stack.add_named(scroller, "list")
        self._stack.add_named(self._empty_label, "empty")

        # Status line at the bottom
        self._status_label = Gtk.Label(label="Ready.")
        self._status_label.add_css_class("dim-label")
        self._status_label.set_halign(Gtk.Align.START)
        self._status_label.set_margin_start(12)
        self._status_label.set_margin_end(12)
        self._status_label.set_margin_bottom(8)
        self._status_label.set_margin_top(4)

        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        body.append(self._stack)
        body.append(self._status_label)

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        root.append(header)
        root.append(body)
        self.set_content(root)

        self._rebuild_list()
        # First refresh on launch (same behavior as the macOS version).
        GLib.idle_add(lambda: (self._refresh_all(), False)[1])

    # --- list management ---

    def _rebuild_list(self) -> None:
        # Remove old rows
        for row in list(self._rows.values()):
            self._list_group.remove(row)
        self._rows.clear()

        if not self.store.machines:
            self._stack.set_visible_child_name("empty")
            return

        self._stack.set_visible_child_name("list")
        for m in self.store.machines:
            row = MachineRow(
                machine=m,
                on_wake=self._wake,
                on_refresh=self._refresh_one,
                on_edit=self._open_edit_dialog,
                on_delete=self._confirm_delete,
            )
            self._rows[m.id] = row
            self._list_group.add(row)

    # --- dialogs ---

    def _open_add_dialog(self) -> None:
        dlg = MachineDialog(self, None, on_save=self._handle_added)
        dlg.present()

    def _open_edit_dialog(self, machine: Machine) -> None:
        dlg = MachineDialog(self, machine, on_save=self._handle_edited)
        dlg.present()

    def _handle_added(self, machine: Machine) -> None:
        self.store.add(machine)
        self._rebuild_list()
        self._set_transient_status(f"Added '{machine.name}'.")
        self._refresh_one(machine)

    def _handle_edited(self, machine: Machine) -> None:
        # Keep old runtime status until the next probe.
        old = self.store.find(machine.id)
        if old:
            machine.status = old.status
            machine.status_detail = old.status_detail
        self.store.update(machine)
        self._rebuild_list()
        self._set_transient_status(f"Updated '{machine.name}'.")
        self._refresh_one(machine)

    def _confirm_delete(self, machine: Machine) -> None:
        dialog = Adw.MessageDialog(
            transient_for=self,
            heading=f"Delete '{machine.name}'?",
            body="This removes it from your list. It won't affect the machine itself.",
        )
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("delete", "Delete")
        dialog.set_response_appearance("delete", Adw.ResponseAppearance.DESTRUCTIVE)
        dialog.set_default_response("cancel")
        dialog.set_close_response("cancel")

        def on_response(_dlg, response):
            if response == "delete":
                self.store.remove(machine.id)
                self._rebuild_list()
                self._set_transient_status(f"Deleted '{machine.name}'.")

        dialog.connect("response", on_response)
        dialog.present()

    # --- actions ---

    def _wake(self, machine: Machine) -> None:
        self._set_status(f"Sending magic packet to '{machine.name}'...")
        target = WOLTarget(mac=machine.mac,
                           broadcast=machine.broadcast,
                           port=machine.port)

        def work():
            try:
                send_magic_packet(target)
                GLib.idle_add(self._after_wake_ok, machine.id)
            except WOLError as e:
                GLib.idle_add(self._after_wake_err, machine.id, str(e))

        _run_in_thread(work)

    def _after_wake_ok(self, machine_id: str) -> bool:
        m = self.store.find(machine_id)
        if m is not None:
            # Transient: will be replaced by "Refreshing..." once the recheck
            # fires in 8 seconds, or auto-cleared if the user deletes the
            # machine in the meantime.
            self._set_transient_status(
                f"Magic packet sent to '{m.name}'. Rechecking in 8 s...",
                clear_after_seconds=10.0,
            )
            # Defer a recheck so the target has time to POST and bring up its NIC.
            GLib.timeout_add_seconds(8, lambda: (self._refresh_one(m), False)[1])
        return False  # don't repeat idle_add

    def _after_wake_err(self, machine_id: str, msg: str) -> bool:
        m = self.store.find(machine_id)
        name = m.name if m else machine_id
        self._set_transient_status(f"Wake failed for '{name}': {msg}",
                                   clear_after_seconds=6.0)
        return False

    def _refresh_one(self, machine: Machine) -> None:
        row = self._rows.get(machine.id)
        if row is None:
            return
        stored = self.store.find(machine.id)
        if stored is None:
            return
        stored.status = Status.CHECKING
        stored.status_detail = ""
        row.refresh_view()

        self._inflight += 1

        def work():
            if stored.probe_kind == ProbeKind.ICMP:
                result = self.icmp.probe(stored.host)
            else:
                tcp = TcpProbe(stored.probe_port, timeout_seconds=2.0)
                result = tcp.probe(stored.host)

            new_status = Status.ONLINE if result.ok else Status.OFFLINE
            GLib.idle_add(self._apply_status,
                          stored.id, new_status, result.detail)

        _run_in_thread(work)

    def _apply_status(self, machine_id: str, status: Status, detail: str) -> bool:
        try:
            m = self.store.find(machine_id)
            if m is None:
                return False
            m.status = status
            m.status_detail = detail
            row = self._rows.get(machine_id)
            if row is not None:
                row.refresh_view()
            return False
        finally:
            # Always decrement, even if the machine was deleted mid-probe,
            # so the counter can't drift out of sync with reality.
            self._on_probe_completed()

    def _refresh_all(self) -> None:
        if not self.store.machines:
            return
        self._set_status(f"Refreshing {len(self.store.machines)} machine(s)...")
        for m in self.store.machines:
            self._refresh_one(m)

    # --- status bar ---
    #
    # The status bar has two modes:
    #
    # - Persistent: the "Ready." baseline, or a sticky message while background
    #   work is in flight (tracked by self._inflight).
    # - Transient: a one-shot message that auto-reverts to the baseline after
    #   a few seconds, used for things like "Added 'X'." or "Wake failed: ...".
    #
    # We cancel any pending auto-clear whenever new activity starts, so messages
    # never clobber each other mid-flight.

    def _cancel_pending_clear(self) -> None:
        if self._clear_timer_id is not None:
            GLib.source_remove(self._clear_timer_id)
            self._clear_timer_id = None

    def _set_status(self, text: str) -> None:
        """Show a sticky message. Stays until something else updates it."""
        self._cancel_pending_clear()
        self._status_label.set_text(text)

    def _set_transient_status(self, text: str, clear_after_seconds: float = 3.0) -> None:
        """Show a message that auto-reverts to the idle text after a delay,
        *unless* background work is still in flight when the timer fires."""
        self._cancel_pending_clear()
        self._status_label.set_text(text)

        def clear():
            self._clear_timer_id = None
            # If something else is still running, leave the bar alone --
            # the probe-completion path will refresh it.
            if self._inflight == 0:
                self._status_label.set_text(self._idle_text)
            return False  # one-shot

        self._clear_timer_id = GLib.timeout_add_seconds(
            int(clear_after_seconds), clear
        )

    def _on_probe_completed(self) -> None:
        """Called from the main loop after each probe finishes."""
        self._inflight = max(0, self._inflight - 1)
        if self._inflight == 0:
            # All refreshes done. Revert to idle unless a transient message
            # (e.g. from a recent wake) is still waiting to expire.
            if self._clear_timer_id is None:
                self._status_label.set_text(self._idle_text)


# ----- application -----------------------------------------------------------


_CSS = b"""
.wol-dot {
    font-size: 18px;
    padding: 0 2px;
}
.wol-dot-online    { color: #33d17a; }
.wol-dot-offline   { color: #e01b24; }
.wol-dot-checking  { color: #f6d32d; }
.wol-dot-unknown   { color: #9a9996; }
"""


class WolApp(Adw.Application):

    def __init__(self) -> None:
        super().__init__(application_id="space.murb.WakeOnLAN")

    def do_startup(self) -> None:
        Adw.Application.do_startup(self)
        provider = Gtk.CssProvider()
        provider.load_from_data(_CSS)
        # Gtk 4: attach to the default display so it covers all windows.
        from gi.repository import Gdk
        Gtk.StyleContext.add_provider_for_display(
            Gdk.Display.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

    def do_activate(self) -> None:
        window = self.props.active_window
        if window is None:
            window = MainWindow(self)
        window.present()


def main() -> int:
    app = WolApp()
    return app.run(None)

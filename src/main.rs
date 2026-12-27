mod machine;
mod probe;
mod store;
mod ui;
mod wol;

fn main() -> gtk::glib::ExitCode {
    ui::run()
}

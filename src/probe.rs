//! Status probes. Both are async on the GLib main loop, so no threads are tied
//! up however many machines are polled, and dropping the future abandons it.

use std::ffi::OsStr;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib};

use crate::machine::{Machine, ProbeKind, Status};

/// Below the 1 s polling interval, so a slow host doesn't stretch its cycle.
const TIMEOUT: Duration = Duration::from_millis(900);
/// `ping`'s own timeout doesn't cover name resolution; this does.
const PING_HARD_LIMIT: Duration = Duration::from_secs(3);

pub async fn probe(machine: &Machine) -> Status {
    match machine.probe_kind {
        ProbeKind::Icmp => ping(&machine.host).await,
        ProbeKind::Tcp => tcp_connect(&machine.host, machine.probe_port).await,
    }
}

fn status(up: bool) -> Status {
    if up { Status::Online } else { Status::Offline }
}

async fn ping(host: &str) -> Status {
    let timeout = TIMEOUT.as_secs_f32().to_string();
    // "--" ends the options, so a host starting with "-" is never read as one.
    let args = ["ping", "-n", "-q", "-c", "1", "-W", &timeout, "--", host].map(OsStr::new);
    let flags = gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE;
    let process = match gio::Subprocess::newv(&args, flags) {
        Ok(p) => p,
        Err(e) => return Status::ProbeFailed(format!("Could not run ping: {}", e.message())),
    };
    match glib::future_with_timeout(PING_HARD_LIMIT, process.wait_check_future()).await {
        Ok(result) => status(result.is_ok()),
        Err(_) => {
            process.force_exit();
            Status::Offline
        }
    }
}

async fn tcp_connect(host: &str, port: u16) -> Status {
    let client = gio::SocketClient::new();
    // A proxy would answer for the machine.
    client.set_enable_proxy(false);
    let address = gio::NetworkAddress::new(host, port);
    let connect = client.connect_future(&address);
    status(matches!(
        glib::future_with_timeout(TIMEOUT, connect).await,
        Ok(Ok(_))
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn run(host: &str, port: u16) -> Status {
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(|| ctx.block_on(tcp_connect(host, port)))
            .unwrap()
    }

    #[test]
    fn tcp_open_and_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(run("127.0.0.1", port), Status::Online);
        drop(listener);
        assert_eq!(run("127.0.0.1", port), Status::Offline);
    }

    #[test]
    fn tcp_unresolvable_host() {
        assert_eq!(run("does-not-exist.invalid", 22), Status::Offline);
    }
}

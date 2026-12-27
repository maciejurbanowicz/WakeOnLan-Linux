//! The machine list and its JSON file.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::glib;
use serde::{Deserialize, Serialize};

use crate::machine::Machine;

#[derive(Serialize, Deserialize)]
struct OnDisk {
    version: u32,
    machines: Vec<Machine>,
}

pub struct MachineStore {
    path: PathBuf,
    pub machines: Vec<Machine>,
    /// Set when an unreadable file could not be moved out of the way. Saving
    /// would then destroy it, so it is refused.
    read_only: bool,
}

impl MachineStore {
    /// `$XDG_CONFIG_HOME/wakeonlan/machines.json`, the same file and format as
    /// the earlier Python version.
    pub fn default_path() -> PathBuf {
        glib::user_config_dir()
            .join("wakeonlan")
            .join("machines.json")
    }

    /// Never fails: if the file exists but can't be read, it is set aside under
    /// another name, and a message for the user is returned with an empty store.
    pub fn open(path: PathBuf) -> (Self, Option<String>) {
        let mut store = Self {
            path,
            machines: Vec::new(),
            read_only: false,
        };
        let loaded = match fs::read(&store.path) {
            Ok(raw) => serde_json::from_slice::<OnDisk>(&raw).map_err(io::Error::from),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (store, None), // first run
            Err(e) => Err(e),
        };
        let error = match loaded {
            Ok(data) => {
                store.machines = data.machines;
                return (store, None);
            }
            Err(e) => e,
        };

        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let backup = store.path.with_extension(format!("json.unreadable-{secs}"));
        let message = match fs::rename(&store.path, &backup) {
            Ok(()) => format!(
                "The saved machine list could not be read ({error}). It was kept as {}.",
                backup.display()
            ),
            Err(_) => {
                store.read_only = true;
                format!(
                    "{} could not be read ({error}). Changes will not be saved until this is fixed.",
                    store.path.display()
                )
            }
        };
        (store, Some(message))
    }

    fn save(&self) -> io::Result<()> {
        if self.read_only {
            return Err(io::Error::other(format!(
                "{} is unreadable and was left untouched",
                self.path.display()
            )));
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(&OnDisk {
            version: 1,
            machines: self.machines.clone(),
        })?;
        // Write a sibling file and rename it over the old one, so a crash can't
        // leave a half-written list behind.
        let tmp = self.path.with_extension("json.tmp");
        let mut file = File::create(&tmp)?;
        file.write_all(&json)?;
        file.sync_all()?;
        fs::rename(&tmp, &self.path)
    }

    pub fn get(&self, id: &str) -> Option<&Machine> {
        self.machines.iter().find(|m| m.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Machine> {
        self.machines.iter_mut().find(|m| m.id == id)
    }

    pub fn add(&mut self, machine: Machine) -> io::Result<()> {
        self.machines.push(machine);
        self.save()
    }

    /// Replaces the machine with the same id, keeping its current status so an
    /// edit doesn't flash the indicator.
    pub fn update(&mut self, mut machine: Machine) -> io::Result<()> {
        if let Some(old) = self.get_mut(&machine.id) {
            machine.status = old.status.clone();
            *old = machine;
        }
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        self.machines.retain(|m| m.id != id);
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{ProbeKind, Status};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("wol-{}", crate::machine::new_id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn file(&self) -> PathBuf {
            self.0.join("machines.json")
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // As written by the Python version.
    const PYTHON_FILE: &str = r#"{"version": 1, "machines": [{
        "name": "WS", "mac": "aa:bb:cc:dd:ee:ff", "host": "ws.lan",
        "broadcast": "192.168.1.255", "port": 7,
        "probe_kind": "tcp", "probe_port": 445, "id": "abc"}]}"#;

    #[test]
    fn reads_python_file_and_round_trips() {
        let dir = TempDir::new();
        fs::write(dir.file(), PYTHON_FILE).unwrap();
        let (mut store, warning) = MachineStore::open(dir.file());
        assert_eq!(warning, None);
        let mut m = store.get("abc").unwrap().clone();
        assert_eq!(
            (m.probe_kind, m.probe_port, m.port),
            (ProbeKind::Tcp, 445, 7)
        );

        store.get_mut("abc").unwrap().status = Status::Online;
        m.name = "Renamed".into();
        store.update(m).unwrap();
        assert_eq!(store.get("abc").unwrap().status, Status::Online);

        let (reloaded, _) = MachineStore::open(dir.file());
        let m = reloaded.get("abc").unwrap();
        assert_eq!((m.name.as_str(), &m.status), ("Renamed", &Status::Unknown));

        store.remove("abc").unwrap();
        assert!(MachineStore::open(dir.file()).0.machines.is_empty());
    }

    #[test]
    fn missing_optional_fields_get_defaults() {
        let dir = TempDir::new();
        fs::write(
            dir.file(),
            r#"{"version":1,"machines":[{"name":"a","mac":"b"}]}"#,
        )
        .unwrap();
        let (store, warning) = MachineStore::open(dir.file());
        assert_eq!(warning, None);
        let m = &store.machines[0];
        assert_eq!(
            (m.broadcast.as_str(), m.port, m.probe_port),
            ("255.255.255.255", 9, 22)
        );
        assert!(!m.id.is_empty());
    }

    #[test]
    fn unreadable_file_is_set_aside_not_overwritten() {
        let dir = TempDir::new();
        fs::write(dir.file(), "{ broken").unwrap();
        let (mut store, warning) = MachineStore::open(dir.file());
        assert!(warning.is_some());
        store.remove("whatever").unwrap(); // saves an empty list
        let backup = fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().contains("unreadable"))
            .expect("backup file");
        assert_eq!(fs::read_to_string(backup).unwrap(), "{ broken");
    }
}

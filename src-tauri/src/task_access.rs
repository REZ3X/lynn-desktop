use crate::mcp_extension::{discover, Capability, Configuration};
use crate::task_files::Folder;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, MutexGuard,
};
use uuid::Uuid;

const MAX_CONNECTORS: usize = 8;
const MAX_FOLDERS: usize = 8;

pub struct Access {
    settings: PathBuf,
    state: Mutex<State>,
}

struct State {
    connectors: Vec<Connector>,
    folders: Vec<FolderGrant>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedConnector {
    pub id: String,
    pub configuration: Configuration,
}

struct Connector {
    saved: SavedConnector,
    lease: Option<Arc<Lease>>,
    capabilities: Option<Vec<Capability>>,
}

#[derive(Default)]
struct Lease(AtomicBool);

impl Lease {
    fn active(&self) -> bool {
        !self.0.load(Ordering::Acquire)
    }

    fn revoke(&self) {
        self.0.store(true, Ordering::Release);
    }
}

#[derive(Clone)]
pub struct ConnectedTool {
    pub id: String,
    pub configuration: Configuration,
    pub capability: Capability,
    lease: Arc<Lease>,
}

impl ConnectedTool {
    pub fn active(&self) -> bool {
        self.lease.active()
    }
}

#[derive(Clone)]
pub struct FolderGrant {
    pub info: FolderInfo,
    pub folder: Arc<Folder>,
    lease: Arc<Lease>,
}

impl FolderGrant {
    pub fn active(&self) -> bool {
        self.lease.active()
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
    pub writable: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorInfo {
    #[serde(flatten)]
    saved: SavedConnector,
    status: &'static str,
    tools: Vec<String>,
}

#[derive(Serialize)]
pub struct Overview {
    connectors: Vec<ConnectorInfo>,
    folders: Vec<FolderInfo>,
}

impl Access {
    pub fn load(settings: PathBuf) -> Result<Self, String> {
        let saved = match File::open(&settings) {
            Ok(file) => {
                use std::io::Read;
                let saved: Vec<SavedConnector> =
                    serde_json::from_reader(file.take(2 * 1024 * 1024))
                        .map_err(|_| "Lynn’s connector settings could not be read.")?;
                if saved.len() > MAX_CONNECTORS {
                    return Err("Lynn’s connector settings contain too many entries.".into());
                }
                saved
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err("Lynn’s connector settings could not be opened.".into()),
        };
        let connectors = saved
            .into_iter()
            .map(|saved| Connector {
                saved,
                lease: None,
                capabilities: None,
            })
            .collect();
        Ok(Self {
            settings,
            state: Mutex::new(State {
                connectors,
                folders: Vec::new(),
            }),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, String> {
        self.state
            .lock()
            .map_err(|_| "Task access is unavailable.".into())
    }

    fn save(&self, records: impl IntoIterator<Item = SavedConnector>) -> Result<(), String> {
        let records = records.into_iter().collect::<Vec<_>>();
        let directory = self
            .settings
            .parent()
            .ok_or("The settings folder is missing.")?;
        let failed = |_| "Lynn could not save the connector settings.";
        let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(failed)?;
        serde_json::to_writer(&mut temp, &records)
            .map_err(|_| "Lynn could not encode the connector settings.")?;
        temp.as_file().sync_all().map_err(failed)?;
        temp.persist(&self.settings)
            .map_err(|_| "Lynn could not save the connector settings.")?;
        Ok(())
    }

    pub fn overview(&self) -> Result<Overview, String> {
        let state = self.lock()?;
        Ok(Overview {
            connectors: state
                .connectors
                .iter()
                .map(|connector| {
                    let (status, tools) = match (&connector.lease, &connector.capabilities) {
                        (Some(_), Some(capabilities)) => (
                            "connected",
                            capabilities.iter().map(|tool| tool.name.clone()).collect(),
                        ),
                        (Some(_), None) => ("connecting", Vec::new()),
                        _ => ("disconnected", Vec::new()),
                    };
                    ConnectorInfo {
                        saved: connector.saved.clone(),
                        status,
                        tools,
                    }
                })
                .collect(),
            folders: state
                .folders
                .iter()
                .map(|folder| folder.info.clone())
                .collect(),
        })
    }

    pub fn add(&self, configuration: Configuration) -> Result<String, String> {
        let configuration = configuration.validated()?;
        let mut state = self.lock()?;
        if state.connectors.len() >= MAX_CONNECTORS {
            return Err("Lynn can keep up to eight connectors.".into());
        }
        if state.connectors.iter().any(|entry| {
            entry
                .saved
                .configuration
                .label
                .eq_ignore_ascii_case(&configuration.label)
        }) {
            return Err("Choose a different connector name.".into());
        }
        let saved = SavedConnector {
            id: Uuid::new_v4().to_string(),
            configuration,
        };
        self.save(
            state
                .connectors
                .iter()
                .map(|entry| entry.saved.clone())
                .chain([saved.clone()]),
        )?;
        let id = saved.id.clone();
        state.connectors.push(Connector {
            saved,
            lease: None,
            capabilities: None,
        });
        Ok(id)
    }

    pub fn connect(&self, id: &str) -> Result<(), String> {
        let (configuration, lease) = {
            let mut state = self.lock()?;
            let connector = state
                .connectors
                .iter_mut()
                .find(|entry| entry.saved.id == id)
                .ok_or("That connector was removed.")?;
            connector.disconnect();
            let lease = Arc::new(Lease::default());
            connector.lease = Some(lease.clone());
            (connector.saved.configuration.clone(), lease)
        };
        let allowed = || lease.active();
        let result = (|| {
            let mut client = configuration.open(&allowed)?;
            discover(&mut client, &allowed)
        })();
        let mut state = self.lock()?;
        let connector = state
            .connectors
            .iter_mut()
            .find(|entry| {
                entry.saved.id == id
                    && entry
                        .lease
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &lease))
            })
            .ok_or("The connector was disconnected.")?;
        match result {
            Ok(capabilities) => {
                connector.capabilities = Some(capabilities);
                Ok(())
            }
            Err(error) => {
                connector.disconnect();
                Err(error)
            }
        }
    }

    pub fn disconnect(&self, id: &str, remove: bool) -> Result<(), String> {
        let mut state = self.lock()?;
        let connector = state
            .connectors
            .iter_mut()
            .find(|entry| entry.saved.id == id)
            .ok_or("That connector was removed.")?;
        connector.disconnect();
        if remove {
            self.save(
                state
                    .connectors
                    .iter()
                    .filter(|entry| entry.saved.id != id)
                    .map(|entry| entry.saved.clone()),
            )?;
            state.connectors.retain(|entry| entry.saved.id != id);
        }
        Ok(())
    }

    pub fn connected(&self) -> Result<Vec<SavedConnector>, String> {
        let state = self.lock()?;
        Ok(state
            .connectors
            .iter()
            .filter(|entry| entry.capabilities.is_some())
            .map(|entry| entry.saved.clone())
            .collect())
    }

    pub fn update_tools(&self, tool: &ConnectedTool, tools: Vec<Capability>) -> Result<(), String> {
        let mut state = self.lock()?;
        let connector = state
            .connectors
            .iter_mut()
            .find(|entry| {
                entry.saved.id == tool.id
                    && entry
                        .lease
                        .as_ref()
                        .is_some_and(|lease| Arc::ptr_eq(lease, &tool.lease))
            })
            .ok_or("The connector was disconnected.")?;
        connector.capabilities = Some(tools);
        Ok(())
    }

    pub fn invalidate_tool(&self, tool: &ConnectedTool) {
        if let Ok(mut state) = self.lock() {
            if let Some(connector) = state.connectors.iter_mut().find(|entry| {
                entry.saved.id == tool.id
                    && entry
                        .lease
                        .as_ref()
                        .is_some_and(|lease| Arc::ptr_eq(lease, &tool.lease))
            }) {
                connector.disconnect();
            }
        }
    }

    pub fn tools(&self) -> Result<Vec<ConnectedTool>, String> {
        let state = self.lock()?;
        Ok(state
            .connectors
            .iter()
            .flat_map(|entry| {
                entry
                    .capabilities
                    .iter()
                    .flatten()
                    .filter_map(|capability| {
                        Some(ConnectedTool {
                            id: entry.saved.id.clone(),
                            configuration: entry.saved.configuration.clone(),
                            capability: capability.clone(),
                            lease: entry.lease.as_ref()?.clone(),
                        })
                    })
            })
            .collect())
    }

    pub fn grant_folder(&self, path: &Path, writable: bool) -> Result<(), String> {
        let folder = Folder::open(path).map_err(|_| "Lynn could not open the selected folder.")?;
        let mut state = self.lock()?;
        if state.folders.len() >= MAX_FOLDERS {
            return Err("Lynn can keep access to up to eight folders.".into());
        }
        if state.folders.iter().any(|grant| grant.info.path == path) {
            return Err(
                "This folder already has access. Remove it to change its permissions.".into(),
            );
        }
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Selected folder".into());
        state.folders.push(FolderGrant {
            info: FolderInfo {
                id: Uuid::new_v4().to_string(),
                label,
                path: path.to_path_buf(),
                writable,
            },
            folder: Arc::new(folder),
            lease: Arc::new(Lease::default()),
        });
        Ok(())
    }

    pub fn revoke_folder(&self, id: &str) -> Result<(), String> {
        let mut state = self.lock()?;
        let index = state
            .folders
            .iter()
            .position(|grant| grant.info.id == id)
            .ok_or("That folder grant already ended.")?;
        state.folders.remove(index).lease.revoke();
        Ok(())
    }

    pub fn folders(&self) -> Result<Vec<FolderGrant>, String> {
        Ok(self.lock()?.folders.clone())
    }
}

impl Connector {
    fn disconnect(&mut self) {
        if let Some(lease) = self.lease.take() {
            lease.revoke();
        }
        self.capabilities = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_connector_configurations_without_restoring_process_authority() {
        let root = tempfile::tempdir().unwrap();
        let settings = root.path().join("access.json");
        let access = Access::load(settings.clone()).unwrap();
        let id = access
            .add(Configuration {
                label: "Fixture".into(),
                executable: std::env::current_exe().unwrap(),
                arguments: Vec::new(),
            })
            .unwrap();
        let restored = Access::load(settings.clone()).unwrap();
        let overview = restored.overview().unwrap();
        assert_eq!(overview.connectors[0].saved.id, id);
        assert_eq!(overview.connectors[0].status, "disconnected");
        assert!(restored.tools().unwrap().is_empty());
        restored.disconnect(&id, true).unwrap();
        assert!(Access::load(settings)
            .unwrap()
            .overview()
            .unwrap()
            .connectors
            .is_empty());
    }

    #[test]
    fn revoking_a_folder_invalidates_a_previously_obtained_grant() {
        let root = tempfile::tempdir().unwrap();
        let access = Access::load(root.path().join("access.json")).unwrap();
        access.grant_folder(root.path(), false).unwrap();
        let grant = access.folders().unwrap().remove(0);
        assert!(grant.active());
        assert!(!grant.info.writable);
        access.revoke_folder(&grant.info.id).unwrap();
        assert!(!grant.active());
        assert!(access.folders().unwrap().is_empty());
    }
}

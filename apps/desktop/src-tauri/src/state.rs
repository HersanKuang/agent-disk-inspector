use agent_disk_app::{CleanupHistoryStore, CleanupService, ScanService, ScanTrendStore};

#[derive(Debug, Clone, Default)]
pub struct AppState {
    pub scans: ScanService,
    pub cleanup: CleanupService,
    pub history: CleanupHistoryStore,
    pub trends: ScanTrendStore,
}

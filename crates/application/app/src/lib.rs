mod builtin;
mod cleanup;
mod detect;
mod error;
mod history;
mod reveal;
mod scan;
mod trend;

pub use builtin::{
    AppOverview, DetectedScope, LoadedScope, detect_scope, load_builtin_scope, overview,
    overview_from_loaded,
};
pub use cleanup::{CleanupService, StoredCleanupPlan, execute_stored_plan};
pub use detect::{
    DetectedApp, ScanApp, ScanAppConfidence, detect_agent_apps, detect_installed_apps,
    local_disk_roots,
};
pub use error::{AppError, ErrorCode};
pub use history::{
    CleanupHistoryEntry, CleanupHistoryItem, CleanupHistoryItemStatus, CleanupHistoryStore,
};
pub use reveal::{reveal_retained_node, reveal_scan_node};
pub use scan::{ScanService, ScanSession, ScanStatus, ScanTicket};
pub use trend::{ScanTrendApp, ScanTrendEntry, ScanTrendStore};

pub use agent_disk_cleanup::{CleanupPlan, CleanupResult, CleanupScope};

#[cfg(test)]
mod contract_tests;

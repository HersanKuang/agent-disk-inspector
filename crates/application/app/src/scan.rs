use crate::error::AppError;
use agent_disk_core::ScanReport;
use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

const DEFAULT_MAX_SESSIONS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStatus {
    Running,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone)]
pub struct ScanSession {
    pub scan_id: String,
    pub status: ScanStatus,
    pub cancel: Arc<AtomicBool>,
    pub report: Option<ScanReport>,
    pub error: Option<AppError>,
}

#[derive(Debug, Clone)]
pub struct ScanTicket {
    pub scan_id: String,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
struct Registry {
    sessions: VecDeque<ScanSession>,
}

/// 扫描会话注册表与生命周期服务。
///
/// 不依赖 Tauri 或具体运行时：调用方负责在后台执行扫描，
/// 并通过 ticket 的取消令牌与 finish/fail 方法回填结果。
#[derive(Debug, Clone)]
pub struct ScanService {
    registry: Arc<Mutex<Registry>>,
    max_sessions: usize,
}

impl Default for ScanService {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanService {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_SESSIONS)
    }

    pub fn with_capacity(max_sessions: usize) -> Self {
        Self {
            registry: Arc::new(Mutex::new(Registry::default())),
            max_sessions: max_sessions.max(1),
        }
    }

    /// 开始一次新扫描：取消并标记仍在运行的旧会话，返回新会话票据。
    pub fn begin_scan(&self) -> Result<ScanTicket, AppError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| AppError::internal("scan registry lock was poisoned"))?;

        for session in &mut registry.sessions {
            if session.status == ScanStatus::Running {
                session.cancel.store(true, Ordering::Relaxed);
                session.status = ScanStatus::Cancelled;
            }
        }

        let scan_id = Uuid::new_v4().to_string();
        let cancel = Arc::new(AtomicBool::new(false));
        registry.sessions.push_back(ScanSession {
            scan_id: scan_id.clone(),
            status: ScanStatus::Running,
            cancel: Arc::clone(&cancel),
            report: None,
            error: None,
        });
        while registry.sessions.len() > self.max_sessions {
            registry.sessions.pop_front();
        }

        Ok(ScanTicket { scan_id, cancel })
    }

    /// 只允许取消指定会话；未知或过期 id 返回 ScanNotFound，不会影响当前扫描。
    pub fn cancel_scan(&self, scan_id: &str) -> Result<(), AppError> {
        let registry = self
            .registry
            .lock()
            .map_err(|_| AppError::internal("scan registry lock was poisoned"))?;
        let session = registry
            .sessions
            .iter()
            .find(|session| session.scan_id == scan_id)
            .ok_or_else(|| AppError::scan_not_found(scan_id))?;

        if session.status == ScanStatus::Running {
            session.cancel.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    /// 回填扫描结果；会话已被淘汰时返回 false，调用方不应再发送完成事件。
    pub fn finish_scan(&self, scan_id: &str, report: ScanReport) -> bool {
        let Ok(mut registry) = self.registry.lock() else {
            return false;
        };
        let Some(session) = registry
            .sessions
            .iter_mut()
            .find(|session| session.scan_id == scan_id)
        else {
            return false;
        };

        session.status = if report.cancelled {
            ScanStatus::Cancelled
        } else {
            ScanStatus::Completed
        };
        session.report = Some(report);
        true
    }

    pub fn fail_scan(&self, scan_id: &str, error: AppError) -> bool {
        let Ok(mut registry) = self.registry.lock() else {
            return false;
        };
        let Some(session) = registry
            .sessions
            .iter_mut()
            .find(|session| session.scan_id == scan_id)
        else {
            return false;
        };

        session.status = ScanStatus::Failed;
        session.error = Some(error);
        true
    }

    pub fn report(&self, scan_id: &str) -> Option<ScanReport> {
        let registry = self.registry.lock().ok()?;
        let session = registry
            .sessions
            .iter()
            .find(|session| session.scan_id == scan_id)?;
        session.report.clone()
    }

    pub fn status(&self, scan_id: &str) -> Option<ScanStatus> {
        let registry = self.registry.lock().ok()?;
        registry
            .sessions
            .iter()
            .find(|session| session.scan_id == scan_id)
            .map(|session| session.status)
    }

    pub fn error(&self, scan_id: &str) -> Option<AppError> {
        let registry = self.registry.lock().ok()?;
        registry
            .sessions
            .iter()
            .find(|session| session.scan_id == scan_id)
            .and_then(|session| session.error.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_core::ScanReport;

    fn sample_report(scan_id: &str, cancelled: bool) -> ScanReport {
        ScanReport {
            scan_id: scan_id.to_string(),
            started_at: "2026-01-01T00:00:00Z".to_string(),
            finished_at: "2026-01-01T00:00:01Z".to_string(),
            duration_ms: 1000,
            retained_finished_at: "2026-01-01T00:00:02Z".to_string(),
            retained_duration_ms: 250,
            cancelled,
            total_logical_bytes: 0,
            total_allocated_bytes: 0,
            total_files: 0,
            total_directories: 0,
            rule_count: 0,
            matched_group_count: 0,
            groups: Vec::new(),
            issues: Vec::new(),
            targets: Vec::new(),
            retained: Vec::new(),
            issues_suppressed: 0,
        }
    }

    #[test]
    fn begin_scan_creates_running_session() {
        let service = ScanService::new();
        let ticket = service.begin_scan().unwrap();

        assert!(!ticket.cancel.load(Ordering::Relaxed));
        assert_eq!(service.status(&ticket.scan_id), Some(ScanStatus::Running));
        assert!(service.report(&ticket.scan_id).is_none());
    }

    #[test]
    fn cancel_scan_sets_flag_for_matching_session() {
        let service = ScanService::new();
        let ticket = service.begin_scan().unwrap();

        service.cancel_scan(&ticket.scan_id).unwrap();

        assert!(ticket.cancel.load(Ordering::Relaxed));
        assert_eq!(service.status(&ticket.scan_id), Some(ScanStatus::Running));
    }

    #[test]
    fn cancel_with_unknown_id_does_not_touch_active_scan() {
        let service = ScanService::new();
        let ticket = service.begin_scan().unwrap();

        let error = service.cancel_scan("missing-scan").unwrap_err();

        assert_eq!(error.code, crate::ErrorCode::ScanNotFound);
        assert!(!ticket.cancel.load(Ordering::Relaxed));
        assert_eq!(service.status(&ticket.scan_id), Some(ScanStatus::Running));
    }

    #[test]
    fn starting_new_scan_cancels_previous_session() {
        let service = ScanService::new();
        let first = service.begin_scan().unwrap();
        let second = service.begin_scan().unwrap();

        assert_ne!(first.scan_id, second.scan_id);
        assert!(first.cancel.load(Ordering::Relaxed));
        assert_eq!(service.status(&first.scan_id), Some(ScanStatus::Cancelled));
        assert_eq!(service.status(&second.scan_id), Some(ScanStatus::Running));
    }

    #[test]
    fn finish_scan_stores_report_and_status() {
        let service = ScanService::new();
        let ticket = service.begin_scan().unwrap();
        let report = sample_report(&ticket.scan_id, false);

        assert!(service.finish_scan(&ticket.scan_id, report));

        assert_eq!(service.status(&ticket.scan_id), Some(ScanStatus::Completed));
        assert_eq!(
            service.report(&ticket.scan_id).unwrap().scan_id,
            ticket.scan_id
        );
    }

    #[test]
    fn finish_scan_marks_cancelled_report_as_cancelled() {
        let service = ScanService::new();
        let ticket = service.begin_scan().unwrap();
        let report = sample_report(&ticket.scan_id, true);

        assert!(service.finish_scan(&ticket.scan_id, report));

        assert_eq!(service.status(&ticket.scan_id), Some(ScanStatus::Cancelled));
    }

    #[test]
    fn fail_scan_records_error() {
        let service = ScanService::new();
        let ticket = service.begin_scan().unwrap();
        let error = AppError::scan_task_failed("join error");

        assert!(service.fail_scan(&ticket.scan_id, error.clone()));

        assert_eq!(service.status(&ticket.scan_id), Some(ScanStatus::Failed));
        assert_eq!(service.error(&ticket.scan_id), Some(error));
    }

    #[test]
    fn finish_scan_returns_false_for_unknown_session() {
        let service = ScanService::new();
        assert!(!service.finish_scan("missing", sample_report("missing", false)));
    }

    #[test]
    fn registry_evicts_oldest_sessions() {
        let service = ScanService::with_capacity(2);
        let first = service.begin_scan().unwrap();
        let second = service.begin_scan().unwrap();
        let third = service.begin_scan().unwrap();

        assert_eq!(service.status(&first.scan_id), None);
        assert_eq!(service.status(&second.scan_id), Some(ScanStatus::Cancelled));
        assert_eq!(service.status(&third.scan_id), Some(ScanStatus::Running));
    }
}

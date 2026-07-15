use crate::error::AppError;
use agent_disk_cleanup::{
    CleanupPlan, CleanupResult, CleanupScope, ExecuteError, PlanError, TrashPort, build_plan,
    execute_plan,
};
use agent_disk_core::{FsPort, ScanReport};
use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const DEFAULT_MAX_PLANS: usize = 8;
const DEFAULT_PLAN_TTL_SECS: u64 = 10 * 60;

#[derive(Debug, Clone)]
pub struct StoredCleanupPlan {
    pub plan: CleanupPlan,
    stored_at: Instant,
}

/// 清理计划注册表：计划只保存在后端，执行时只接受 plan id。
#[derive(Debug, Clone)]
pub struct CleanupService {
    plans: Arc<Mutex<VecDeque<StoredCleanupPlan>>>,
    max_plans: usize,
    ttl: Duration,
}

impl Default for CleanupService {
    fn default() -> Self {
        Self::new()
    }
}

impl CleanupService {
    pub fn new() -> Self {
        Self::with_limits(
            DEFAULT_MAX_PLANS,
            Duration::from_secs(DEFAULT_PLAN_TTL_SECS),
        )
    }

    pub fn with_limits(max_plans: usize, ttl: Duration) -> Self {
        Self {
            plans: Arc::new(Mutex::new(VecDeque::new())),
            max_plans: max_plans.max(1),
            ttl,
        }
    }

    pub fn create_plan(
        &self,
        report: &ScanReport,
        scope: &CleanupScope<'_>,
        selected_target_ids: &[String],
        home: Option<&Path>,
        fs: &dyn FsPort,
    ) -> Result<CleanupPlan, AppError> {
        let plan =
            build_plan(report, scope, selected_target_ids, home, fs).map_err(map_plan_error)?;
        self.store_plan(plan.clone())?;
        Ok(plan)
    }

    pub fn store_plan(&self, plan: CleanupPlan) -> Result<(), AppError> {
        let mut plans = self
            .plans
            .lock()
            .map_err(|_| AppError::internal("cleanup registry lock was poisoned"))?;
        prune_expired(&mut plans, self.ttl);
        plans.push_back(StoredCleanupPlan {
            plan,
            stored_at: Instant::now(),
        });
        while plans.len() > self.max_plans {
            plans.pop_front();
        }
        Ok(())
    }

    /// 取出并消费计划；过期、未知或已使用过的 plan id 都会被拒绝。
    pub fn take_plan(&self, plan_id: &str) -> Result<StoredCleanupPlan, AppError> {
        let mut plans = self
            .plans
            .lock()
            .map_err(|_| AppError::internal("cleanup registry lock was poisoned"))?;
        prune_expired(&mut plans, self.ttl);
        let index = plans
            .iter()
            .position(|stored| stored.plan.plan_id == plan_id)
            .ok_or_else(|| AppError::cleanup_not_found(plan_id))?;
        plans
            .remove(index)
            .ok_or_else(|| AppError::cleanup_not_found(plan_id))
    }
}

/// 执行已取出的清理计划：扫描报告必须仍然有效且未取消。
pub fn execute_stored_plan(
    stored: &StoredCleanupPlan,
    report: Option<&ScanReport>,
    scope: &CleanupScope<'_>,
    home: Option<&Path>,
    fs: &dyn FsPort,
    trash: &dyn TrashPort,
) -> Result<CleanupResult, AppError> {
    let report = report.ok_or_else(|| AppError::scan_not_found(&stored.plan.scan_id))?;
    if report.cancelled {
        return Err(AppError::cleanup_rejected("scan was cancelled"));
    }
    execute_plan(&stored.plan, report, scope, home, fs, trash).map_err(map_execute_error)
}

fn prune_expired(plans: &mut VecDeque<StoredCleanupPlan>, ttl: Duration) {
    let now = Instant::now();
    plans.retain(|stored| now.duration_since(stored.stored_at) <= ttl);
}

fn map_plan_error(error: PlanError) -> AppError {
    AppError::cleanup_rejected(error.to_string())
}

fn map_execute_error(error: ExecuteError) -> AppError {
    match error {
        ExecuteError::Validation(inner) => AppError::cleanup_rejected(inner.to_string()),
        ExecuteError::TrashUnavailable(detail) => {
            AppError::cleanup_failed(format!("trash unavailable: {detail}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn plan(id: &str) -> CleanupPlan {
        CleanupPlan {
            plan_id: id.to_string(),
            scan_id: "scan-1".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            items: Vec::new(),
            total_allocated_bytes: 0,
        }
    }

    #[test]
    fn stores_and_takes_plan_once() {
        let service = CleanupService::new();
        service.store_plan(plan("p1")).unwrap();

        let stored = service.take_plan("p1").unwrap();
        assert_eq!(stored.plan.plan_id, "p1");

        let error = service.take_plan("p1").unwrap_err();
        assert_eq!(error.code, ErrorCode::CleanupNotFound);
    }

    #[test]
    fn expires_plans_after_ttl() {
        let service = CleanupService::with_limits(4, Duration::from_millis(0));
        service.store_plan(plan("p1")).unwrap();

        let error = service.take_plan("p1").unwrap_err();
        assert_eq!(error.code, ErrorCode::CleanupNotFound);
    }

    #[test]
    fn evicts_oldest_plans() {
        let service = CleanupService::with_limits(2, Duration::from_secs(60));
        service.store_plan(plan("p1")).unwrap();
        service.store_plan(plan("p2")).unwrap();
        service.store_plan(plan("p3")).unwrap();

        assert_eq!(
            service.take_plan("p1").unwrap_err().code,
            ErrorCode::CleanupNotFound
        );
        assert!(service.take_plan("p2").is_ok());
        assert!(service.take_plan("p3").is_ok());
    }
}

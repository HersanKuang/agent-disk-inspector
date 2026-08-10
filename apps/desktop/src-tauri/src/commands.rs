use crate::state::AppState;
use agent_disk_app::{
    AppError, AppOverview, CleanupHistoryEntry, CleanupPlan, CleanupResult, CleanupScope,
    ScanService, ScanStatus, ScanTrendEntry, ScanTrendStore, detect_scope, execute_stored_plan,
    overview, reveal_retained_node as reveal_retained_node_path,
    reveal_scan_node as reveal_scan_node_path,
};
use agent_disk_core::{ScanProgress, ScanReport, discover_cleanable, scan_scope};
use agent_disk_platform::{LocalFs, LocalReveal, LocalTrash, home_dir};
use agent_disk_rules::{ResolvedAppRoot, ResolvedScope};
use serde::Serialize;
use std::sync::{Arc, atomic::AtomicBool};
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartScanResponse {
    pub scan_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanFailure {
    pub scan_id: String,
    pub error: AppError,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatusSnapshot {
    pub status: ScanStatus,
    pub error: Option<AppError>,
}

#[tauri::command]
pub async fn get_app_overview() -> Result<AppOverview, AppError> {
    tauri::async_runtime::spawn_blocking(overview)
        .await
        .map_err(|error| AppError::internal(format!("app detection task failed: {error}")))?
}

/// 只做 IPC 适配：创建扫描会话后立即返回 scanId，
/// 扫描结果通过 `scan-finished` / `scan-failed` 事件回传。
#[tauri::command]
pub async fn start_scan(
    app: AppHandle,
    state: State<'_, AppState>,
    app_ids: Vec<String>,
) -> Result<StartScanResponse, AppError> {
    let detected = detect_scope()?;
    let scope = detected.select(&app_ids)?;
    let service = state.scans.clone();
    let trends = state.trends.clone();
    let ticket = service.begin_scan()?;
    let scan_id = ticket.scan_id;

    spawn_scan_task(app, service, trends, scan_id.clone(), scope, ticket.cancel);

    Ok(StartScanResponse { scan_id })
}

#[tauri::command]
pub fn cancel_scan(state: State<'_, AppState>, scan_id: String) -> Result<(), AppError> {
    state.scans.cancel_scan(&scan_id)
}

/// 供前端在完成事件未到达时对账当前扫描会话状态；不携带完整报告。
#[tauri::command]
pub fn get_scan_status(
    state: State<'_, AppState>,
    scan_id: String,
) -> Result<ScanStatusSnapshot, AppError> {
    let status = state
        .scans
        .status(&scan_id)
        .ok_or_else(|| AppError::scan_not_found(&scan_id))?;
    let error = if status == ScanStatus::Failed {
        state.scans.error(&scan_id)
    } else {
        None
    };
    Ok(ScanStatusSnapshot { status, error })
}

/// 只读当前会话已生成的报告，用于补取丢失的 `scan-finished` 事件载荷。
#[tauri::command]
pub fn get_scan_report(
    state: State<'_, AppState>,
    scan_id: String,
) -> Result<ScanReport, AppError> {
    state
        .scans
        .report(&scan_id)
        .ok_or_else(|| AppError::scan_not_found(&scan_id))
}

#[tauri::command]
pub async fn plan_cleanup(
    state: State<'_, AppState>,
    scan_id: String,
    target_ids: Vec<String>,
) -> Result<CleanupPlan, AppError> {
    let scans = state.scans.clone();
    let cleanup = state.cleanup.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let report = scans
            .report(&scan_id)
            .ok_or_else(|| AppError::scan_not_found(&scan_id))?;
        let detected = detect_scope()?;
        let discovery = discover_cleanable(&detected.scope, &LocalFs);
        let roots = enabled_roots(&detected.scope);
        let scope = CleanupScope {
            rules: &discovery.rules,
            roots: &roots,
            retained: &discovery.retained,
        };
        let home = home_dir();
        cleanup.create_plan(&report, &scope, &target_ids, home.as_deref(), &LocalFs)
    })
    .await
    .map_err(|error| AppError::internal(format!("cleanup planning task failed: {error}")))?
}

#[tauri::command]
pub async fn execute_cleanup(
    state: State<'_, AppState>,
    plan_id: String,
) -> Result<CleanupResult, AppError> {
    let scans = state.scans.clone();
    let cleanup = state.cleanup.clone();
    let history = state.history.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let stored = cleanup.take_plan(&plan_id)?;
        let report = scans.report(&stored.plan.scan_id);
        let detected = detect_scope()?;
        let discovery = discover_cleanable(&detected.scope, &LocalFs);
        let roots = enabled_roots(&detected.scope);
        let scope = CleanupScope {
            rules: &discovery.rules,
            roots: &roots,
            retained: &discovery.retained,
        };
        let home = home_dir();
        let trash = LocalTrash::new();
        let result = execute_stored_plan(
            &stored,
            report.as_ref(),
            &scope,
            home.as_deref(),
            &LocalFs,
            &trash,
        )?;
        if let Err(error) = history.record(&stored.plan, &result) {
            eprintln!("failed to record cleanup history: {error:?}");
        }
        Ok(result)
    })
    .await
    .map_err(|error| AppError::internal(format!("cleanup execution task failed: {error}")))?
}

/// 只读本地清理记录，按完成时间倒序返回；不接收路径或扫描输入。
#[tauri::command]
pub async fn get_cleanup_history(
    state: State<'_, AppState>,
) -> Result<Vec<CleanupHistoryEntry>, AppError> {
    let history = state.history.clone();
    tauri::async_runtime::spawn_blocking(move || history.list())
        .await
        .map_err(|error| AppError::internal(format!("cleanup history task failed: {error}")))?
}

/// 只读本地扫描趋势摘要，按时间顺序返回最近记录；不接收路径或扫描输入。
#[tauri::command]
pub async fn get_scan_trends(state: State<'_, AppState>) -> Result<Vec<ScanTrendEntry>, AppError> {
    let trends = state.trends.clone();
    tauri::async_runtime::spawn_blocking(move || trends.list())
        .await
        .map_err(|error| AppError::internal(format!("scan trend task failed: {error}")))?
}

/// 只接受当前扫描报告的节点 ID，由后端重新解析并校验路径后在访达中显示。
#[tauri::command]
pub async fn reveal_scan_node(
    state: State<'_, AppState>,
    scan_id: String,
    node_id: String,
) -> Result<(), AppError> {
    let scans = state.scans.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let report = scans
            .report(&scan_id)
            .ok_or_else(|| AppError::scan_not_found(&scan_id))?;
        let detected = detect_scope()?;
        let discovery = discover_cleanable(&detected.scope, &LocalFs);
        reveal_scan_node_path(
            &report,
            &discovery.rules,
            &node_id,
            &LocalFs,
            &LocalReveal::new(),
        )
    })
    .await
    .map_err(|error| AppError::internal(format!("reveal task failed: {error}")))?
}

/// 只接受当前扫描报告保留项树中的路径，由后端重新校验后在访达中显示。
#[tauri::command]
pub async fn reveal_retained_node(
    state: State<'_, AppState>,
    scan_id: String,
    path: String,
) -> Result<(), AppError> {
    let scans = state.scans.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let report = scans
            .report(&scan_id)
            .ok_or_else(|| AppError::scan_not_found(&scan_id))?;
        let detected = detect_scope()?;
        let discovery = discover_cleanable(&detected.scope, &LocalFs);
        let roots = enabled_roots(&detected.scope);
        reveal_retained_node_path(
            &report,
            &roots,
            &discovery.retained,
            &path,
            &LocalFs,
            &LocalReveal::new(),
        )
    })
    .await
    .map_err(|error| AppError::internal(format!("reveal task failed: {error}")))?
}

fn enabled_roots(scope: &ResolvedScope) -> Vec<ResolvedAppRoot> {
    scope
        .apps
        .iter()
        .filter(|app| app.enabled)
        .flat_map(|app| app.roots.iter().cloned())
        .collect()
}

fn spawn_scan_task(
    app: AppHandle,
    service: ScanService,
    trends: ScanTrendStore,
    scan_id: String,
    scope: ResolvedScope,
    cancel: Arc<AtomicBool>,
) {
    tauri::async_runtime::spawn(async move {
        let progress_app = app.clone();
        let scan_id_for_scan = scan_id.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            scan_scope(
                &scan_id_for_scan,
                &scope,
                &LocalFs,
                &cancel,
                |progress: ScanProgress| {
                    let _ = progress_app.emit("scan-progress", progress);
                },
            )
        })
        .await;

        match result {
            Ok(report) => {
                let tracked = service.finish_scan(&scan_id, report.clone());
                if tracked {
                    if let Err(error) = trends.record_report(&report) {
                        eprintln!("failed to record scan trend: {error:?}");
                    }
                    let _ = app.emit("scan-finished", report);
                }
            }
            Err(error) => {
                let failure = ScanFailure {
                    scan_id: scan_id.clone(),
                    error: AppError::scan_task_failed(error.to_string()),
                };
                let tracked = service.fail_scan(&scan_id, failure.error.clone());
                if tracked {
                    let _ = app.emit("scan-failed", failure);
                }
            }
        }
    });
}

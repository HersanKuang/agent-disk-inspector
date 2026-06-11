use serde::Serialize;
use thiserror::Error;

/// 跨 IPC 边界的稳定错误码；前端按 code 区分处理方式，不解析 message。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    RulesLoad,
    InvalidSelection,
    ScanNotFound,
    ScanTaskFailed,
    CleanupRejected,
    CleanupNotFound,
    CleanupFailed,
    HistoryUnavailable,
    TrendUnavailable,
    RevealRejected,
    RevealFailed,
    Internal,
}

/// 统一错误模型：message 面向用户，detail 保留技术细节。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    pub fn with_detail(
        code: ErrorCode,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            detail: Some(detail.into()),
        }
    }

    pub fn rules_load(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::RulesLoad,
            "内置扫描范围加载失败，请重新安装应用。",
            detail,
        )
    }

    pub fn invalid_selection(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::InvalidSelection,
            "所选应用无效，请重新选择要扫描的应用后再试。",
            detail,
        )
    }

    pub fn scan_not_found(scan_id: &str) -> Self {
        Self::with_detail(
            ErrorCode::ScanNotFound,
            "扫描会话不存在或已过期。",
            format!("scan id: {scan_id}"),
        )
    }

    pub fn scan_task_failed(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::ScanTaskFailed,
            "扫描任务异常中止，请重试。",
            detail,
        )
    }

    pub fn cleanup_rejected(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::CleanupRejected,
            "清理计划未通过校验，请重新扫描后再试。",
            detail,
        )
    }

    pub fn cleanup_not_found(plan_id: &str) -> Self {
        Self::with_detail(
            ErrorCode::CleanupNotFound,
            "清理计划不存在或已过期，请重新生成。",
            format!("plan id: {plan_id}"),
        )
    }

    pub fn cleanup_failed(detail: impl Into<String>) -> Self {
        Self::with_detail(ErrorCode::CleanupFailed, "清理执行失败，请重试。", detail)
    }

    pub fn history_unavailable(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::HistoryUnavailable,
            "清理记录暂时不可用，请重试。",
            detail,
        )
    }

    pub fn trend_unavailable(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::TrendUnavailable,
            "扫描趋势暂时不可用，请重试。",
            detail,
        )
    }

    pub fn reveal_rejected(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::RevealRejected,
            "无法显示该位置，请重新扫描后再试。",
            detail,
        )
    }

    pub fn reveal_missing(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::RevealFailed,
            "该位置已不存在，可能已被清理或移动。",
            detail,
        )
    }

    pub fn reveal_failed(detail: impl Into<String>) -> Self {
        Self::with_detail(
            ErrorCode::RevealFailed,
            "未能打开访达，请稍后重试。",
            detail,
        )
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self::with_detail(ErrorCode::Internal, "应用内部状态异常，请重试。", detail)
    }
}

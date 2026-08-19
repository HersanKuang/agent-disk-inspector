export type RiskLevel = "safe" | "regenerable" | "review" | "protected";
export type DeleteMode = "trash" | "permanent";

export interface PlatformCapabilities {
  os: string;
  arch: string;
  supportsTrash: boolean;
}

export type ScanAppConfidence = "curated" | "detected" | "candidate";

export interface ScanApp {
  id: string;
  name: string;
  iconDataUrl: string | null;
  confidence: ScanAppConfidence;
}

export interface AppOverview {
  appVersion: string;
  platform: PlatformCapabilities;
  scanTools: string[];
  scanIssueCount: number;
  apps: ScanApp[];
}

export type TargetStatus =
  | "scanned"
  | "missing"
  | "skipped_symlink"
  | "skipped_overlap"
  | "cancelled"
  | "error";

export interface ScanTarget {
  ruleId: string;
  name: string;
  category: string;
  path: string;
  status: TargetStatus;
}

export type ScanTreeNodeKind = "directory" | "file" | "symlink";

export interface ScanTreeNode {
  id: string;
  name: string;
  path: string;
  kind: ScanTreeNodeKind;
  allocatedBytes: number;
  logicalBytes: number;
  fileCount: number;
  children: ScanTreeNode[];
}

export interface ScanGroup {
  id: string;
  ruleId: string;
  appId: string;
  name: string;
  category: string;
  path: string;
  logicalBytes: number;
  allocatedBytes: number;
  fileCount: number;
  directoryCount: number;
  symlinkCount: number;
  risk: RiskLevel;
  defaultSelected: boolean;
  deleteMode: DeleteMode;
  modifiedAt: string | null;
  tree: ScanTreeNode;
}

export interface ScanIssue {
  ruleId: string | null;
  path: string | null;
  message: string;
}

export type RetainedKind = "directory" | "file" | "symlink";

export interface RetainedItem {
  id: string;
  appId: string;
  category: string;
  rootPath: string;
  name: string;
  path: string;
  purpose: string;
  kind: RetainedKind;
  allocatedBytes: number;
  fileCount: number;
}

export interface ScanReport {
  scanId: string;
  startedAt: string;
  finishedAt: string;
  durationMs: number;
  retainedFinishedAt: string;
  retainedDurationMs: number;
  cancelled: boolean;
  totalLogicalBytes: number;
  totalAllocatedBytes: number;
  totalFiles: number;
  totalDirectories: number;
  ruleCount: number;
  matchedGroupCount: number;
  groups: ScanGroup[];
  issues: ScanIssue[];
  targets: ScanTarget[];
  retained: RetainedItem[];
  issuesSuppressed: number;
}

export interface ScanProgress {
  scanId: string;
  currentRuleId: string | null;
  currentRuleName: string | null;
  completedRules: number;
  totalRules: number;
  filesSeen: number;
  bytesSeen: number;
}

export type ErrorCode =
  | "rules_load"
  | "invalid_selection"
  | "scan_not_found"
  | "scan_task_failed"
  | "cleanup_rejected"
  | "cleanup_not_found"
  | "cleanup_failed"
  | "history_unavailable"
  | "trend_unavailable"
  | "reveal_rejected"
  | "reveal_failed"
  | "internal";

export interface AppError {
  code: ErrorCode;
  message: string;
  detail: string | null;
}

export interface StartScanResponse {
  scanId: string;
}

export interface ScanFailure {
  scanId: string;
  error: AppError;
}

export type ScanStatus = "running" | "completed" | "cancelled" | "failed";

export interface ScanStatusSnapshot {
  status: ScanStatus;
  error: AppError | null;
}

export interface CleanupPlanItem {
  targetId: string;
  ruleId: string;
  name: string;
  path: string;
  risk: RiskLevel;
  deleteMode: DeleteMode;
  expectedAllocatedBytes: number;
  expectedFileCount: number;
}

export interface CleanupPlan {
  planId: string;
  scanId: string;
  createdAt: string;
  items: CleanupPlanItem[];
  totalAllocatedBytes: number;
}

export interface CleanupResultItem {
  ruleId: string;
  name: string;
  path: string;
  trashedPath: string;
  allocatedBytes: number;
}

export interface CleanupFailure {
  ruleId: string;
  name: string;
  path: string;
  message: string;
}

export interface CleanupResult {
  planId: string;
  moved: CleanupResultItem[];
  failed: CleanupFailure[];
  totalMovedBytes: number;
}

export type CleanupHistoryItemStatus = "moved" | "failed";

export interface CleanupHistoryItem {
  name: string;
  bytes: number;
  status: CleanupHistoryItemStatus;
  message: string | null;
}

export interface CleanupHistoryEntry {
  id: string;
  finishedAt: string;
  movedCount: number;
  failedCount: number;
  totalMovedBytes: number;
  items: CleanupHistoryItem[];
}

export interface ScanTrendApp {
  appId: string;
  bytes: number;
}

export interface ScanTrendEntry {
  id: string;
  finishedAt: string;
  totalBytes: number;
  cleanableBytes: number;
  retainedBytes: number;
  apps: ScanTrendApp[];
}

export type PageId =
  | "overview"
  | "ranking"
  | "map"
  | "trend"
  | "history"
  | "settings";

export interface OverviewFocus {
  kind: "target" | "retained";
  id: string;
  seq: number;
}

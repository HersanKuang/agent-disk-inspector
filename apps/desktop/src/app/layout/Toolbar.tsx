import { ArrowLeft, LoaderCircle, Play, Square, Trash2 } from "lucide-react";
import { Button } from "@/shared/ui/button";
import { formatBytes } from "@/shared/lib/format";
import type { PageId } from "@/entities/types";

interface ToolbarProps {
  page: PageId;
  scanning: boolean;
  backVisible: boolean;
  overviewActionsVisible: boolean;
  onBack: () => void;
  onScan: () => void;
  scanDisabled: boolean;
  onCancel: () => void;
  cleanupVisible: boolean;
  cleanupDisabled: boolean;
  cleanupPlanning: boolean;
  cleanupCount: number;
  cleanupBytes: number;
  onCleanup: () => void;
}

const pageTitles: Record<PageId, string> = {
  overview: "空间检查",
  ranking: "占用排行",
  map: "空间地图",
  trend: "扫描趋势",
  history: "清理记录",
  settings: "关于与安全",
};

export function Toolbar({
  page,
  scanning,
  backVisible,
  overviewActionsVisible,
  onBack,
  onScan,
  scanDisabled,
  onCancel,
  cleanupVisible,
  cleanupDisabled,
  cleanupPlanning,
  cleanupCount,
  cleanupBytes,
  onCleanup,
}: ToolbarProps) {
  return (
    <header
      className="surface-translucent relative z-[1] flex min-h-[76px] items-end justify-between gap-4 border-b-[0.5px] border-separator bg-toolbar-bg px-6 pt-8 pb-3 backdrop-blur-[30px] backdrop-saturate-[1.2]"
      data-tauri-drag-region="deep"
    >
      <div className="flex min-w-0 items-center gap-3">
        {backVisible ? (
          <Button
            variant="secondary"
            aria-label="返回扫描前页面"
            onClick={onBack}
          >
            <ArrowLeft size={14} strokeWidth={2} aria-hidden="true" />
            返回
          </Button>
        ) : null}
        <h1
          id="page-title"
          className="truncate text-title-1 leading-[1.15] font-bold tracking-[-0.02em]"
        >
          {pageTitles[page]}
        </h1>
      </div>

      {page === "overview" && overviewActionsVisible ? (
        <div className="flex flex-none items-center gap-2">
          {scanning ? (
            <Button variant="secondary" onClick={onCancel}>
              <Square size={13} strokeWidth={2} aria-hidden="true" />
              取消扫描
            </Button>
          ) : null}

          {cleanupVisible ? (
            <>
              {cleanupCount > 0 ? (
                <span className="whitespace-nowrap text-subhead text-label-2 tabular-nums">
                  已选 {cleanupCount} 项 · {formatBytes(cleanupBytes)}
                </span>
              ) : null}
              <Button
                variant={cleanupCount > 0 ? "default" : "secondary"}
                disabled={cleanupDisabled}
                aria-label={
                  cleanupCount > 0 ? `清理所选 ${cleanupCount} 项` : "清理所选"
                }
                onClick={onCleanup}
              >
                {cleanupPlanning ? (
                  <LoaderCircle
                    className="animate-spin"
                    size={15}
                    strokeWidth={2}
                    aria-hidden="true"
                  />
                ) : (
                  <Trash2 size={14} strokeWidth={2} aria-hidden="true" />
                )}
                {cleanupPlanning ? "正在生成计划" : "清理所选"}
              </Button>
            </>
          ) : null}

          <Button onClick={onScan} disabled={scanning || scanDisabled}>
            {scanning ? (
              <LoaderCircle
                className="animate-spin"
                size={15}
                strokeWidth={2}
                aria-hidden="true"
              />
            ) : (
              <Play size={14} strokeWidth={2.1} aria-hidden="true" />
            )}
            {scanning ? "正在扫描" : "开始扫描"}
          </Button>
        </div>
      ) : null}
    </header>
  );
}

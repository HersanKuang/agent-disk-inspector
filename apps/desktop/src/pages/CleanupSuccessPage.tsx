import { AlertTriangle, CircleCheck } from "lucide-react";

interface CleanupSuccessPageProps {
  failedCount: number;
}

export function CleanupSuccessPage({ failedCount }: CleanupSuccessPageProps) {
  const hasFailures = failedCount > 0;

  return (
    <section
      className="flex flex-1 flex-col items-center justify-center gap-4 text-center"
      role="status"
      aria-labelledby="cleanup-success-title"
    >
      <div
        className={`flex size-16 items-center justify-center rounded-[20px] shadow-card ${
          hasFailures ? "bg-macaron-butter" : "bg-macaron-mint"
        }`}
        aria-hidden="true"
      >
        {hasFailures ? (
          <AlertTriangle
            className="text-risk-review"
            size={28}
            strokeWidth={1.9}
          />
        ) : (
          <CircleCheck className="text-risk-safe" size={28} strokeWidth={1.9} />
        )}
      </div>
      <div className="flex max-w-[340px] flex-col items-center gap-1">
        <h2
          id="cleanup-success-title"
          className="text-title-2 font-semibold tracking-[-0.015em]"
        >
          {hasFailures ? "部分项目未移入废纸篓" : "清理成功"}
        </h2>
        <p className="text-body leading-relaxed text-label-2">
          {hasFailures
            ? `有 ${failedCount} 项未能移入废纸篓，返回后可重新扫描并查看当前占用。`
            : "所选项目已移入系统废纸篓"}
        </p>
      </div>
    </section>
  );
}

import { Clock3, Info, ScanSearch, ShieldCheck, Trash2 } from "lucide-react";
import { Badge } from "@/shared/ui/badge";
import { Card } from "@/shared/ui/card";
import { tagIcon, tagIconSize, tagText } from "@/shared/lib/ui";
import type { ScanApp } from "@/entities/types";
import { monogram } from "./AppSelector";

interface PreScanCardProps {
  apps: readonly ScanApp[];
  selectedIds: readonly string[];
}

const MAX_VISIBLE_GLYPHS = 4;
const metaList =
  "mt-4 flex flex-wrap items-center gap-2 text-subhead text-label-2";
const metaItem =
  "inline-flex items-center gap-[6px] rounded-pill border border-separator bg-bg-cell px-2.5 py-1";
const metaItemWarn =
  "inline-flex items-center gap-[6px] rounded-pill border border-orange/25 bg-surface-butter px-2.5 py-1 text-risk-review";

function ScanDial() {
  return (
    <span
      className="relative inline-flex size-16 shrink-0 items-center justify-center rounded-[20px] bg-linear-to-br from-macaron-lilac via-macaron-sky to-macaron-pink shadow-card"
      aria-hidden="true"
    >
      <svg
        className="absolute inset-0 size-full text-accent"
        viewBox="0 0 56 56"
        fill="none"
      >
        <circle
          cx="28"
          cy="28"
          r="26"
          stroke="currentColor"
          strokeOpacity="0.16"
          strokeWidth="1.5"
        />
        <circle
          cx="28"
          cy="28"
          r="20.5"
          stroke="currentColor"
          strokeOpacity="0.12"
          strokeWidth="1"
        />
        <circle
          cx="28"
          cy="28"
          r="26"
          pathLength="100"
          stroke="currentColor"
          strokeWidth="2.4"
          strokeLinecap="round"
          strokeDasharray="38 62"
          transform="rotate(-90 28 28)"
        />
        <circle cx="45.8" cy="46.9" r="2.1" fill="currentColor" />
      </svg>
      <span className="relative inline-flex size-10 items-center justify-center rounded-[13px] bg-linear-to-br from-accent-fill to-accent-fill-2 text-on-accent shadow-accent">
        <ScanSearch size={19} strokeWidth={1.9} />
      </span>
    </span>
  );
}

function AppGlyph({ app }: { app: ScanApp }) {
  if (app.iconDataUrl) {
    return (
      <img
        src={app.iconDataUrl}
        alt=""
        aria-hidden="true"
        draggable={false}
        className="size-[22px] shrink-0 rounded-[6px] bg-bg-cell object-contain shadow-card"
      />
    );
  }

  return (
    <span
      className="inline-flex size-[22px] shrink-0 items-center justify-center rounded-[6px] bg-linear-to-br from-accent-fill to-accent-fill-2 text-[10px] leading-none font-bold text-on-accent"
      aria-hidden="true"
    >
      {monogram(app.name)}
    </span>
  );
}

export function PreScanCard({ apps, selectedIds }: PreScanCardProps) {
  const hasApps = apps.length > 0;
  const selectedApps = apps.filter((app) => selectedIds.includes(app.id));
  const canScan = selectedApps.length > 0;
  const pendingCandidateCount = apps.filter(
    (app) => app.confidence === "candidate" && !selectedIds.includes(app.id),
  ).length;
  const visibleGlyphs = selectedApps.slice(0, MAX_VISIBLE_GLYPHS);
  const extraGlyphCount = selectedApps.length - visibleGlyphs.length;
  const statusLabel = !hasApps
    ? "暂无可扫描项"
    : canScan
      ? "等待开始"
      : "待勾选应用";

  return (
    <section aria-labelledby="auto-scope-title">
      <Card className="relative gap-4 overflow-hidden p-5">
        <div
          className="pointer-events-none absolute inset-0 overflow-hidden"
          aria-hidden="true"
        >
          <span className="absolute -top-24 -right-16 size-56 rounded-full bg-macaron-lilac opacity-70 blur-2xl" />
          <span className="absolute top-8 right-32 size-28 rounded-full bg-macaron-pink opacity-70 blur-2xl" />
          <span className="absolute -bottom-24 left-10 size-44 rounded-full bg-macaron-mint opacity-60 blur-2xl" />
        </div>

        <div className="relative flex items-start gap-4">
          <ScanDial />

          <div className="flex min-w-0 flex-1 flex-col">
            <Badge variant="default">
              <span className={tagIcon} aria-hidden="true">
                {canScan ? (
                  <Clock3 size={tagIconSize} strokeWidth={2} />
                ) : (
                  <Info size={tagIconSize} strokeWidth={2} />
                )}
              </span>
              <span className={tagText}>{statusLabel}</span>
            </Badge>
            <h2
              id="auto-scope-title"
              className="mt-2 text-title-2 leading-tight font-semibold tracking-[-0.015em]"
            >
              尚未扫描
            </h2>
            <p className="mt-1.5 max-w-[640px] text-body leading-relaxed text-label-2">
              {hasApps
                ? canScan
                  ? `已自动识别 ${apps.length} 个 Agent 应用。确认勾选后，点击右上角“开始扫描”，先看清占用与风险，清理与否由你决定。`
                  : `已自动识别 ${apps.length} 个 Agent 应用。请先在下方勾选至少一个应用，再点击右上角“开始扫描”。`
                : "本机磁盘未识别到已支持的 Agent 应用，暂无可扫描范围。"}
            </p>

            {hasApps ? (
              <ul className={metaList} aria-label="本次扫描范围与安全说明">
                <li className={metaItem}>
                  {visibleGlyphs.length > 0 ? (
                    <span
                      className="flex items-center gap-[3px]"
                      aria-hidden="true"
                    >
                      {visibleGlyphs.map((app) => (
                        <AppGlyph key={app.id} app={app} />
                      ))}
                      {extraGlyphCount > 0 ? (
                        <span className="inline-flex size-[22px] shrink-0 items-center justify-center rounded-[6px] bg-fill-2 text-[10px] leading-none font-semibold text-label-2 tabular-nums">
                          +{extraGlyphCount}
                        </span>
                      ) : null}
                    </span>
                  ) : null}
                  <span className="tabular-nums">
                    已选 {selectedApps.length} / {apps.length} 个应用
                  </span>
                </li>
                <li className={metaItem}>
                  <ShieldCheck
                    className="shrink-0 text-risk-safe"
                    size={14}
                    strokeWidth={1.9}
                    aria-hidden="true"
                  />
                  只读扫描
                </li>
                <li className={metaItem}>
                  <Trash2
                    className="shrink-0 text-label-2"
                    size={14}
                    strokeWidth={1.9}
                    aria-hidden="true"
                  />
                  清理仅移入废纸篓
                </li>
                {pendingCandidateCount > 0 ? (
                  <li className={metaItemWarn}>
                    <Info
                      className="shrink-0"
                      size={14}
                      strokeWidth={1.9}
                      aria-hidden="true"
                    />
                    另有 {pendingCandidateCount} 个疑似候选待确认
                  </li>
                ) : null}
              </ul>
            ) : null}
          </div>
        </div>
      </Card>
    </section>
  );
}

import type { LucideIcon } from "lucide-react";
import {
  CircleCheck,
  Copyright,
  Database,
  Laptop,
  LockKeyhole,
  RefreshCw,
  ShieldCheck,
  Trash2,
  WifiOff,
} from "lucide-react";
import appIconUrl from "../../src-tauri/icons/app-icon.svg";
import { Badge } from "@/shared/ui/badge";
import { Card } from "@/shared/ui/card";
import { Separator } from "@/shared/ui/separator";
import { listRowPadding, pageStackNarrow } from "@/shared/lib/ui";
import type { AppOverview } from "@/entities/types";

interface SettingsPageProps {
  overview: AppOverview | null;
}

const groupTitle =
  "mb-2 flex items-center gap-2 px-[2px] text-headline font-semibold text-label before:block before:h-[13px] before:w-[3px] before:shrink-0 before:rounded-pill before:bg-linear-to-b before:from-accent before:to-chart-5 before:content-['']";
const settingsSection = "flex min-w-0 grow flex-col";
const settingsCard = "grow gap-0 overflow-hidden py-0";
const rowIcon =
  "inline-flex size-8 shrink-0 items-center justify-center rounded-[10px]";

export function SettingsPage({ overview }: SettingsPageProps) {
  return (
    <div className={pageStackNarrow}>
      <section className={settingsSection} aria-labelledby="about-heading">
        <h2 id="about-heading" className={groupTitle}>
          应用信息
        </h2>
        <Card className={settingsCard}>
          <div className="flex grow items-center gap-4 bg-linear-to-br from-surface-lilac via-bg-cell to-surface-sky p-5">
            <span
              className="inline-flex size-[52px] shrink-0 overflow-hidden rounded-[14px] shadow-card ring-1 ring-separator"
              aria-hidden="true"
            >
              <img
                src={appIconUrl}
                alt=""
                className="size-full scale-[1.2427] object-cover"
                draggable={false}
              />
            </span>
            <div className="flex min-w-0 flex-1 flex-col">
              <div className="flex flex-wrap items-center gap-2">
                <strong className="text-title-2 leading-tight font-semibold tracking-[-0.015em]">
                  Agent Disk Inspector
                </strong>
                <Badge variant="outline" className="tabular-nums">
                  v{overview?.appVersion ?? "0.1.0"}
                </Badge>
              </div>
              <p className="mt-1 text-subhead leading-relaxed text-label-2">
                本地优先的 AI Coding Agent 磁盘空间检查工具
              </p>
            </div>
          </div>
          <Separator />
          <SettingsRow
            icon={Laptop}
            title="版本"
            detail={`Agent Disk Inspector ${overview?.appVersion ?? "0.1.0"}`}
          />
          <Separator />
          <SettingsRow
            icon={Database}
            title="运行平台"
            detail={
              overview
                ? `${overview.platform.os} · ${overview.platform.arch}`
                : "正在读取…"
            }
          />
          <Separator />
          <SettingsRow
            icon={Copyright}
            title="版权"
            detail="© 2026 Agent Disk Inspector"
          />
        </Card>
      </section>

      <section className={settingsSection} aria-labelledby="safety-heading">
        <h2 id="safety-heading" className={groupTitle}>
          安全说明
        </h2>
        <Card className={settingsCard}>
          <PolicyRow
            icon={ShieldCheck}
            title="扫描始终只读"
            detail="扫描阶段只读取元数据、目录项与有限文件头，不创建、移动或删除文件。"
          />
          <Separator />
          <PolicyRow
            icon={CircleCheck}
            title="清理需二次确认"
            detail="清理前会先生成计划，经你勾选并二次确认后才会移入废纸篓。"
          />
          <Separator />
          <PolicyRow
            icon={Trash2}
            title="清理移入废纸篓"
            detail={
              overview?.platform.supportsTrash
                ? "清理只会把文件移入系统废纸篓，不会直接永久删除。"
                : "当前平台不支持废纸篓，清理功能不可用。"
            }
          />
          <Separator />
          <PolicyRow
            icon={RefreshCw}
            title="执行前重新校验"
            detail="清理执行前会按内置应用根与启发式分类重新检查目标、符号链接和文件状态。"
          />
        </Card>
      </section>

      <section className={settingsSection} aria-labelledby="privacy-heading">
        <h2 id="privacy-heading" className={groupTitle}>
          数据与隐私
        </h2>
        <Card className={settingsCard}>
          <SettingsRow
            icon={LockKeyhole}
            title="本地处理"
            detail="路径、文件名和扫描结果仅在本机处理，不上传到网络。"
          />
          <Separator />
          <SettingsRow
            icon={WifiOff}
            title="无远程资源依赖"
            detail="界面使用系统字体和本地图标，不加载远程字体、脚本或图片。"
          />
        </Card>
      </section>
    </div>
  );
}

interface SettingsRowProps {
  icon: LucideIcon;
  title: string;
  detail: string;
  tone?: "lilac" | "mint";
}

function SettingsRow({
  icon: Icon,
  title,
  detail,
  tone = "lilac",
}: SettingsRowProps) {
  return (
    <div className={`flex min-h-14 grow items-center gap-3 ${listRowPadding}`}>
      <span
        className={`${rowIcon} ${
          tone === "mint"
            ? "bg-macaron-mint text-risk-safe"
            : "bg-macaron-lilac text-accent-text"
        }`}
        aria-hidden="true"
      >
        <Icon size={16} strokeWidth={1.8} />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-[2px]">
        <strong className="text-body font-semibold">{title}</strong>
        <span className="text-subhead text-label-2">{detail}</span>
      </div>
    </div>
  );
}

interface PolicyRowProps {
  icon: LucideIcon;
  title: string;
  detail: string;
}

function PolicyRow({ icon, title, detail }: PolicyRowProps) {
  return <SettingsRow icon={icon} title={title} detail={detail} tone="mint" />;
}

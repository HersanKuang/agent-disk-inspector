import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CircleAlert, X } from "lucide-react";
import { getAppOverview } from "@/shared/api/client";
import { Sidebar } from "@/app/layout/Sidebar";
import { Toolbar } from "@/app/layout/Toolbar";
import { Alert, AlertIcon } from "@/shared/ui/alert";
import { Button } from "@/shared/ui/button";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/shared/ui/tooltip";
import { CleanupPlanDialog } from "@/features/cleanup/CleanupPlanDialog";
import { cleanupOutcome } from "@/features/cleanup/cleanupOutcome";
import { shouldResetCleanupForScan } from "@/features/cleanup/cleanupMachine";
import { useCleanup } from "@/features/cleanup/useCleanup";
import {
  defaultSelectedAppIds,
  parseConfirmedAppIds,
  selectedAppIds as pickSelectedAppIds,
  serializeConfirmedAppIds,
  toggleAppSelection,
} from "@/features/scan/appSelection";
import { useRetainedSelection } from "@/features/scan/useRetainedSelection";
import { useScanSession } from "@/features/scan/useScanSession";
import { useTargetSelection } from "@/features/scan/useTargetSelection";
import { toAppError } from "@/shared/lib/errors";
import { pagePadding } from "@/shared/lib/ui";
import { CleanupSuccessPage } from "@/pages/CleanupSuccessPage";
import { HistoryPage } from "@/pages/HistoryPage";
import { MapPage } from "@/pages/MapPage";
import { OverviewPage } from "@/pages/OverviewPage";
import { RankingPage } from "@/pages/RankingPage";
import { SettingsPage } from "@/pages/SettingsPage";
import { TrendPage } from "@/pages/TrendPage";
import type {
  AppError,
  AppOverview,
  OverviewFocus,
  PageId,
  RetainedItem,
  ScanApp,
  ScanGroup,
} from "@/entities/types";

const EMPTY_GROUPS: ScanGroup[] = [];
const EMPTY_RETAINED: RetainedItem[] = [];
const EMPTY_APPS: ScanApp[] = [];
const CONFIRMED_APPS_KEY = "agent-disk-inspector.confirmed-apps";

function readStoredConfirmedAppIds(): string[] {
  try {
    if (typeof window === "undefined") return [];
    return parseConfirmedAppIds(
      window.localStorage.getItem(CONFIRMED_APPS_KEY),
    );
  } catch {
    return [];
  }
}

function App() {
  const [page, setPage] = useState<PageId>("overview");
  const [overviewFocus, setOverviewFocus] = useState<OverviewFocus | null>(
    null,
  );
  const focusSeqRef = useRef(0);
  const [overview, setOverview] = useState<AppOverview | null>(null);
  const [overviewError, setOverviewError] = useState<AppError | null>(null);
  const [selectedAppIds, setSelectedAppIds] = useState<string[]>([]);
  const [confirmedAppIds, setConfirmedAppIds] = useState<string[]>(
    readStoredConfirmedAppIds,
  );
  const { state, scanning, scan, cancel, dismissError, reset } =
    useScanSession();
  const report = state.report;
  const appList = overview?.apps ?? EMPTY_APPS;
  const activeAppIds = useMemo(
    () => pickSelectedAppIds(appList, selectedAppIds),
    [appList, selectedAppIds],
  );
  const selection = useTargetSelection(
    report?.groups ?? EMPTY_GROUPS,
    report?.scanId ?? null,
  );
  const retainedSelection = useRetainedSelection(
    report?.retained ?? EMPTY_RETAINED,
    report?.scanId ?? null,
  );
  const cleanupTargetIds = useMemo(
    () => [...selection.targetIds, ...retainedSelection.targetIds],
    [selection.targetIds, retainedSelection.targetIds],
  );
  const cleanupSelectedCount =
    selection.selectedCount + retainedSelection.selectedCount;
  const cleanup = useCleanup(report?.scanId ?? null);
  const resetCleanup = cleanup.reset;
  const trackedCleanupScanIdRef = useRef<string | null | undefined>(undefined);
  const mainRef = useRef<HTMLElement>(null);

  useEffect(() => {
    const confirmed = readStoredConfirmedAppIds();
    getAppOverview()
      .then((loaded) => {
        setOverview(loaded);
        setSelectedAppIds(defaultSelectedAppIds(loaded.apps, confirmed));
      })
      .catch((cause: unknown) => setOverviewError(toAppError(cause)));
  }, []);

  const handleToggleApp = useCallback(
    (appId: string) => {
      const app = appList.find((item) => item.id === appId);
      if (app?.confidence === "candidate") {
        const removing = activeAppIds.includes(appId);
        const next = removing
          ? confirmedAppIds.filter((id) => id !== appId)
          : [...confirmedAppIds, appId];
        setConfirmedAppIds(next);
        try {
          window.localStorage.setItem(
            CONFIRMED_APPS_KEY,
            serializeConfirmedAppIds(next),
          );
        } catch {
          // 存储不可用时只影响下次启动的默认勾选，不影响本次扫描。
        }
      }
      setSelectedAppIds((current) => toggleAppSelection(current, appId));
    },
    [activeAppIds, appList, confirmedAppIds],
  );

  const handleScan = useCallback(() => {
    setOverviewFocus(null);
    void scan(activeAppIds);
  }, [scan, activeAppIds]);

  const cleanupPhase = cleanup.state.phase;
  const cleanupResult = cleanup.state.result;
  const cleanupView = cleanupOutcome(cleanupPhase, cleanupResult);

  useEffect(() => {
    const scanId = report?.scanId ?? null;
    if (trackedCleanupScanIdRef.current === scanId) return;
    const shouldReset = shouldResetCleanupForScan(
      trackedCleanupScanIdRef.current,
      scanId,
      cleanupPhase,
    );
    trackedCleanupScanIdRef.current = scanId;
    if (shouldReset) resetCleanup();
  }, [report?.scanId, cleanupPhase, resetCleanup]);

  const handleNavigate = useCallback((next: PageId) => {
    setPage(next);
    if (next !== "overview") setOverviewFocus(null);
  }, []);

  const handleOpenRankingItem = useCallback(
    (kind: OverviewFocus["kind"], id: string) => {
      focusSeqRef.current += 1;
      setOverviewFocus({ kind, id, seq: focusSeqRef.current });
      setPage("overview");
    },
    [],
  );

  const handleGoOverview = useCallback(() => setPage("overview"), []);

  const handleDismissError = useCallback(() => {
    dismissError();
    setOverviewError(null);
  }, [dismissError]);

  const handleCleanupClose = () => {
    cleanup.reset();
  };

  const handleBack = useCallback(() => {
    setOverviewFocus(null);
    resetCleanup();
    reset();
    setOverviewError(null);
    setOverview(null);
    const confirmed = readStoredConfirmedAppIds();
    getAppOverview()
      .then((loaded) => {
        setOverview(loaded);
        setSelectedAppIds(defaultSelectedAppIds(loaded.apps, confirmed));
      })
      .catch((cause: unknown) => setOverviewError(toAppError(cause)));
  }, [resetCleanup, reset]);

  const bannerError = state.error ?? overviewError;

  return (
    <TooltipProvider>
      <div className="grid size-full grid-cols-[236px_minmax(0,1fr)] bg-bg-grouped max-[960px]:grid-cols-[216px_minmax(0,1fr)]">
        <Sidebar activePage={page} onNavigate={handleNavigate} />

        <div className="app-canvas grid min-h-0 min-w-0 grid-rows-[auto_minmax(0,1fr)]">
          <Toolbar
            page={page}
            scanning={scanning}
            backVisible={
              page === "overview" && (report !== null || cleanupView !== null)
            }
            overviewActionsVisible={cleanupView === null}
            onBack={handleBack}
            onScan={handleScan}
            scanDisabled={overview === null || activeAppIds.length === 0}
            onCancel={cancel}
            cleanupVisible={
              report !== null &&
              (report.groups.length > 0 || report.retained.length > 0)
            }
            cleanupDisabled={
              cleanupTargetIds.length === 0 ||
              cleanup.state.phase === "planning" ||
              scanning
            }
            cleanupPlanning={cleanup.state.phase === "planning"}
            cleanupCount={cleanupSelectedCount}
            cleanupBytes={selection.targetBytes + retainedSelection.targetBytes}
            onCleanup={() => void cleanup.requestPlan(cleanupTargetIds)}
          />

          <main
            ref={mainRef}
            className="scrollbar-subtle min-h-0 overflow-auto"
            id="main-content"
            aria-labelledby="page-title"
          >
            <div className={`flex min-h-full flex-col ${pagePadding}`}>
              {bannerError ? (
                <Alert variant="destructive" className="mb-5">
                  <AlertIcon className="text-red">
                    <CircleAlert size={16} strokeWidth={2} aria-hidden="true" />
                  </AlertIcon>
                  <span className="min-w-0 flex-1">{bannerError.message}</span>
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon"
                        aria-label="关闭错误提示"
                        onClick={handleDismissError}
                      >
                        <X size={15} strokeWidth={2} aria-hidden="true" />
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent>关闭提示</TooltipContent>
                  </Tooltip>
                </Alert>
              ) : null}

              {page === "overview" ? (
                cleanupView ? (
                  <CleanupSuccessPage failedCount={cleanupView.failedCount} />
                ) : (
                  <OverviewPage
                    overview={overview}
                    overviewLoading={
                      overview === null && overviewError === null
                    }
                    report={report}
                    progress={state.progress}
                    scanning={scanning}
                    apps={appList}
                    selectedAppIds={activeAppIds}
                    onToggleApp={handleToggleApp}
                    selection={selection}
                    retainedSelection={retainedSelection}
                    cleanupError={
                      cleanup.state.error && !cleanup.state.plan
                        ? cleanup.state.error
                        : null
                    }
                    focus={overviewFocus}
                    scrollRootRef={mainRef}
                  />
                )
              ) : null}

              {page === "ranking" ? (
                <RankingPage
                  report={report}
                  apps={appList}
                  onOpenItem={handleOpenRankingItem}
                  onGoOverview={handleGoOverview}
                />
              ) : null}

              {page === "map" ? (
                <MapPage
                  report={report}
                  apps={appList}
                  onOpenItem={handleOpenRankingItem}
                  onGoOverview={handleGoOverview}
                />
              ) : null}

              {page === "trend" ? (
                <TrendPage apps={appList} onGoOverview={handleGoOverview} />
              ) : null}

              {page === "history" ? (
                <HistoryPage onGoOverview={handleGoOverview} />
              ) : null}

              {page === "settings" ? (
                <SettingsPage overview={overview} />
              ) : null}
            </div>
          </main>
        </div>

        {cleanup.state.plan && cleanupView === null ? (
          <CleanupPlanDialog
            plan={cleanup.state.plan}
            phase={cleanup.state.phase}
            result={cleanup.state.result}
            error={cleanup.state.error}
            onConfirm={() => void cleanup.confirm()}
            onClose={handleCleanupClose}
          />
        ) : null}
      </div>
    </TooltipProvider>
  );
}

export default App;

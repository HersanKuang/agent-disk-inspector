import type { ScanApp } from "@/entities/types";

export function defaultSelectedAppIds(
  apps: readonly ScanApp[],
  confirmedIds: readonly string[] = [],
): string[] {
  return apps
    .filter(
      (app) => app.confidence !== "candidate" || confirmedIds.includes(app.id),
    )
    .map((app) => app.id);
}

export function toggleAppSelection(
  selected: readonly string[],
  appId: string,
): string[] {
  return selected.includes(appId)
    ? selected.filter((id) => id !== appId)
    : [...selected, appId];
}

export function selectedAppIds(
  apps: readonly ScanApp[],
  selected: readonly string[],
): string[] {
  return apps.filter((app) => selected.includes(app.id)).map((app) => app.id);
}

export function parseConfirmedAppIds(raw: string | null): string[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return Array.from(
      new Set(
        parsed.filter((item): item is string => typeof item === "string"),
      ),
    );
  } catch {
    return [];
  }
}

export function serializeConfirmedAppIds(ids: readonly string[]): string {
  return JSON.stringify(Array.from(new Set(ids)));
}

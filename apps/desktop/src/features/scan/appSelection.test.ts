import { describe, expect, it } from "vitest";
import {
  defaultSelectedAppIds,
  parseConfirmedAppIds,
  selectedAppIds,
  serializeConfirmedAppIds,
  toggleAppSelection,
} from "./appSelection";
import type { ScanApp } from "@/entities/types";

const apps: ScanApp[] = [
  { id: "codex", name: "Codex", iconDataUrl: null, confidence: "curated" },
  { id: "doubao", name: "豆包", iconDataUrl: null, confidence: "detected" },
  {
    id: "bundle:com.example.agent",
    name: "Foo Agent",
    iconDataUrl: null,
    confidence: "candidate",
  },
];

describe("app selection", () => {
  it("selects curated and detected apps but not unconfirmed candidates", () => {
    expect(defaultSelectedAppIds(apps)).toEqual(["codex", "doubao"]);
    expect(defaultSelectedAppIds(apps, ["bundle:com.example.agent"])).toEqual([
      "codex",
      "doubao",
      "bundle:com.example.agent",
    ]);
  });

  it("toggles an app id on and off", () => {
    expect(toggleAppSelection(["codex"], "doubao")).toEqual([
      "codex",
      "doubao",
    ]);
    expect(toggleAppSelection(["codex", "doubao"], "codex")).toEqual([
      "doubao",
    ]);
  });

  it("ignores unknown app ids when scanning", () => {
    expect(selectedAppIds(apps, ["missing", "doubao"])).toEqual(["doubao"]);
  });

  it("parses and serializes confirmed app ids defensively", () => {
    expect(parseConfirmedAppIds(null)).toEqual([]);
    expect(parseConfirmedAppIds("not-json")).toEqual([]);
    expect(parseConfirmedAppIds('{"a":1}')).toEqual([]);
    expect(parseConfirmedAppIds('["a", 1, "a", "b"]')).toEqual(["a", "b"]);
    expect(serializeConfirmedAppIds(["a", "a", "b"])).toBe('["a","b"]');
  });
});

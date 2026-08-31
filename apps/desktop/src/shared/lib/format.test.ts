import { describe, expect, it } from "vitest";
import { formatBytes, formatDuration, riskLabels } from "./format";

describe("formatBytes", () => {
  it("formats zero and byte values", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
  });

  it("uses binary units with readable precision", () => {
    expect(formatBytes(1024)).toBe("1.00 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.00 MB");
    expect(formatBytes(2.5 * 1024 ** 3)).toBe("2.50 GB");
  });
});

describe("formatDuration", () => {
  it("formats short and long scans", () => {
    expect(formatDuration(320)).toBe("320 毫秒");
    expect(formatDuration(2400)).toBe("2.4 秒");
    expect(formatDuration(65_000)).toBe("1 分 5 秒");
  });
});

describe("risk labels", () => {
  it("always includes a textual status", () => {
    expect(riskLabels.safe).toBe("低风险");
    expect(riskLabels.review).toBe("需要确认");
  });
});

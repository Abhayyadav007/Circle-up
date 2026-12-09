import { chartGeometry, formatCount, formatDuration, formatWatchTime } from "../lib/format";

describe("formatCount", () => {
  it("shows small numbers as-is and abbreviates thousands and millions", () => {
    expect(formatCount(0)).toBe("0");
    expect(formatCount(999)).toBe("999");
    expect(formatCount(1200)).toBe("1.2K");
    expect(formatCount(15_000)).toBe("15K");
    expect(formatCount(2_500_000)).toBe("2.5M");
  });
  it("never renders NaN for bad input", () => {
    expect(formatCount(NaN)).toBe("0");
    expect(formatCount(undefined as unknown as number)).toBe("0");
  });
});

describe("formatWatchTime", () => {
  it("renders zero as 0 min", () => {
    expect(formatWatchTime(0)).toBe("0 min");
  });
  it("renders minutes under an hour", () => {
    expect(formatWatchTime(5 * 60_000)).toBe("5 min");
  });
  it("renders hours with one decimal", () => {
    expect(formatWatchTime(90 * 60_000)).toBe("1.5 h");
  });
});

describe("formatDuration", () => {
  it("renders m:ss and h:mm:ss", () => {
    expect(formatDuration(65_000)).toBe("1:05");
    expect(formatDuration(3_725_000)).toBe("1:02:05");
  });
  it("returns empty string when unknown", () => {
    expect(formatDuration(null)).toBe("");
  });
});

describe("chartGeometry", () => {
  it("maps points into the box with oldest on the left and max at the top", () => {
    const g = chartGeometry([0, 5, 10], 100, 50);
    expect(g.points).toEqual([
      { x: 0, y: 50 },
      { x: 50, y: 25 },
      { x: 100, y: 0 },
    ]);
  });
  it("draws a flat baseline for all zeros without NaN", () => {
    const g = chartGeometry([0, 0, 0], 100, 50);
    expect(g.points.every((p) => Number.isFinite(p.x) && p.y === 50)).toBe(true);
  });
  it("handles a single point and empty input", () => {
    expect(chartGeometry([3], 100, 50).points).toEqual([{ x: 0, y: 0 }]);
    expect(chartGeometry([], 100, 50).points).toEqual([]);
  });
});

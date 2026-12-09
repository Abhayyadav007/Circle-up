import { formatCount, formatDuration } from "../format";
import { shouldRecordView } from "../viewTracking";

describe("formatDuration", () => {
  it("formats_minutes_and_seconds", () => {
    expect(formatDuration(185_000)).toBe("3:05");
  });
  it("formats_hours", () => {
    expect(formatDuration(3_725_000)).toBe("1:02:05");
  });
  it("treats_missing_or_negative_as_zero", () => {
    expect(formatDuration(null)).toBe("0:00");
    expect(formatDuration(-5)).toBe("0:00");
  });
});

describe("formatCount", () => {
  it("keeps_small_numbers", () => {
    expect(formatCount(999)).toBe("999");
  });
  it("abbreviates_thousands_and_millions", () => {
    expect(formatCount(1_200)).toBe("1.2K");
    expect(formatCount(15_000)).toBe("15K");
    expect(formatCount(2_500_000)).toBe("2.5M");
  });
});

describe("shouldRecordView", () => {
  it("is_false_before_three_seconds", () => {
    expect(shouldRecordView(2_999, 60_000)).toBe(false);
  });
  it("is_true_at_three_seconds", () => {
    expect(shouldRecordView(3_000, 60_000)).toBe(true);
  });
  it("counts_a_clip_shorter_than_three_seconds_once_finished", () => {
    expect(shouldRecordView(1_000, 2_000)).toBe(false);
    expect(shouldRecordView(2_000, 2_000)).toBe(true);
  });
  it("handles_unknown_duration", () => {
    expect(shouldRecordView(3_000, null)).toBe(true);
    expect(shouldRecordView(0, null)).toBe(false);
  });
});

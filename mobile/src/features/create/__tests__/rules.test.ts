import { REEL_MAX_MS, REEL_TOO_LONG_MESSAGE, checkDuration, formatClock } from "../lib/rules";

describe("checkDuration", () => {
  it("rejects_reel_over_90s_with_clear_message", () => {
    expect(checkDuration("reel", REEL_MAX_MS + 1)).toBe("Reels can be up to 90 seconds.");
    expect(REEL_TOO_LONG_MESSAGE).toBe("Reels can be up to 90 seconds.");
  });

  it("accepts_reel_at_exactly_90s", () => {
    expect(checkDuration("reel", 90_000)).toBeNull();
  });

  it("accepts_reel_when_duration_unknown", () => {
    expect(checkDuration("reel", null)).toBeNull();
  });

  it("rejects_long_video_over_15_minutes", () => {
    expect(checkDuration("video", 900_001)).toBe("Videos can be up to 15 minutes.");
    expect(checkDuration("video", 900_000)).toBeNull();
  });
});

describe("formatClock", () => {
  it("formats_milliseconds_as_m_ss", () => {
    expect(formatClock(0)).toBe("0:00");
    expect(formatClock(9_400)).toBe("0:09");
    expect(formatClock(90_000)).toBe("1:30");
  });
});

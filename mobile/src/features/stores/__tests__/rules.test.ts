import {
  MAX_TAGS,
  addTag,
  formatMoney,
  formatTimecode,
  isOpenableUrl,
  parseMajorToMinor,
  parseTimecode,
} from "../lib/rules";

describe("formatMoney", () => {
  it("formats_inr_minor_units_with_rupee_sign", () => {
    expect(formatMoney(49900, "INR")).toBe("₹499.00");
    expect(formatMoney(0, "INR")).toBe("₹0.00");
    expect(formatMoney(5, "INR")).toBe("₹0.05");
  });
  it("groups_thousands", () => {
    expect(formatMoney(123456789, "INR")).toBe("₹1,234,567.89");
  });
  it("falls_back_to_currency_code_for_unknown_currency", () => {
    expect(formatMoney(1250, "XYZ")).toBe("XYZ 12.50");
    expect(formatMoney(1250, "USD")).toBe("$12.50");
  });
});

describe("parseMajorToMinor", () => {
  it("parses_decimal_strings_to_integer_minor_units", () => {
    expect(parseMajorToMinor("499")).toBe(49900);
    expect(parseMajorToMinor("12.5")).toBe(1250);
    expect(parseMajorToMinor(" 0.07 ")).toBe(7);
    expect(parseMajorToMinor("0")).toBe(0);
  });
  it("rejects_garbage_negative_and_too_many_decimals", () => {
    for (const bad of ["", "abc", "-1", "1.234", "1e3", "1,5"]) {
      expect(parseMajorToMinor(bad)).toBeNull();
    }
  });
});

describe("isOpenableUrl", () => {
  it("allows_only_http_and_https", () => {
    expect(isOpenableUrl("https://shop.example/p/1")).toBe(true);
    expect(isOpenableUrl("http://shop.example")).toBe(true);
    for (const bad of ["javascript:alert(1)", "file:///etc/passwd", "upi://pay?x=1", "shop.example", "", "https://"]) {
      expect(isOpenableUrl(bad)).toBe(false);
    }
  });
});

describe("timecodes", () => {
  it("formats_ms_as_m_ss", () => {
    expect(formatTimecode(0)).toBe("0:00");
    expect(formatTimecode(65_000)).toBe("1:05");
  });
  it("parses_m_ss_and_plain_seconds", () => {
    expect(parseTimecode("1:05")).toBe(65_000);
    expect(parseTimecode("45")).toBe(45_000);
    expect(parseTimecode("")).toBeNull();
  });
  it("rejects_invalid_timecodes", () => {
    for (const bad of ["1:75", "-3", "a:b", "1:2:3"]) expect(parseTimecode(bad)).toBeUndefined();
  });
});

describe("addTag", () => {
  it("adds_up_to_ten_and_rejects_the_eleventh", () => {
    let ids: string[] = [];
    for (let i = 0; i < MAX_TAGS; i++) {
      const r = addTag(ids, `p${i}`);
      expect(r.ok).toBe(true);
      if (r.ok) ids = r.ids;
    }
    expect(addTag(ids, "extra")).toEqual({ ok: false, reason: "You can tag up to 10 products." });
  });
  it("ignores_duplicates", () => {
    expect(addTag(["a"], "a")).toEqual({ ok: false, reason: "Already tagged." });
  });
});

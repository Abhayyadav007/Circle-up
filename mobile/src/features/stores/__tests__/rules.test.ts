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

import { validateProductForm, validateStoreForm } from "../lib/rules";

describe("validateProductForm", () => {
  const ok = { title: "Mug", description: "", price: "499", currency: "inr", externalUrl: "https://shop.example/mug", stock: "", imageCount: 0 };

  it("builds_the_api_payload_for_a_valid_form", () => {
    expect(validateProductForm(ok)).toEqual({
      ok: true,
      value: { title: "Mug", description: "", price_minor: 49900, currency: "INR", external_url: "https://shop.example/mug", stock: null },
    });
  });
  it("parses_stock_when_given", () => {
    const r = validateProductForm({ ...ok, stock: "12" });
    expect(r.ok && r.value.stock).toBe(12);
  });
  it("collects_field_errors", () => {
    const r = validateProductForm({ ...ok, title: "  ", price: "-3", currency: "RUPEE", externalUrl: "ftp://x", stock: "-1", imageCount: 11 });
    expect(r).toEqual({
      ok: false,
      errors: {
        title: "Enter a title.",
        price: "Enter a price like 499 or 12.50.",
        currency: "Use a 3-letter currency code.",
        externalUrl: "Enter a full web address starting with http:// or https://.",
        stock: "Stock must be a whole number, or leave it empty.",
        images: "You can add up to 10 images.",
      },
    });
  });
  it("rejects_overlong_title", () => {
    const r = validateProductForm({ ...ok, title: "x".repeat(121) });
    expect(r.ok).toBe(false);
  });
  it("accepts_unicode_title_of_120_characters", () => {
    expect(validateProductForm({ ...ok, title: "é".repeat(120) }).ok).toBe(true);
  });
});

describe("validateStoreForm", () => {
  it("requires_a_name_up_to_80_chars", () => {
    expect(validateStoreForm({ name: " ", description: "" })).toEqual({ ok: false, errors: { name: "Enter a store name." } });
    expect(validateStoreForm({ name: "x".repeat(81), description: "" }).ok).toBe(false);
    expect(validateStoreForm({ name: " Shop ", description: "hi" })).toEqual({ ok: true, value: { name: "Shop", description: "hi" } });
  });
  it("rejects_description_over_2000", () => {
    expect(validateStoreForm({ name: "S", description: "x".repeat(2001) }).ok).toBe(false);
  });
});

import { minorToMajor } from "../lib/rules";
describe("minorToMajor", () => {
  it("round_trips_with_parseMajorToMinor", () => {
    for (const m of [0, 5, 100, 49900, 123456]) expect(parseMajorToMinor(minorToMajor(m))).toBe(m);
    expect(minorToMajor(49900)).toBe("499.00");
  });
});

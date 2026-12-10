import { ctr, formatCredits, formatCtr, spendFraction } from "../lib/metrics";

describe("ctr", () => {
  it("is_clicks_over_impressions", () => expect(ctr(5, 100)).toBeCloseTo(0.05));
  it("is_zero_not_nan_when_no_impressions", () => expect(ctr(0, 0)).toBe(0));
  it("never_exceeds_one", () => expect(ctr(10, 5)).toBe(1));
});
describe("formatCtr", () => {
  it("shows_percent_with_two_decimals", () => {
    expect(formatCtr(0.05)).toBe("5.00%");
    expect(formatCtr(0)).toBe("0.00%");
  });
});
describe("spendFraction", () => {
  it("is_clamped_between_0_and_1", () => {
    expect(spendFraction(50, 200)).toBe(0.25);
    expect(spendFraction(300, 200)).toBe(1);
  });
  it("is_zero_for_zero_budget", () => expect(spendFraction(10, 0)).toBe(0));
});
describe("formatCredits", () => {
  it("groups_thousands_and_labels_test_credits", () => {
    expect(formatCredits(1234567)).toBe("1,234,567 credits");
    expect(formatCredits(1)).toBe("1 credit");
  });
});

import { deliveryLabel } from "../lib/delivery";
describe("deliveryLabel", () => {
  it("maps_every_server_state_to_plain_words", () => {
    expect(deliveryLabel("serving")).toBe("Serving");
    expect(deliveryLabel("daily_cap_reached")).toBe("Daily budget reached");
    expect(deliveryLabel("exhausted")).toBe("Budget used up");
    expect(deliveryLabel("no_creatives")).toBe("No ads attached");
  });
  it("unknown_states_degrade_gracefully", () => {
    expect(deliveryLabel("something_new" as never)).toBe("Unknown");
  });
});

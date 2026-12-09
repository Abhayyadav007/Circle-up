import { newIdempotencyKey, IntentKey } from "../lib/idempotency";

describe("newIdempotencyKey", () => {
  it("is unique, url-safe and bounded", () => {
    const keys = new Set(Array.from({ length: 200 }, () => newIdempotencyKey()));
    expect(keys.size).toBe(200);
    for (const k of keys) expect(k).toMatch(/^[A-Za-z0-9_-]{16,64}$/);
  });
});

describe("IntentKey", () => {
  it("returns the same key until reset so retries are idempotent", () => {
    const ik = new IntentKey();
    const a = ik.current();
    expect(ik.current()).toBe(a);
    ik.reset();
    expect(ik.current()).not.toBe(a);
  });
});

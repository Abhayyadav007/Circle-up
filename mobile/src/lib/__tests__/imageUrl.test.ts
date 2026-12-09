import { makePost } from "@/test/fixtures";

import { pickImageUrl } from "../imageUrl";

const variants = { thumb_url: "https://cdn.test/p1_thumb.jpg", medium_url: "https://cdn.test/p1_medium.jpg" };

describe("pickImageUrl", () => {
  it("returns_the_thumb_variant_for_thumb", () => {
    expect(pickImageUrl(makePost({ image_variants: variants }), "thumb")).toBe(variants.thumb_url);
  });

  it("returns_the_medium_variant_for_medium", () => {
    expect(pickImageUrl(makePost({ image_variants: variants }), "medium")).toBe(variants.medium_url);
  });

  it("returns_the_original_for_original_even_when_variants_exist", () => {
    expect(pickImageUrl(makePost({ image_variants: variants }), "original")).toBe("https://cdn.test/p1.jpg");
  });

  it("falls_back_to_image_url_when_variants_are_null", () => {
    expect(pickImageUrl(makePost({ image_variants: null }), "thumb")).toBe("https://cdn.test/p1.jpg");
    expect(pickImageUrl(makePost({ image_variants: null }), "medium")).toBe("https://cdn.test/p1.jpg");
  });

  it("falls_back_to_image_url_when_variants_are_absent_on_an_old_server", () => {
    const { image_variants: _omit, ...legacy } = makePost();
    expect(pickImageUrl(legacy as never, "medium")).toBe("https://cdn.test/p1.jpg");
  });

  it("falls_back_when_a_single_variant_url_is_empty", () => {
    const partial = { thumb_url: "", medium_url: variants.medium_url };
    expect(pickImageUrl(makePost({ image_variants: partial }), "thumb")).toBe("https://cdn.test/p1.jpg");
  });
});

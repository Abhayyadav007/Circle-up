import type { ImageVariants } from "@/api/types";

export type ImageSize = "thumb" | "medium" | "original";

type WithImage = { image_url: string; image_variants?: ImageVariants | null };

/**
 * Pick the smallest sufficient rendition of a post image. Old posts (and old
 * servers) have no variants, so everything falls back to the original.
 */
export function pickImageUrl(item: WithImage, size: ImageSize): string {
  if (size === "original") return item.image_url;
  const variant = item.image_variants?.[size === "thumb" ? "thumb_url" : "medium_url"];
  return variant || item.image_url;
}

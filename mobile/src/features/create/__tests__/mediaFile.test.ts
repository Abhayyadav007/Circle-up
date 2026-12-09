import { contentTypeFor } from "../lib/mediaFile";

describe("contentTypeFor", () => {
  it("uses_quicktime_for_mov_files_or_mime", () => {
    expect(contentTypeFor("file:///a.MOV", null)).toBe("video/quicktime");
    expect(contentTypeFor("file:///a", "video/quicktime")).toBe("video/quicktime");
  });
  it("defaults_to_mp4", () => {
    expect(contentTypeFor("file:///a.mp4", "video/mp4")).toBe("video/mp4");
    expect(contentTypeFor("file:///a.m4v", undefined)).toBe("video/mp4");
  });
});

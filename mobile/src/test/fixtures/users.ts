import type { PostAuthor, ProfileResponse, UserSummary } from "@/api/types";

export const tokenPairWire = {
  access_token: "access-1",
  refresh_token: "refresh-1",
  token_type: "Bearer",
  expires_in: 900,
};

export function makeUser(overrides: Partial<UserSummary> = {}): UserSummary {
  return { id: "u1", username: "ada", display_name: "Ada L", avatar_url: null, ...overrides };
}

export function makeAuthor(overrides: Partial<PostAuthor> = {}): PostAuthor {
  return makeUser(overrides);
}

export function makeProfile(overrides: Partial<ProfileResponse> = {}): ProfileResponse {
  return {
    id: "u1",
    username: "ada",
    display_name: "Ada L",
    bio: "I build things",
    avatar_url: null,
    created_at: "2026-01-01T00:00:00Z",
    counts: { posts: 2, followers: 5, following: 3 },
    is_following: false,
    is_me: false,
    ...overrides,
  };
}

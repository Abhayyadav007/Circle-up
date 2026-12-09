import type { ApiError } from "@/api/client";

export function apiError(e: unknown): Partial<ApiError> {
  return (e && typeof e === "object" ? e : {}) as Partial<ApiError>;
}

export function errorMessage(e: unknown, fallback = "Something went wrong. Try again."): string {
  return apiError(e).message || fallback;
}

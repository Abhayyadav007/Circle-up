/** Axios-style failures, as the real client's response interceptor would reject them (ApiError). */
export const apiError = (status: number, code: string, message: string) => ({ status, code, message });

export const errors = {
  unauthorized: apiError(401, "unauthorized", "Not signed in"),
  forbidden: apiError(403, "forbidden", "Not allowed"),
  notFound: apiError(404, "not_found", "Not found"),
  tooLarge: apiError(413, "payload_too_large", "Video exceeds the size limit"),
  badLogin: apiError(401, "invalid_credentials", "Invalid email or password"),
  server: apiError(500, "internal", "Something went wrong"),
  network: apiError(0, "network_error", "Network Error"),
};

/** Backend error body, as axios would see it in `response.data`. */
export const errorBody = (code: string, message: string, fields?: { field: string; message: string }[]) => ({
  error: { code, message, fields },
});

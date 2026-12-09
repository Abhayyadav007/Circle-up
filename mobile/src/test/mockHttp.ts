/**
 * Fake HTTP layer for integration tests. Use in a test file with:
 *   jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
 * Real screens, hooks and api modules run; only the network is faked.
 */
type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
type Request = { params?: Record<string, unknown>; body?: unknown; headers?: Record<string, string> };
type Config = { params?: Record<string, unknown>; headers?: Record<string, string> };
type Handler = (req: Request) => unknown;

export type RecordedCall = { method: Method; url: string } & Request;

const routes = new Map<string, Handler>();
export const calls: RecordedCall[] = [];

const key = (method: Method, url: string) => `${method} ${url}`;

export const http = {
  /** Answer `method url` with `data` (or the return value of a function). */
  on(method: Method, url: string, data: Handler | Record<string, unknown> | null) {
    routes.set(key(method, url), typeof data === "function" ? (data as Handler) : () => data);
  },
  /** Make `method url` fail with an ApiError-shaped rejection. */
  fail(method: Method, url: string, status: number, message = "failed", code = "error") {
    routes.set(key(method, url), () => {
      throw { status, code, message };
    });
  },
  reset() {
    routes.clear();
    calls.length = 0;
  },
  callsTo(method: Method, url: string) {
    return calls.filter((c) => c.method === method && c.url === url);
  },
};

async function dispatch(method: Method, url: string, req: Request) {
  calls.push({ method, url, ...req });
  const handler = routes.get(key(method, url));
  if (!handler) throw { status: 404, code: "not_found", message: `unmocked ${method} ${url}` };
  return { data: handler(req) };
}

export const apiClientMock = {
  get: (url: string, cfg?: { params?: Record<string, unknown> }) => dispatch("GET", url, { params: cfg?.params }),
  post: (url: string, body?: unknown, cfg?: Config) => dispatch("POST", url, { body, headers: cfg?.headers }),
  put: (url: string, body?: unknown, cfg?: Config) => dispatch("PUT", url, { body, headers: cfg?.headers }),
  patch: (url: string, body?: unknown, cfg?: Config) => dispatch("PATCH", url, { body, headers: cfg?.headers }),
  delete: (url: string) => dispatch("DELETE", url, {}),
};

import type { ConfigContext, ExpoConfig } from "expo/config";

/**
 * Extends app.json. `API_BASE_URL` (set per build profile in eas.json `env`,
 * or via `eas env:create`) overrides `expo.extra.apiBaseUrl`, so preview and
 * production builds point at a real backend instead of auto-detecting.
 */
export default ({ config }: ConfigContext): ExpoConfig =>
  ({
    ...config,
    extra: {
      ...config.extra,
      apiBaseUrl: process.env.API_BASE_URL?.trim() || config.extra?.apiBaseUrl || "",
    },
  }) as ExpoConfig;

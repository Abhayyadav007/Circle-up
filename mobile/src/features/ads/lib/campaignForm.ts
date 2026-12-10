import type { Cta, CreateCampaignInput, Objective, Placement } from "../api/types";

/** Mirrors backend ads/policy.rs bounds. */
export const MAX_BUDGET = 10_000_000;
export const NAME_MAX = 80;
export const HEADLINE_MAX = 90;
export const KEYWORDS_MAX = 20;
export const KEYWORD_MAX_CHARS = 40;

export type CampaignFormInput = {
  storeId: string;
  name: string;
  objective: Objective;
  dailyBudget: string;
  totalBudget: string;
  /** Run for N days from now; blank = open-ended. */
  days: string;
  placements: Placement[];
  keywords: string;
  contentKind: "video" | "reel" | "post";
  contentId: string;
  headline: string;
  cta: Cta;
  balance: number;
  now: Date;
};

export function parseKeywords(raw: string): string[] {
  const out: string[] = [];
  for (const k of raw.split(",")) {
    const v = k.trim().toLowerCase();
    if (v && !out.includes(v)) out.push(v);
  }
  return out;
}

const wholeNumber = (s: string) => (/^\d{1,9}$/.test(s.trim()) ? Number(s.trim()) : null);
const chars = (s: string) => Array.from(s).length;

export function validateCampaignForm(
  f: CampaignFormInput,
): { ok: true; value: CreateCampaignInput } | { ok: false; errors: Record<string, string> } {
  const errors: Record<string, string> = {};
  const name = f.name.trim();
  const headline = f.headline.trim();
  if (!f.storeId) errors.store = "Choose a store.";
  if (!name) errors.name = "Enter a campaign name.";
  else if (chars(name) > NAME_MAX) errors.name = `Name can be up to ${NAME_MAX} characters.`;

  const daily = wholeNumber(f.dailyBudget);
  const total = wholeNumber(f.totalBudget);
  if (daily === null || daily < 1 || daily > MAX_BUDGET) errors.dailyBudget = "Enter a whole-number daily budget of at least 1.";
  if (total === null || total < 1 || total > MAX_BUDGET) errors.totalBudget = `Enter a whole-number total budget between 1 and ${MAX_BUDGET.toLocaleString("en-US")}.`;
  else if (daily !== null && daily >= 1 && daily > total) errors.dailyBudget = "Daily budget can't be more than the total.";
  else if (total > f.balance) errors.totalBudget = "Not enough test credits.";

  let endsAt: string | undefined;
  if (f.days.trim() !== "") {
    const d = wholeNumber(f.days);
    if (d === null || d < 1 || d > 365) errors.days = "Enter a number of days from 1 to 365.";
    else endsAt = new Date(f.now.getTime() + d * 86_400_000).toISOString();
  }

  if (f.placements.length === 0) errors.placements = "Choose at least one placement.";
  const keywords = parseKeywords(f.keywords);
  if (keywords.length > KEYWORDS_MAX || keywords.some((k) => chars(k) > KEYWORD_MAX_CHARS)) {
    errors.keywords = `Use up to ${KEYWORDS_MAX} keywords of ${KEYWORD_MAX_CHARS} characters or fewer.`;
  }
  if (!f.contentId) errors.content = "Choose what to promote.";
  if (!headline) errors.headline = "Enter a headline.";
  else if (chars(headline) > HEADLINE_MAX) errors.headline = `Headline can be up to ${HEADLINE_MAX} characters.`;

  if (Object.keys(errors).length > 0) return { ok: false, errors };
  return {
    ok: true,
    value: {
      store_id: f.storeId,
      name,
      objective: f.objective,
      daily_budget: daily as number,
      total_budget: total as number,
      ...(endsAt ? { ends_at: endsAt } : {}),
      placements: f.placements,
      keywords,
      creatives: [
        {
          ...(f.contentKind === "post" ? { post_id: f.contentId } : { video_id: f.contentId }),
          headline,
          cta: f.cta,
        },
      ],
    },
  };
}

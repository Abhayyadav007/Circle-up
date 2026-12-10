import { NavigationContext } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useContext, useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import { useContent } from "@/features/studio/hooks/useStudio";
import { useMyStores } from "@/features/stores/hooks/useStores";
import type { RootStackParamList } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import type { Cta, Objective, Placement } from "../api/types";
import { useAdsMutations, useCredits } from "../hooks/useAds";
import { validateCampaignForm } from "../lib/campaignForm";
import { ctaLabel } from "../lib/cta";

const PLACEMENTS: Placement[] = ["feed", "reels", "videos"];
const CTAS: Cta[] = ["shop_now", "learn_more", "watch_more", "visit_store"];
const OBJECTIVES: Objective[] = ["views", "clicks"];

const messageOf = (e: unknown) =>
  e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : "Something went wrong.";

/** Studio > Ads > New campaign (test credits only): store, content, budget, one creative. */
export function CreateCampaignScreen() {
  const nav = useContext(NavigationContext) as NativeStackNavigationProp<RootStackParamList> | undefined;
  const credits = useCredits();
  const stores = useMyStores();
  const content = useContent({});
  const { create } = useAdsMutations();

  const [storeId, setStoreId] = useState("");
  const [contentSel, setContentSel] = useState<{ id: string; kind: "video" | "reel" | "post" } | null>(null);
  const [name, setName] = useState("");
  const [objective, setObjective] = useState<Objective>("views");
  const [daily, setDaily] = useState("");
  const [total, setTotal] = useState("");
  const [days, setDays] = useState("");
  const [placements, setPlacements] = useState<Placement[]>(PLACEMENTS);
  const [keywords, setKeywords] = useState("");
  const [headline, setHeadline] = useState("");
  const [cta, setCta] = useState<Cta>("shop_now");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [serverError, setServerError] = useState<string | null>(null);

  const activeStores = stores.stores.filter((s) => s.status === "active");
  // The server only serves ready + public videos/reels and existing posts.
  const promotable = content.items.filter((c) => c.kind === "post" || (c.status === "ready" && c.visibility === "public"));

  function submit() {
    setServerError(null);
    const v = validateCampaignForm({
      storeId,
      name,
      objective,
      dailyBudget: daily,
      totalBudget: total,
      days,
      placements,
      keywords,
      contentKind: contentSel?.kind ?? "video",
      contentId: contentSel?.id ?? "",
      headline,
      cta,
      balance: credits.data?.balance ?? 0,
      now: new Date(),
    });
    if (!v.ok) return setErrors(v.errors);
    setErrors({});
    create.mutate(v.value, {
      onSuccess: (c) => nav?.replace("StudioCampaignStats", { campaignId: c.id }),
      onError: (e) => setServerError(messageOf(e)),
    });
  }

  const err = (k: string) =>
    errors[k] ? (
      <Text variant="caption" color="danger">
        {errors[k]}
      </Text>
    ) : null;

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.form}>
        <Text variant="caption" color="textSecondary">
          {`Test credits only. Balance: ${credits.data?.balance ?? "…"}`}
        </Text>

        <Text variant="bodyStrong">Store</Text>
        {!stores.isLoading && activeStores.length === 0 ? <Text color="textSecondary">Create a store before running ads.</Text> : null}
        <Choices>
          {activeStores.map((s) => (
            <Chip key={s.id} label={s.name} a11y={`Store ${s.name}`} selected={storeId === s.id} onPress={() => setStoreId(s.id)} />
          ))}
        </Choices>
        {err("store")}

        <Text variant="bodyStrong">Promote</Text>
        <Choices>
          {promotable.map((c) => (
            <Chip
              key={c.id}
              label={c.title || "Untitled"}
              a11y={`Promote ${c.title || "Untitled"}`}
              selected={contentSel?.id === c.id}
              onPress={() => setContentSel({ id: c.id, kind: c.kind })}
            />
          ))}
        </Choices>
        {err("content")}

        <Input label="Campaign name" accessibilityLabel="Campaign name" value={name} onChangeText={setName} error={errors.name} />
        <Text variant="bodyStrong">Objective</Text>
        <Choices>
          {OBJECTIVES.map((o) => (
            <Chip key={o} label={o} a11y={`Objective ${o}`} selected={objective === o} onPress={() => setObjective(o)} />
          ))}
        </Choices>
        <Input label="Daily budget (credits)" accessibilityLabel="Daily budget" keyboardType="number-pad" value={daily} onChangeText={setDaily} error={errors.dailyBudget} />
        <Input label="Total budget (credits)" accessibilityLabel="Total budget" keyboardType="number-pad" value={total} onChangeText={setTotal} error={errors.totalBudget} />
        <Input label="Run for days (empty = no end)" accessibilityLabel="Days" keyboardType="number-pad" value={days} onChangeText={setDays} error={errors.days} />

        <Text variant="bodyStrong">Where it runs</Text>
        <Choices>
          {PLACEMENTS.map((p) => (
            <Chip
              key={p}
              label={p}
              a11y={`Placement ${p}`}
              selected={placements.includes(p)}
              onPress={() => setPlacements((cur) => (cur.includes(p) ? cur.filter((x) => x !== p) : PLACEMENTS.filter((x) => x === p || cur.includes(x))))}
            />
          ))}
        </Choices>
        {err("placements")}
        <Input label="Interest keywords (comma separated, optional)" accessibilityLabel="Keywords" autoCapitalize="none" value={keywords} onChangeText={setKeywords} error={errors.keywords} />

        <Input label="Headline" accessibilityLabel="Headline" value={headline} onChangeText={setHeadline} error={errors.headline} />
        <Choices>
          {CTAS.map((c) => (
            <Chip key={c} label={ctaLabel(c)} a11y={`Button ${ctaLabel(c)}`} selected={cta === c} onPress={() => setCta(c)} />
          ))}
        </Choices>

        {serverError ? (
          <Text variant="caption" color="danger">
            {serverError}
          </Text>
        ) : null}
        <Button label="Launch campaign" accessibilityLabel="Launch campaign" loading={create.isPending} onPress={submit} />
      </ScrollView>
    </Screen>
  );
}

function Choices({ children }: { children: React.ReactNode }) {
  return <View style={styles.choices}>{children}</View>;
}

function Chip({ label, a11y, selected, onPress }: { label: string; a11y: string; selected: boolean; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={a11y}
      accessibilityState={{ selected }}
      onPress={onPress}
      style={[styles.chip, selected && styles.chipOn]}
    >
      <Text variant="caption" style={{ color: selected ? colors.textInverse : colors.textPrimary }} numberOfLines={1}>
        {label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  form: { padding: spacing.lg, gap: spacing.md },
  choices: { flexDirection: "row", flexWrap: "wrap", gap: spacing.sm },
  chip: { paddingHorizontal: spacing.md, paddingVertical: spacing.xs, borderRadius: radius.lg, borderWidth: 1, borderColor: colors.border, maxWidth: 220 },
  chipOn: { backgroundColor: colors.primary, borderColor: colors.primary },
});

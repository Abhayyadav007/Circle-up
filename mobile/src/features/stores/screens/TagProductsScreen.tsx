import { NavigationContext } from "@react-navigation/native";
import { useContext, useEffect, useRef, useState } from "react";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import type { Product, TagInput } from "../api/types";
import { useMyProducts, usePutTags, useTags } from "../hooks/useStores";
import { MAX_TAGS, formatTimecode, parseTimecode } from "../lib/rules";

type Row = { product: Product; timecode: string };

const messageOf = (e: unknown) =>
  e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : "Something went wrong.";

/** Content editor: choose up to 10 of my products to tag on a video/reel/post. */
export function TagProductsScreen({ route }: RouteProps) {
  const { target, id, title } = route.params;
  const nav = useContext(NavigationContext);
  const current = useTags(target, id);
  const mine = useMyProducts();
  const put = usePutTags(target, id);
  const [rows, setRows] = useState<Row[]>([]);
  const [error, setError] = useState<string | null>(null);
  const seeded = useRef(false);

  useEffect(() => {
    if (seeded.current || !current.isSuccess) return;
    seeded.current = true;
    setRows(current.tags.map((t) => ({ product: t.product, timecode: t.timecode_ms == null ? "" : formatTimecode(t.timecode_ms) })));
  }, [current.isSuccess, current.tags]);

  const taggedIds = new Set(rows.map((r) => r.product.id));
  const timed = target === "videos";

  function add(p: Product) {
    if (rows.length >= MAX_TAGS) return setError(`You can tag up to ${MAX_TAGS} products.`);
    setError(null);
    setRows((r) => [...r, { product: p, timecode: "" }]);
  }

  function save() {
    const tags: TagInput[] = [];
    for (const r of rows) {
      if (!timed) {
        tags.push({ product_id: r.product.id });
        continue;
      }
      const tc = parseTimecode(r.timecode);
      if (tc === undefined) return setError("Use a timecode like 1:05.");
      tags.push({ product_id: r.product.id, timecode_ms: tc });
    }
    setError(null);
    put.mutate(tags, { onSuccess: () => nav?.goBack(), onError: (e) => setError(messageOf(e)) });
  }

  if (current.isLoading || mine.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} />
      </Screen>
    );
  }

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content}>
        <Text variant="heading" numberOfLines={2}>{`Tag products on "${title || "Untitled"}"`}</Text>

        <Text variant="bodyStrong">{`Tagged (${rows.length}/${MAX_TAGS})`}</Text>
        {rows.length === 0 ? <Text color="textSecondary">Nothing tagged yet.</Text> : null}
        {rows.map((r) => (
          <View key={r.product.id} style={styles.row}>
            <Text style={styles.grow} numberOfLines={1}>
              {r.product.title}
            </Text>
            {timed ? (
              <Input
                accessibilityLabel={`Timecode for ${r.product.title}`}
                placeholder="0:00"
                value={r.timecode}
                onChangeText={(v) => setRows((cur) => cur.map((x) => (x.product.id === r.product.id ? { ...x, timecode: v } : x)))}
                style={styles.timecode}
              />
            ) : null}
            <Pressable accessibilityRole="button" accessibilityLabel={`Remove ${r.product.title}`} onPress={() => setRows((cur) => cur.filter((x) => x.product.id !== r.product.id))}>
              <Text color="danger" variant="caption">
                Remove
              </Text>
            </Pressable>
          </View>
        ))}

        <Text variant="bodyStrong">Your products</Text>
        {!mine.hasStores || mine.products.length === 0 ? (
          <Text color="textSecondary">Create a store and add products first.</Text>
        ) : (
          mine.products
            .filter((p) => !taggedIds.has(p.id))
            .map((p) => (
              <Pressable key={p.id} accessibilityRole="button" accessibilityLabel={`Tag ${p.title}`} style={styles.row} onPress={() => add(p)}>
                <Text style={styles.grow} numberOfLines={1}>
                  {p.title}
                </Text>
                <Text color="primary" variant="caption">
                  Tag
                </Text>
              </Pressable>
            ))
        )}

        {error ? (
          <Text variant="caption" color="danger">
            {error}
          </Text>
        ) : null}
        <Button label="Save" accessibilityLabel="Save tags" loading={put.isPending} onPress={save} />
      </ScrollView>
    </Screen>
  );
}

type RouteProps = RootStackScreenProps<"StudioTagProducts">;

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  row: { flexDirection: "row", alignItems: "center", gap: spacing.sm, paddingVertical: spacing.xs },
  grow: { flex: 1 },
  timecode: { width: 72, minHeight: 36 },
});

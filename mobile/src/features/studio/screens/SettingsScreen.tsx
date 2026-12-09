import { ActivityIndicator, StyleSheet, View } from "react-native";

import { Screen, Text } from "@/components/ui";
import { colors, spacing } from "@/theme";

import type { Visibility } from "../api/types";
import { FilterChips } from "../components/FilterChips";
import { QueryError } from "../components/QueryError";
import { useStudioSettings, useUpdateSettings } from "../hooks/useStudio";

const OPTIONS = [
  { value: "public" as const, label: "Public" },
  { value: "unlisted" as const, label: "Unlisted" },
  { value: "private" as const, label: "Private" },
];

export function SettingsScreen() {
  const settings = useStudioSettings();
  const update = useUpdateSettings();

  if (settings.isError) {
    return (
      <Screen>
        <QueryError message="Couldn't load your settings." onRetry={() => settings.refetch()} />
      </Screen>
    );
  }
  if (!settings.data) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }

  return (
    <Screen>
      <View style={styles.section}>
        <Text variant="heading">Default visibility for new uploads</Text>
        <FilterChips<Visibility>
          options={OPTIONS}
          selected={settings.data.default_visibility}
          onSelect={(v) => v && update.mutate({ default_visibility: v })}
        />
        {update.isError ? <Text color="danger">Couldn&apos;t save. Try again.</Text> : null}
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({ section: { gap: spacing.md } });

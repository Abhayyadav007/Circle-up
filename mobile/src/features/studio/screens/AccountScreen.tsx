import { useNavigation } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, View } from "react-native";

import { Avatar, Button, Screen, Text } from "@/components/ui";
import { useAuth } from "@/features/auth/hooks/useAuth";
import { useProfile } from "@/features/profile/hooks/useProfile";
import type { RootStackParamList } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import { QueryError } from "../components/QueryError";

type Nav = NativeStackNavigationProp<RootStackParamList>;

type StudioRoute =
  | "StudioDashboard"
  | "StudioContent"
  | "StudioAnalytics"
  | "StudioComments"
  | "StudioCustomization"
  | "StudioSettings"
  | "StudioStores"
  | "StudioAds";

type Section = { label: string; route: StudioRoute } | { label: string; placeholder: string };

const SECTIONS: Section[] = [
  { label: "Dashboard", route: "StudioDashboard" },
  { label: "Content", route: "StudioContent" },
  { label: "Analytics", route: "StudioAnalytics" },
  { label: "Comments", route: "StudioComments" },
  { label: "Customization", route: "StudioCustomization" },
  { label: "Settings", route: "StudioSettings" },
  { label: "Stores", route: "StudioStores" },
  { label: "Ads", route: "StudioAds" },
  { label: "Earn", placeholder: "Wallet and earnings (project 5)" },
  { label: "Live", placeholder: "Live streaming (project 2)" },
  { label: "Subtitles", placeholder: "a later project" },
  { label: "Copyright", placeholder: "a later project" },
  { label: "Audio library", placeholder: "a later project" },
];

/** Account tab: profile summary, sign-out, then the Studio sections. */
export function AccountScreen() {
  const nav = useNavigation<Nav>();
  const { logout } = useAuth();
  const profile = useProfile();
  const p = profile.data;

  function open(section: Section) {
    if ("route" in section) nav.navigate(section.route);
    else nav.navigate("StudioPlaceholder", { title: section.label, project: section.placeholder });
  }

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content}>
        {profile.isError ? (
          <QueryError message="Couldn't load your profile." onRetry={() => profile.refetch()} />
        ) : !p ? (
          <ActivityIndicator color={colors.primary} />
        ) : (
          <View style={styles.identity}>
            <Avatar uri={p.avatar_url} name={p.username} size={72} />
            <View style={styles.names}>
              <Text variant="heading">{p.display_name ?? p.username}</Text>
              <Text color="textSecondary">@{p.username}</Text>
              <View style={styles.counts}>
                <Stat label="Posts" value={p.counts.posts} />
                <Stat label="Followers" value={p.counts.followers} />
                <Stat label="Following" value={p.counts.following} />
              </View>
            </View>
          </View>
        )}

        <Button label="Log out" variant="outline" onPress={logout} />

        <Text variant="heading">Studio</Text>
        {SECTIONS.map((s) => (
          <Pressable
            key={s.label}
            accessibilityRole="button"
            onPress={() => open(s)}
            style={styles.item}
          >
            <Text>{s.label}</Text>
            {"placeholder" in s ? (
              <Text variant="caption" color="textSecondary">
                Soon
              </Text>
            ) : null}
          </Pressable>
        ))}
      </ScrollView>
    </Screen>
  );
}

function Stat({ label, value }: { label: string; value: number }) {
  return (
    <View style={styles.stat}>
      <Text variant="bodyStrong">{value}</Text>
      <Text variant="caption" color="textSecondary">
        {label}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  identity: { flexDirection: "row", gap: spacing.lg, alignItems: "center" },
  names: { flex: 1, gap: 2 },
  counts: { flexDirection: "row", gap: spacing.lg, marginTop: spacing.xs },
  stat: { alignItems: "flex-start" },
  item: {
    flexDirection: "row",
    justifyContent: "space-between",
    paddingVertical: spacing.md,
    borderBottomWidth: StyleSheet.hairlineWidth,
    borderBottomColor: colors.border,
  },
});

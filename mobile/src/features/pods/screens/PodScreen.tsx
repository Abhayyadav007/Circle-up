import { Alert, ActivityIndicator, Pressable, ScrollView, Share, StyleSheet, View } from "react-native";

import type { ApiError } from "@/api/client";
import { Button, Screen, Text } from "@/components/ui";
import { RemoteImage } from "@/components/ui/RemoteImage";
import { QueryError } from "@/features/studio/components/QueryError";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import type { Channel } from "../api/types";
import { useChannels, useJoinPod, useLeavePod, usePod } from "../hooks/usePods";
import { unreadLabel, formatUnread } from "../unread";

export function PodScreen({ route, navigation }: RootStackScreenProps<"Pod">) {
  const { podId } = route.params;
  const pod = usePod(podId);
  const channels = useChannels(podId);
  const join = useJoinPod();
  const leave = useLeavePod(podId);

  if (pod.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }
  if (pod.isError || !pod.data) {
    const notFound = (pod.error as unknown as ApiError | null)?.status === 404;
    return (
      <Screen>
        {notFound ? (
          <Text variant="heading" style={styles.center}>
            Pod not found
          </Text>
        ) : (
          <QueryError message="Couldn't load this pod." onRetry={() => pod.refetch()} />
        )}
      </Screen>
    );
  }

  const p = pod.data;
  const isAdmin = p.my_role === "admin" || p.my_role === "owner";

  const confirmLeave = () =>
    Alert.alert("Leave pod?", `You will lose access to ${p.name} until you join again.`, [
      { text: "Cancel", style: "cancel" },
      { text: "Leave", style: "destructive", onPress: () => leave.mutate(undefined, { onSuccess: () => navigation.goBack() }) },
    ]);

  const open = (c: Channel) => {
    if (!p.is_member) return; // preview only
    navigation.navigate("PodChat", { podId, channelId: c.id, channelName: c.name });
  };

  const list = channels.data ?? [];
  const text = list.filter((c) => c.kind === "text");
  const news = list.filter((c) => c.kind === "announcement");

  return (
    <Screen>
      <ScrollView contentContainerStyle={styles.body}>
        <View style={styles.head}>
          <RemoteImage uri={p.icon_url} style={styles.icon} />
          <View style={styles.headText}>
            <Text variant="title">{p.name}</Text>
            <Text variant="caption" color="textSecondary">
              {p.member_count} {p.member_count === 1 ? "member" : "members"} · {p.visibility === "private" ? "Private" : "Public"}
            </Text>
          </View>
        </View>
        {p.description ? <Text>{p.description}</Text> : null}

        <View style={styles.actions}>
          {p.is_member ? (
            <>
              <Button label="Members" accessibilityLabel="Members" variant="outline" fullWidth={false} onPress={() => navigation.navigate("PodMembers", { podId })} />
              {isAdmin ? (
                <Button label="Settings" accessibilityLabel="Pod settings" variant="outline" fullWidth={false} onPress={() => navigation.navigate("PodSettings", { podId })} />
              ) : null}
              {p.my_role !== "owner" ? (
                <Button label="Leave" accessibilityLabel="Leave pod" variant="ghost" fullWidth={false} onPress={confirmLeave} />
              ) : null}
            </>
          ) : (
            <Button label="Join pod" loading={join.isPending} onPress={() => join.mutate(podId, { onSuccess: () => pod.refetch() })} />
          )}
        </View>
        {join.isError ? <Text color="danger">{(join.error as { message?: string }).message ?? "Couldn't join"}</Text> : null}

        {p.is_member && p.invite_code ? (
          <View style={styles.invite}>
            <View>
              <Text variant="caption" color="textSecondary">
                Invite code
              </Text>
              <Text variant="heading">{p.invite_code}</Text>
            </View>
            <Button
              label="Share"
              accessibilityLabel="Share invite"
              variant="secondary"
              fullWidth={false}
              onPress={() => void Share.share({ message: `Join ${p.name} on Circleup with invite code ${p.invite_code}` }).catch(() => undefined)}
            />
          </View>
        ) : null}

        {channels.isLoading ? <ActivityIndicator color={colors.primary} /> : null}
        {channels.isError ? <QueryError message="Couldn't load channels." onRetry={() => channels.refetch()} /> : null}
        <Section title="Channels" items={text} onOpen={open} disabled={!p.is_member} />
        <Section title="Announcements" items={news} onOpen={open} disabled={!p.is_member} />
      </ScrollView>
    </Screen>
  );
}

function Section({ title, items, onOpen, disabled }: { title: string; items: Channel[]; onOpen: (c: Channel) => void; disabled: boolean }) {
  if (items.length === 0) return null;
  return (
    <View style={styles.section}>
      <Text variant="caption" color="textSecondary">
        {title}
      </Text>
      {items.map((c) => {
        const label = unreadLabel(c.unread_count, c.mention_count);
        return (
          <Pressable key={c.id} accessibilityRole="button" onPress={() => onOpen(c)} style={[styles.channel, disabled && styles.dim]}>
            <View style={styles.channelName}>
              <Text color="textSecondary">{c.kind === "announcement" ? "📢" : "#"}</Text>
              <Text variant="bodyStrong">{c.name}</Text>
            </View>
            {label ? (
              <View accessibilityLabel={label} style={[styles.badge, c.mention_count > 0 && { backgroundColor: colors.danger }]}>
                <Text variant="caption" color="textInverse">
                  {formatUnread(c.unread_count || c.mention_count)}
                </Text>
              </View>
            ) : null}
          </Pressable>
        );
      })}
    </View>
  );
}

const styles = StyleSheet.create({
  body: { gap: spacing.md, paddingBottom: spacing.xxl },
  center: { textAlign: "center", marginTop: spacing.xxl },
  head: { flexDirection: "row", gap: spacing.md, alignItems: "center" },
  icon: { width: 64, height: 64, borderRadius: radius.lg, overflow: "hidden" },
  headText: { flex: 1 },
  actions: { flexDirection: "row", gap: spacing.sm, flexWrap: "wrap" },
  invite: { flexDirection: "row", justifyContent: "space-between", alignItems: "center", backgroundColor: colors.surfaceAlt, padding: spacing.md, borderRadius: radius.md },
  section: { gap: spacing.xs },
  channel: { flexDirection: "row", justifyContent: "space-between", alignItems: "center", paddingVertical: spacing.sm },
  channelName: { flexDirection: "row", gap: spacing.sm, alignItems: "center" },
  dim: { opacity: 0.6 },
  badge: { backgroundColor: colors.primary, borderRadius: radius.pill, paddingHorizontal: spacing.sm, minWidth: 24, alignItems: "center" },
});

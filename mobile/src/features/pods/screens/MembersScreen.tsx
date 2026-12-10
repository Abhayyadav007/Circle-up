import { useState } from "react";
import { ActivityIndicator, Alert, FlatList, StyleSheet, View } from "react-native";

import { Avatar, Button, Screen, Text } from "@/components/ui";
import { useProfile } from "@/features/profile/hooks/useProfile";
import { QueryError } from "@/features/studio/components/QueryError";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import type { Member } from "../api/types";
import { MemberActionsSheet } from "../components/MemberActionsSheet";
import { useMembers, useModeration, usePod } from "../hooks/usePods";
import { allowedActions } from "../policy";

const displayName = (m: Member) => m.user.display_name ?? m.user.username;
const isMuted = (m: Member) => !!m.muted_until && Date.parse(m.muted_until) > Date.now();

export function MembersScreen({ route }: RootStackScreenProps<"PodMembers">) {
  const { podId } = route.params;
  const members = useMembers(podId);
  const pod = usePod(podId);
  const me = useProfile();
  const mod = useModeration(podId);
  const [target, setTarget] = useState<Member | null>(null);
  const [error, setError] = useState<string | null>(null);

  const myRole = pod.data?.my_role ?? null;
  const myId = me.data?.id;
  const actionsFor = (m: Member) => allowedActions(myRole, { role: m.role, muted: isMuted(m) }, m.user.id === myId);

  const run = (p: Promise<unknown>) => {
    setError(null);
    p.catch((e: { message?: string }) => setError(e.message ?? "That didn't work"));
    setTarget(null);
  };
  const confirm = (title: string, message: string, label: string, onConfirm: () => void) =>
    Alert.alert(title, message, [
      { text: "Cancel", style: "cancel" },
      { text: label, style: "destructive", onPress: onConfirm },
    ]);

  if (members.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }
  if (members.isError) {
    return (
      <Screen>
        <QueryError message="Couldn't load members." onRetry={() => members.refetch()} />
      </Screen>
    );
  }

  return (
    <Screen padded={false}>
      {error ? <Text color="danger" style={styles.error}>{error}</Text> : null}
      <FlatList
        data={members.members}
        keyExtractor={(m) => m.user.id}
        contentContainerStyle={styles.list}
        renderItem={({ item }) => {
          const manageable = actionsFor(item).length > 0;
          return (
            <View style={styles.row}>
              <View accessibilityLabel={item.online ? `${displayName(item)} is online` : undefined}>
                <Avatar uri={item.user.avatar_url} name={item.user.username} size={40} />
                {item.online ? <View style={styles.dot} /> : null}
              </View>
              <View style={styles.text}>
                <Text variant="bodyStrong">{displayName(item)}</Text>
                <Text variant="caption" color="textSecondary">@{item.user.username}</Text>
              </View>
              {item.role !== "member" ? <Text variant="caption" color="textLink">{item.role === "owner" ? "Owner" : "Admin"}</Text> : null}
              {isMuted(item) ? <Text variant="caption" color="warning">Muted</Text> : null}
              {manageable ? (
                <Button label="Manage" accessibilityLabel={`Manage ${displayName(item)}`} variant="ghost" fullWidth={false} onPress={() => setTarget(item)} />
              ) : null}
            </View>
          );
        }}
        onEndReachedThreshold={0.5}
        onEndReached={() => members.hasNextPage && !members.isFetchingNextPage && members.fetchNextPage()}
        ListFooterComponent={members.isFetchingNextPage ? <ActivityIndicator color={colors.primary} /> : null}
      />

      <MemberActionsSheet
        name={target ? displayName(target) : null}
        actions={target ? actionsFor(target) : []}
        onClose={() => setTarget(null)}
        onPromote={() => target && run(mod.setRole.mutateAsync({ userId: target.user.id, role: "admin" }))}
        onDemote={() => target && run(mod.setRole.mutateAsync({ userId: target.user.id, role: "member" }))}
        onMute={(minutes) => target && run(mod.mute.mutateAsync({ userId: target.user.id, minutes }))}
        onUnmute={() => target && run(mod.unmute.mutateAsync(target.user.id))}
        onKick={() => {
          const t = target;
          setTarget(null);
          if (t) confirm("Kick member?", `${displayName(t)} will be removed but can rejoin.`, "Kick", () => run(mod.kick.mutateAsync(t.user.id)));
        }}
        onBan={() => {
          const t = target;
          setTarget(null);
          if (t) confirm("Ban member?", `${displayName(t)} will be removed and cannot rejoin.`, "Ban", () => run(mod.ban.mutateAsync({ userId: t.user.id })));
        }}
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  list: { paddingHorizontal: spacing.lg },
  row: { flexDirection: "row", alignItems: "center", gap: spacing.md, paddingVertical: spacing.sm },
  text: { flex: 1 },
  dot: { position: "absolute", right: 0, bottom: 0, width: 10, height: 10, borderRadius: 5, backgroundColor: colors.success },
  error: { paddingHorizontal: spacing.lg, paddingTop: spacing.sm },
});

import { useEffect, useState } from "react";
import { ActivityIndicator, Alert, Pressable, ScrollView, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import { QueryError } from "@/features/studio/components/QueryError";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import { CHANNEL_NAME_MAX, POD_DESCRIPTION_MAX, POD_NAME_MAX, type ChannelKind, type PodVisibility } from "../api/types";
import { normalizeChannelName } from "../channelName";
import { useBans, useChannels, useModeration, usePod, usePodAdmin } from "../hooks/usePods";

const msg = (e: unknown, fallback: string) => (e as { message?: string })?.message ?? fallback;

export function SettingsScreen({ route, navigation }: RootStackScreenProps<"PodSettings">) {
  const { podId } = route.params;
  const pod = usePod(podId);
  const channels = useChannels(podId);
  const admin = usePodAdmin(podId);
  const mod = useModeration(podId);

  const role = pod.data?.my_role ?? null;
  const isAdmin = role === "admin" || role === "owner";
  const bans = useBans(podId, isAdmin);

  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [visibility, setVisibility] = useState<PodVisibility>("public");
  const [newChannel, setNewChannel] = useState("");
  const [newKind, setNewKind] = useState<ChannelKind>("text");
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const [error, setError] = useState<string | null>(null);

  const loadedId = pod.data?.id;
  useEffect(() => {
    if (pod.data) {
      setName(pod.data.name);
      setDescription(pod.data.description);
      setVisibility(pod.data.visibility);
    }
    // Initialise the form once per pod; later refetches must not clobber edits.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loadedId]);

  if (pod.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} style={{ marginTop: spacing.xxl }} />
      </Screen>
    );
  }
  if (pod.isError || !pod.data) {
    return (
      <Screen>
        <QueryError message="Couldn't load this pod." onRetry={() => pod.refetch()} />
      </Screen>
    );
  }
  if (!isAdmin) {
    return (
      <Screen>
        <Text color="textSecondary" style={{ textAlign: "center", marginTop: spacing.xxl }}>
          Only admins can change pod settings.
        </Text>
      </Screen>
    );
  }

  const run = (p: Promise<unknown>, fallback: string) => {
    setError(null);
    return p.catch((e) => setError(msg(e, fallback)));
  };
  const confirm = (title: string, message: string, label: string, onConfirm: () => void) =>
    Alert.alert(title, message, [
      { text: "Cancel", style: "cancel" },
      { text: label, style: "destructive", onPress: onConfirm },
    ]);

  const save = () => {
    const trimmed = name.trim();
    if (!trimmed) return setError("Give your pod a name.");
    void run(admin.update.mutateAsync({ name: trimmed, description: description.trim(), visibility }), "Couldn't save changes");
  };

  const addChannel = () => {
    const normalized = normalizeChannelName(newChannel);
    if (!normalized) return setError("Use letters, numbers and dashes for the channel name.");
    void run(admin.addChannel.mutateAsync({ name: normalized, kind: newKind }).then(() => setNewChannel("")), "Couldn't add the channel");
  };

  const saveRename = () => {
    if (!renaming) return;
    const normalized = normalizeChannelName(renaming.name);
    if (!normalized) return setError("Use letters, numbers and dashes for the channel name.");
    void run(admin.renameChannel.mutateAsync({ channelId: renaming.id, name: normalized }).then(() => setRenaming(null)), "Couldn't rename the channel");
  };

  return (
    <Screen>
      <ScrollView contentContainerStyle={styles.body} keyboardShouldPersistTaps="handled">
        {error ? <Text color="danger">{error}</Text> : null}

        <Text variant="heading">Details</Text>
        <Input label="Name" value={name} onChangeText={setName} maxLength={POD_NAME_MAX} />
        <Input label="Description" value={description} onChangeText={setDescription} maxLength={POD_DESCRIPTION_MAX} multiline />
        <Toggle options={[["public", "Public"], ["private", "Private"]]} value={visibility} onChange={setVisibility} />
        <Button label="Save changes" loading={admin.update.isPending} onPress={save} />

        <Text variant="heading">Invite code</Text>
        <View style={styles.inline}>
          <Text variant="heading">{pod.data.invite_code ?? "—"}</Text>
          <Button
            label="Rotate"
            accessibilityLabel="Rotate invite code"
            variant="outline"
            fullWidth={false}
            onPress={() => confirm("Rotate invite code?", "The old code stops working immediately.", "Rotate", () => void run(admin.rotateInvite.mutateAsync(), "Couldn't rotate the code"))}
          />
        </View>

        <Text variant="heading">Channels</Text>
        {(channels.data ?? []).map((c) =>
          renaming?.id === c.id ? (
            <View key={c.id} style={styles.inline}>
              <View style={{ flex: 1 }}>
                <Input value={renaming.name} onChangeText={(t) => setRenaming({ id: c.id, name: t })} maxLength={CHANNEL_NAME_MAX} autoCapitalize="none" />
              </View>
              <Button label="Save name" fullWidth={false} onPress={saveRename} />
            </View>
          ) : (
            <View key={c.id} style={styles.inline}>
              <Text variant="bodyStrong" style={{ flex: 1 }}>{c.kind === "announcement" ? "📢 " : "# "}{c.name}</Text>
              <Button label="Rename" accessibilityLabel={`Rename ${c.name}`} variant="ghost" fullWidth={false} onPress={() => setRenaming({ id: c.id, name: c.name })} />
              <Button
                label="Delete"
                accessibilityLabel={`Delete ${c.name}`}
                variant="ghost"
                fullWidth={false}
                onPress={() => confirm("Delete channel?", `#${c.name} and its messages will be removed.`, "Delete", () => void run(admin.deleteChannel.mutateAsync(c.id), "Couldn't delete the channel"))}
              />
            </View>
          ),
        )}
        <Input placeholder="New channel name" value={newChannel} onChangeText={setNewChannel} maxLength={CHANNEL_NAME_MAX} autoCapitalize="none" />
        <Toggle options={[["text", "Text"], ["announcement", "Announcement"]]} value={newKind} onChange={setNewKind} />
        <Button label="Add channel" variant="secondary" loading={admin.addChannel.isPending} onPress={addChannel} />

        <Text variant="heading">Banned</Text>
        {bans.isError ? <Text color="danger">Couldn't load bans.</Text> : null}
        {(bans.data ?? []).length === 0 && !bans.isError ? <Text color="textSecondary">No one is banned.</Text> : null}
        {(bans.data ?? []).map((b) => (
          <View key={b.user.id} style={styles.inline}>
            <Text style={{ flex: 1 }}>{b.user.username}</Text>
            <Button label="Unban" accessibilityLabel={`Unban ${b.user.username}`} variant="outline" fullWidth={false} onPress={() => void run(mod.unban.mutateAsync(b.user.id), "Couldn't unban")} />
          </View>
        ))}

        {role === "owner" ? (
          <>
            <Text variant="heading" color="danger">Danger zone</Text>
            <Button
              label="Delete pod"
              variant="outline"
              onPress={() =>
                confirm("Delete pod?", "This removes the pod, its channels and all messages for everyone.", "Delete", () =>
                  void run(admin.deletePod.mutateAsync().then(() => navigation.navigate("Tabs", { screen: "Pods" })), "Couldn't delete the pod"),
                )
              }
            />
          </>
        ) : null}
      </ScrollView>
    </Screen>
  );
}

function Toggle<T extends string>({ options, value, onChange }: { options: [T, string][]; value: T; onChange: (v: T) => void }) {
  return (
    <View style={styles.toggle}>
      {options.map(([v, label]) => (
        <Pressable key={v} accessibilityRole="radio" accessibilityState={{ selected: value === v }} onPress={() => onChange(v)} style={[styles.choice, value === v && styles.on]}>
          <Text variant="bodyStrong" color={value === v ? "textInverse" : "textPrimary"}>{label}</Text>
        </Pressable>
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  body: { gap: spacing.md, paddingBottom: spacing.xxl },
  inline: { flexDirection: "row", alignItems: "center", gap: spacing.sm },
  toggle: { flexDirection: "row", gap: spacing.sm },
  choice: { paddingHorizontal: spacing.lg, paddingVertical: spacing.sm, borderRadius: radius.pill, backgroundColor: colors.surfaceAlt },
  on: { backgroundColor: colors.primary },
});

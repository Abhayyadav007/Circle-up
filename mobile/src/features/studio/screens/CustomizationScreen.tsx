import { useEffect, useState } from "react";
import { ActivityIndicator, ScrollView, StyleSheet } from "react-native";

import type { ApiError } from "@/api/client";
import { Button, Input, Screen, Text } from "@/components/ui";
import { colors, spacing } from "@/theme";

import type { UpdateSettings } from "../api/types";
import { QueryError } from "../components/QueryError";
import { useStudioSettings, useUpdateSettings } from "../hooks/useStudio";

export function CustomizationScreen() {
  const settings = useStudioSettings();
  const update = useUpdateSettings();
  const [name, setName] = useState("");
  const [bio, setBio] = useState("");
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    if (settings.data) {
      setName(settings.data.display_name ?? "");
      setBio(settings.data.bio);
    }
  }, [settings.data]);

  if (settings.isError) {
    return (
      <Screen>
        <QueryError message="Couldn't load your channel." onRetry={() => settings.refetch()} />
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

  const current = settings.data;
  const patch: UpdateSettings = {};
  const trimmedName = name.trim();
  if (trimmedName !== (current.display_name ?? "")) patch.display_name = trimmedName || null;
  if (bio !== current.bio) patch.bio = bio;
  const dirty = Object.keys(patch).length > 0;

  function save() {
    setSaved(false);
    update.mutate(patch, { onSuccess: () => setSaved(true) });
  }

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
        <Input label="Display name" value={name} onChangeText={setName} maxLength={50} />
        <Input
          label="Channel description"
          value={bio}
          onChangeText={setBio}
          multiline
          maxLength={500}
          style={styles.bio}
        />
        {update.isError ? (
          <Text color="danger">{(update.error as unknown as ApiError).message}</Text>
        ) : null}
        {saved && !dirty ? <Text color="success">Saved</Text> : null}
        <Button label="Save" disabled={!dirty} loading={update.isPending} onPress={save} />
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: { padding: spacing.lg, gap: spacing.md },
  bio: { minHeight: 96, textAlignVertical: "top", paddingTop: spacing.md },
});

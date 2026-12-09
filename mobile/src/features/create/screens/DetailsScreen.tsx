import { useNavigation, useRoute, type RouteProp } from "@react-navigation/native";
import * as FileSystem from "expo-file-system";
import { useState } from "react";
import { StyleSheet, View } from "react-native";

import type { VideoVisibility } from "@/api/types";
import { Button, Input, Screen, Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import { useUpload } from "../hooks/useUpload";
import { checkDuration } from "../lib/rules";

const VISIBILITIES: { value: VideoVisibility; label: string }[] = [
  { value: "public", label: "Public" },
  { value: "unlisted", label: "Unlisted" },
  { value: "private", label: "Private" },
];

/** Title/description/visibility form plus upload progress and processing status. */
export function DetailsScreen() {
  const nav = useNavigation();
  const params = useRoute<RouteProp<RootStackParamList, "CreateDetails">>().params;
  const { kind, uri, contentType, durationMs } = params;
  const { state, start, retry } = useUpload();

  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [visibility, setVisibility] = useState<VideoVisibility>("public");

  const lengthError = checkDuration(kind, durationMs);
  const cleanTitle = title.trim();
  const canUpload = !lengthError && (kind === "reel" || cleanTitle.length > 0);

  async function submit() {
    const sizeBytes = params.sizeBytes ?? (await sizeOf(uri));
    await start(
      { uri, contentType, sizeBytes, durationMs },
      { kind, title: cleanTitle, description: description.trim(), visibility },
    );
  }

  if (state.status === "done") {
    return (
      <Screen>
        <Text variant="title">Processing your video</Text>
        <Text color="textSecondary">
          Your {kind} is uploaded. It will appear once it has finished processing.
        </Text>
        <Button label="Done" accessibilityLabel="Done" onPress={() => nav.navigate("Tabs", { screen: "Home" })} />
      </Screen>
    );
  }

  if (state.status === "uploading") {
    const percent = Math.round(state.fraction * 100);
    return (
      <Screen>
        <Text variant="heading">
          {state.phase === "uploading" ? `Uploading… ${percent}%` : "Finishing up…"}
        </Text>
        <View style={styles.track}>
          <View style={[styles.bar, { width: `${percent}%` }]} />
        </View>
      </Screen>
    );
  }

  return (
    <Screen>
      <Input
        label="Title"
        accessibilityLabel="Title"
        placeholder={kind === "reel" ? "Add a title (optional)" : "Add a title"}
        maxLength={100}
        value={title}
        onChangeText={setTitle}
      />
      <Input
        label="Description"
        accessibilityLabel="Description"
        multiline
        maxLength={5000}
        value={description}
        onChangeText={setDescription}
        style={styles.description}
      />
      <View style={styles.row}>
        {VISIBILITIES.map((v) => (
          <Button
            key={v.value}
            label={v.label}
            accessibilityLabel={v.label}
            accessibilityState={{ selected: visibility === v.value }}
            variant={visibility === v.value ? "primary" : "outline"}
            fullWidth={false}
            onPress={() => setVisibility(v.value)}
          />
        ))}
      </View>

      {lengthError ? (
        <Text variant="caption" color="danger">
          {lengthError}
        </Text>
      ) : null}
      {state.status === "error" ? (
        <Text variant="caption" color="danger">
          Upload failed: {state.message}
        </Text>
      ) : null}

      {state.status === "error" ? (
        <Button label="Retry" accessibilityLabel="Retry" onPress={retry} />
      ) : (
        <Button label="Upload" accessibilityLabel="Upload" disabled={!canUpload} onPress={submit} />
      )}
    </Screen>
  );
}

async function sizeOf(uri: string): Promise<number> {
  const info = await FileSystem.getInfoAsync(uri);
  return info.exists && "size" in info ? info.size : 0;
}

const styles = StyleSheet.create({
  description: { minHeight: 96, textAlignVertical: "top", paddingTop: spacing.sm },
  row: { flexDirection: "row", gap: spacing.sm, flexWrap: "wrap" },
  track: { height: 8, borderRadius: 4, backgroundColor: colors.border, overflow: "hidden" },
  bar: { height: 8, backgroundColor: colors.primary },
});

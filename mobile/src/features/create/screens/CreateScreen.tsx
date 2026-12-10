import { useNavigation } from "@react-navigation/native";
import * as ImagePicker from "expo-image-picker";
import { useState } from "react";
import { StyleSheet, View } from "react-native";

import { Button, Screen, Text } from "@/components/ui";
import { spacing } from "@/theme";

import { checkDuration, type UploadKind } from "../lib/rules";
import { contentTypeFor } from "../lib/mediaFile";

/** Create tab: choose what to make, then record in-app or pick from the library. */
export function CreateScreen() {
  const nav = useNavigation();
  const [error, setError] = useState<string | null>(null);

  async function pick(kind: UploadKind) {
    setError(null);
    const result = await ImagePicker.launchImageLibraryAsync({
      mediaTypes: ImagePicker.MediaTypeOptions.Videos,
    });
    const asset = !result.canceled ? result.assets?.[0] : undefined;
    if (!asset) return;

    const durationMs = asset.duration ?? null;
    const tooLong = checkDuration(kind, durationMs);
    if (tooLong) {
      setError(tooLong);
      return;
    }
    nav.navigate("CreateDetails", {
      kind,
      uri: asset.uri,
      contentType: contentTypeFor(asset.uri, asset.mimeType),
      sizeBytes: asset.fileSize ?? null,
      durationMs,
    });
  }

  return (
    <Screen>
      <View style={styles.group}>
        <Text variant="title">Create</Text>
        <Button label="Record video" onPress={() => nav.navigate("Record", { kind: "video" })} />
        <Button label="Upload video" variant="outline" onPress={() => pick("video")} />
        <Button label="Record reel" onPress={() => nav.navigate("Record", { kind: "reel" })} />
        <Button label="Upload reel" variant="outline" onPress={() => pick("reel")} />
        <Button label="Image post" variant="secondary" onPress={() => nav.navigate("CreatePost")} />
        <Button label="Go live" variant="secondary" onPress={() => nav.navigate("GoLive")} />
        {error ? (
          <Text variant="caption" color="danger">
            {error}
          </Text>
        ) : null}
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  group: { gap: spacing.md },
});

import { Ionicons } from "@expo/vector-icons";
import { useNavigation, useRoute, type RouteProp } from "@react-navigation/native";
import { CameraView, useCameraPermissions, useMicrophonePermissions } from "expo-camera";
import { useEffect, useRef, useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";

import { Button, Screen, Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { colors, spacing } from "@/theme";

import { contentTypeFor } from "../lib/mediaFile";
import { REEL_MAX_MS, VIDEO_MAX_MS, formatClock } from "../lib/rules";

/** In-app camera + mic recording. Reels stop themselves at 90 s. */
export function RecordScreen() {
  const nav = useNavigation<{ replace: (n: "CreateDetails", p: RootStackParamList["CreateDetails"]) => void; goBack: () => void }>();
  const { kind } = useRoute<RouteProp<RootStackParamList, "Record">>().params;
  const capMs = kind === "reel" ? REEL_MAX_MS : VIDEO_MAX_MS;

  const [camPerm, requestCam] = useCameraPermissions();
  const [micPerm, requestMic] = useMicrophonePermissions();
  const camera = useRef<CameraView>(null);
  const startedAt = useRef(0);
  const [facing, setFacing] = useState<"back" | "front">("back");
  const [recording, setRecording] = useState(false);
  const [elapsed, setElapsed] = useState(0);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!recording) return;
    const id = setInterval(() => setElapsed(Math.min(Date.now() - startedAt.current, capMs)), 250);
    return () => clearInterval(id);
  }, [recording, capMs]);

  if (!camPerm?.granted || !micPerm?.granted) {
    return (
      <Screen>
        <Text color="textSecondary">Circleup needs your camera and microphone to record.</Text>
        <Button
          label="Allow camera and microphone"
          onPress={async () => {
            await requestCam();
            await requestMic();
          }}
        />
      </Screen>
    );
  }

  async function start() {
    setError(null);
    setElapsed(0);
    startedAt.current = Date.now();
    setRecording(true);
    try {
      const result = await camera.current?.recordAsync({ maxDuration: capMs / 1000 });
      const durationMs = Math.min(Date.now() - startedAt.current, capMs);
      setRecording(false);
      if (!result) return;
      nav.replace("CreateDetails", {
        kind,
        uri: result.uri,
        contentType: contentTypeFor(result.uri, null),
        sizeBytes: null,
        durationMs,
      });
    } catch (err) {
      setRecording(false);
      setError(`Couldn't record: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  return (
    <View style={styles.fill}>
      <CameraView ref={camera} style={styles.fill} facing={facing} mode="video" />
      <View style={styles.overlay} pointerEvents="box-none">
        {recording ? <Text style={styles.clock}>{formatClock(elapsed)}</Text> : null}
        {error ? (
          <Text variant="caption" color="danger" style={styles.error}>
            {error}
          </Text>
        ) : null}
        <View style={styles.controls}>
          <Pressable accessibilityRole="button" accessibilityLabel="Flip camera" disabled={recording} onPress={() => setFacing((f) => (f === "back" ? "front" : "back"))}>
            <Ionicons name="camera-reverse-outline" size={32} color="#fff" />
          </Pressable>
          {recording ? (
            <Pressable accessibilityRole="button" accessibilityLabel="Stop recording" style={[styles.shutter, styles.stop]} onPress={() => camera.current?.stopRecording()} />
          ) : (
            <Pressable accessibilityRole="button" accessibilityLabel="Start recording" style={styles.shutter} onPress={start} />
          )}
          <Pressable accessibilityRole="button" accessibilityLabel="Close camera" disabled={recording} onPress={() => nav.goBack()}>
            <Ionicons name="close" size={32} color="#fff" />
          </Pressable>
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1, backgroundColor: "#000" },
  overlay: { ...StyleSheet.absoluteFillObject, justifyContent: "space-between", padding: spacing.lg },
  clock: { color: "#fff", alignSelf: "center", marginTop: spacing.xl, fontWeight: "700" },
  error: { alignSelf: "center", backgroundColor: "#000a", padding: spacing.sm },
  controls: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", marginTop: "auto", paddingBottom: spacing.xl },
  shutter: { width: 72, height: 72, borderRadius: 36, borderWidth: 4, borderColor: "#fff", backgroundColor: colors.danger },
  stop: { borderRadius: 12 },
});

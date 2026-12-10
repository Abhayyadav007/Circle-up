import { Ionicons } from "@expo/vector-icons";
import { useNavigation } from "@react-navigation/native";
import { CameraView, useCameraPermissions, useMicrophonePermissions } from "expo-camera";
import { useMemo, useRef, useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import { radius, spacing } from "@/theme";

import { TITLE_MAX, useGoLive, type CameraLike } from "../hooks/useGoLive";
import type { HealthLevel } from "../lib/health";

export const CHUNK_SECONDS = 4;

const DOT: Record<HealthLevel, string> = {
  good: "#22c55e",
  degraded: "#f59e0b",
  stalled: "#f97316",
  offline: "#ef4444",
  failed: "#ef4444",
};

/** Phone broadcast: camera preview, title, start/stop, upload progress and connection health. */
export function GoLiveScreen() {
  const nav = useNavigation<{ navigate: (n: "Watch", p: { videoId: string }) => void; goBack: () => void }>();
  const [camPerm, requestCam] = useCameraPermissions();
  const [micPerm, requestMic] = useMicrophonePermissions();
  const camera = useRef<CameraView>(null);
  const [facing, setFacing] = useState<"back" | "front">("front");
  const [title, setTitle] = useState("");

  const cameraLike = useMemo<CameraLike>(
    () => ({
      record: async () => camera.current?.recordAsync({ maxDuration: CHUNK_SECONDS }),
      stop: () => camera.current?.stopRecording(),
    }),
    [],
  );
  const live = useGoLive(cameraLike);

  if (!camPerm?.granted || !micPerm?.granted) {
    return (
      <Screen>
        <Text color="textSecondary">Circleup needs your camera and microphone to go live.</Text>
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

  const broadcasting = live.phase === "live" || live.phase === "ending" || live.phase === "end_failed";

  return (
    <View style={styles.fill}>
      <CameraView ref={camera} style={styles.fill} facing={facing} mode="video" videoQuality="720p" />
      <View style={styles.overlay} pointerEvents="box-none">
        <View style={styles.top}>
          {broadcasting ? (
            <View style={styles.status}>
              <View style={[styles.dot, { backgroundColor: DOT[live.health.level] }]} />
              <Text color="textInverse" variant="bodyStrong">
                {live.health.label}
              </Text>
            </View>
          ) : (
            <View />
          )}
          {live.phase === "idle" ? (
            <>
              <Pressable accessibilityRole="button" accessibilityLabel="Flip camera" onPress={() => setFacing((f) => (f === "back" ? "front" : "back"))}>
                <Ionicons name="camera-reverse-outline" size={30} color="#fff" />
              </Pressable>
              <Pressable accessibilityRole="button" accessibilityLabel="Close" onPress={() => nav.goBack()}>
                <Ionicons name="close" size={30} color="#fff" />
              </Pressable>
            </>
          ) : null}
        </View>

        <View style={styles.panel}>
          {live.error ? (
            <Text variant="caption" color="danger">
              {live.error}
            </Text>
          ) : null}

          {live.phase === "idle" || live.phase === "starting" ? (
            <>
              <Input
                placeholder="What's your stream about?"
                value={title}
                onChangeText={setTitle}
                maxLength={TITLE_MAX}
              />
              <Button label="Go live" loading={live.phase === "starting"} onPress={() => live.start(title)} />
            </>
          ) : null}

          {live.phase === "live" ? (
            <>
              <Text variant="caption" color="textInverse">
                Uploaded {live.stats.uploaded} · Waiting {live.stats.pending}
              </Text>
              <Button label="End stream" variant="secondary" onPress={live.end} />
            </>
          ) : null}

          {live.phase === "ending" ? (
            <Text color="textInverse" variant="bodyStrong">
              Finishing upload…
            </Text>
          ) : null}

          {live.phase === "end_failed" ? <Button label="Retry ending" onPress={live.end} /> : null}

          {live.phase === "ended" ? (
            <>
              <Text variant="heading" color="textInverse">
                Stream ended
              </Text>
              {live.stream?.vod_video_id ? (
                <Button
                  label="View recording"
                  onPress={() => nav.navigate("Watch", { videoId: live.stream!.vod_video_id! })}
                />
              ) : null}
              <Button label="Done" variant="outline" onPress={() => nav.goBack()} />
            </>
          ) : null}
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1, backgroundColor: "#000" },
  overlay: { ...StyleSheet.absoluteFillObject, justifyContent: "space-between", padding: spacing.lg },
  top: { flexDirection: "row", justifyContent: "space-between", alignItems: "center", marginTop: spacing.xl, gap: spacing.md },
  status: { flexDirection: "row", alignItems: "center", gap: spacing.sm, backgroundColor: "#000a", borderRadius: radius.md, padding: spacing.sm },
  dot: { width: 10, height: 10, borderRadius: 5 },
  panel: { gap: spacing.sm, paddingBottom: spacing.xl, backgroundColor: "#0008", borderRadius: radius.lg, padding: spacing.md },
});

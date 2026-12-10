import { useNavigation } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import { POD_DESCRIPTION_MAX, POD_NAME_MAX, type PodVisibility } from "../api/types";
import { useCreatePod } from "../hooks/usePods";

export function CreatePodScreen() {
  const nav = useNavigation<NativeStackNavigationProp<RootStackParamList>>();
  const create = useCreatePod();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [visibility, setVisibility] = useState<PodVisibility>("public");
  const [error, setError] = useState<string | null>(null);

  const submit = () => {
    if (create.isPending) return;
    const trimmed = name.trim();
    if (!trimmed) return setError("Give your pod a name.");
    setError(null);
    create.mutate(
      { name: trimmed, description: description.trim(), visibility },
      {
        onSuccess: (pod) => nav.replace("Pod", { podId: pod.id }),
        onError: (e) => setError((e as { message?: string }).message ?? "Couldn't create the pod"),
      },
    );
  };

  return (
    <Screen>
      <ScrollView contentContainerStyle={styles.form} keyboardShouldPersistTaps="handled">
        <Input label="Name" placeholder="Pod name" value={name} onChangeText={setName} maxLength={POD_NAME_MAX} />
        <Input
          label="Description"
          placeholder="What is this pod about?"
          value={description}
          onChangeText={setDescription}
          maxLength={POD_DESCRIPTION_MAX}
          multiline
        />
        <View style={styles.vis}>
          {(["public", "private"] as const).map((v) => (
            <Pressable key={v} onPress={() => setVisibility(v)} accessibilityRole="radio" accessibilityState={{ selected: visibility === v }} style={[styles.choice, visibility === v && styles.on]}>
              <Text variant="bodyStrong" color={visibility === v ? "textInverse" : "textPrimary"}>
                {v === "public" ? "Public" : "Private"}
              </Text>
            </Pressable>
          ))}
        </View>
        <Text variant="caption" color="textSecondary">
          {visibility === "public" ? "Anyone can find and join this pod." : "Only people with the invite code can join."}
        </Text>
        {error ? <Text color="danger">{error}</Text> : null}
        <Button label="Create pod" loading={create.isPending} onPress={submit} />
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  form: { gap: spacing.md },
  vis: { flexDirection: "row", gap: spacing.sm },
  choice: { paddingHorizontal: spacing.lg, paddingVertical: spacing.sm, borderRadius: radius.pill, backgroundColor: colors.surfaceAlt },
  on: { backgroundColor: colors.primary },
});

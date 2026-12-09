import { useNavigation } from "@react-navigation/native";
import type { NativeStackNavigationProp } from "@react-navigation/native-stack";
import { useState } from "react";
import { StyleSheet } from "react-native";

import { Button, Input, Screen, Text } from "@/components/ui";
import type { RootStackParamList } from "@/navigation/types";
import { spacing } from "@/theme";

import { normalizeInviteCode } from "../invite";
import { useJoinByCode } from "../hooks/usePods";

export function JoinPodScreen() {
  const nav = useNavigation<NativeStackNavigationProp<RootStackParamList>>();
  const join = useJoinByCode();
  const [code, setCode] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = () => {
    if (join.isPending || !normalizeInviteCode(code)) return;
    setError(null);
    join.mutate(code, {
      onSuccess: (pod) => nav.replace("Pod", { podId: pod.id }),
      onError: (e) => setError((e as { message?: string }).message ?? "Couldn't join with that code"),
    });
  };

  return (
    <Screen style={styles.form}>
      <Text variant="body" color="textSecondary">
        Enter the invite code you were given.
      </Text>
      <Input placeholder="Invite code" value={code} onChangeText={setCode} autoCapitalize="characters" autoCorrect={false} onSubmitEditing={submit} />
      {error ? <Text color="danger">{error}</Text> : null}
      <Button label="Join pod" loading={join.isPending} disabled={!normalizeInviteCode(code)} onPress={submit} />
    </Screen>
  );
}

const styles = StyleSheet.create({ form: { gap: spacing.md } });

import { Ionicons } from "@expo/vector-icons";
import { useNavigation } from "@react-navigation/native";
import { Pressable } from "react-native";

import { colors, spacing } from "@/theme";

/** Header-right wallet icon; opens the Wallet screen. */
export function WalletButton() {
  const navigation = useNavigation();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel="Wallet"
      onPress={() => navigation.navigate("Wallet" as never)}
      style={{ marginRight: spacing.lg }}
    >
      <Ionicons name="wallet-outline" size={24} color={colors.textPrimary} />
    </Pressable>
  );
}

import { Ionicons } from "@expo/vector-icons";
import { useState } from "react";
import { Pressable } from "react-native";

import { colors, spacing } from "@/theme";

import { ComingSoonSheet } from "./ComingSoonSheet";

/** Header-right wallet icon; opens the coming-soon sheet. */
export function WalletButton() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Wallet"
        onPress={() => setOpen(true)}
        style={{ marginRight: spacing.lg }}
      >
        <Ionicons name="wallet-outline" size={24} color={colors.textPrimary} />
      </Pressable>
      <ComingSoonSheet visible={open} onClose={() => setOpen(false)} />
    </>
  );
}

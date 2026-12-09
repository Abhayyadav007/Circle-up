import { Pressable, StyleSheet, View } from "react-native";

import { Text } from "@/components/ui";
import { colors, radius, spacing } from "@/theme";

type Props<T extends string> = {
  options: { value: T | undefined; label: string }[];
  selected: T | undefined;
  onSelect: (value: T | undefined) => void;
};

export function FilterChips<T extends string>({ options, selected, onSelect }: Props<T>) {
  return (
    <View style={styles.row}>
      {options.map((o) => {
        const active = o.value === selected;
        return (
          <Pressable
            key={o.label}
            accessibilityRole="button"
            accessibilityState={{ selected: active }}
            onPress={() => onSelect(o.value)}
            style={[styles.chip, active && styles.active]}
          >
            <Text variant="caption" style={{ color: active ? colors.textInverse : colors.textPrimary }}>
              {o.label}
            </Text>
          </Pressable>
        );
      })}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", flexWrap: "wrap", gap: spacing.sm },
  chip: {
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.xs + 2,
    borderRadius: radius.pill,
    borderWidth: 1,
    borderColor: colors.border,
  },
  active: { backgroundColor: colors.primary, borderColor: colors.primary },
});

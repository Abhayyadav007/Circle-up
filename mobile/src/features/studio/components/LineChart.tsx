import { StyleSheet, View } from "react-native";
import Svg, { Polyline } from "react-native-svg";

import { Text } from "@/components/ui";
import { colors, spacing } from "@/theme";

import { chartGeometry } from "../lib/format";

export type LineChartDatum = { date: string; value: number };

type Props = {
  data: LineChartDatum[];
  width: number;
  height: number;
  accessibilityLabel: string;
};

/** Minimal SVG line chart: oldest left, a flat baseline when everything is zero. */
export function LineChart({ data, width, height, accessibilityLabel }: Props) {
  if (data.length === 0) {
    return (
      <View style={[styles.empty, { width, height }]}>
        <Text color="textSecondary">No data yet</Text>
      </View>
    );
  }
  const { points } = chartGeometry(
    data.map((d) => d.value),
    width,
    height,
  );
  const short = (d: string) => d.slice(5); // YYYY-MM-DD -> MM-DD
  const first = data[0]!;
  const last = data[data.length - 1]!;

  return (
    <View accessible accessibilityLabel={accessibilityLabel}>
      <Svg width={width} height={height}>
        <Polyline
          points={points.map((p) => `${p.x},${p.y}`).join(" ")}
          fill="none"
          stroke={colors.primary}
          strokeWidth={2}
        />
      </Svg>
      <View style={styles.axis}>
        <Text variant="caption" color="textSecondary">
          {short(first.date)}
        </Text>
        <Text variant="caption" color="textSecondary">
          {short(last.date)}
        </Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  empty: { alignItems: "center", justifyContent: "center" },
  axis: { flexDirection: "row", justifyContent: "space-between", marginTop: spacing.xs },
});

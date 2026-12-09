import type { RootStackScreenProps } from "@/navigation/types";
import { Screen, Text } from "@/components/ui";

/** Studio sections whose backing project hasn't shipped yet. */
export function PlaceholderScreen({ route }: RootStackScreenProps<"StudioPlaceholder">) {
  const { title, project } = route.params;
  return (
    <Screen>
      <Text variant="title">{title}</Text>
      <Text color="textSecondary">Coming with {project}</Text>
    </Screen>
  );
}

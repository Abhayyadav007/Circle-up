import { Ionicons } from "@expo/vector-icons";
import { createBottomTabNavigator } from "@react-navigation/bottom-tabs";

import { WalletButton } from "@/components/WalletButton";
import { CreateScreen } from "@/features/create/screens/CreateScreen";
import { FeedScreen } from "@/features/feed/screens/FeedScreen";
import { PodsScreen } from "@/features/pods/screens/PodsScreen";
import { AccountScreen } from "@/features/studio/screens/AccountScreen";
import { VideosScreen } from "@/features/videos/screens/VideosScreen";
import { colors } from "@/theme";

import type { MainTabParamList } from "./types";

const Tab = createBottomTabNavigator<MainTabParamList>();

type IconName = React.ComponentProps<typeof Ionicons>["name"];

const ICONS: Record<keyof MainTabParamList, { on: IconName; off: IconName }> = {
  Home: { on: "home", off: "home-outline" },
  Videos: { on: "play-circle", off: "play-circle-outline" },
  Create: { on: "add-circle", off: "add-circle-outline" },
  Pods: { on: "people-circle", off: "people-circle-outline" },
  Account: { on: "person-circle", off: "person-circle-outline" },
};

export function TabNavigator() {
  return (
    <Tab.Navigator
      screenOptions={({ route }) => ({
        headerShown: true,
        headerRight: () => <WalletButton />,
        tabBarShowLabel: false,
        tabBarAccessibilityLabel: route.name,
        tabBarActiveTintColor: colors.primary,
        tabBarInactiveTintColor: colors.textSecondary,
        headerTintColor: colors.textPrimary,
        tabBarIcon: ({ focused, color, size }) => (
          <Ionicons name={focused ? ICONS[route.name].on : ICONS[route.name].off} size={size} color={color} />
        ),
      })}
    >
      <Tab.Screen name="Home" component={FeedScreen} />
      <Tab.Screen name="Videos" component={VideosScreen} />
      <Tab.Screen name="Create" component={CreateScreen} />
      <Tab.Screen name="Pods" component={PodsScreen} />
      <Tab.Screen name="Account" component={AccountScreen} />
    </Tab.Navigator>
  );
}

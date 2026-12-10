import { AdsScreen } from "@/features/ads/screens/AdsScreen";
import { CampaignStatsScreen } from "@/features/ads/screens/CampaignStatsScreen";
import { CreateCampaignScreen } from "@/features/ads/screens/CreateCampaignScreen";
import { StoreScreen } from "@/features/stores/screens/StoreScreen";
import { StudioProductScreen } from "@/features/stores/screens/StudioProductScreen";
import { StudioStoreScreen } from "@/features/stores/screens/StudioStoreScreen";
import { StudioStoresScreen } from "@/features/stores/screens/StudioStoresScreen";
import { TagProductsScreen } from "@/features/stores/screens/TagProductsScreen";
import { NavigationContainer } from "@react-navigation/native";
import { createNativeStackNavigator } from "@react-navigation/native-stack";
import { ActivityIndicator, View } from "react-native";

import { DetailsScreen } from "@/features/create/screens/DetailsScreen";
import { RecordScreen } from "@/features/create/screens/RecordScreen";
import { GoLiveScreen } from "@/features/live/screens/GoLiveScreen";
import { LiveWatchScreen } from "@/features/live/screens/LiveWatchScreen";
import { CreatePostScreen } from "@/features/post/screens/CreatePostScreen";
import { LoginScreen } from "@/features/auth/screens/LoginScreen";
import { SignupScreen } from "@/features/auth/screens/SignupScreen";
import { EarningsScreen } from "@/features/wallet/screens/EarningsScreen";
import { LinkedWalletsScreen } from "@/features/wallet/screens/LinkedWalletsScreen";
import { TopUpScreen } from "@/features/wallet/screens/TopUpScreen";
import { TransactionsScreen } from "@/features/wallet/screens/TransactionsScreen";
import { WalletScreen } from "@/features/wallet/screens/WalletScreen";
import { PostDetailScreen } from "@/features/post/screens/PostDetailScreen";
import { AnalyticsScreen } from "@/features/studio/screens/AnalyticsScreen";
import { CommentsScreen } from "@/features/studio/screens/CommentsScreen";
import { ContentScreen } from "@/features/studio/screens/ContentScreen";
import { CustomizationScreen } from "@/features/studio/screens/CustomizationScreen";
import { DashboardScreen } from "@/features/studio/screens/DashboardScreen";
import { PlaceholderScreen } from "@/features/studio/screens/PlaceholderScreen";
import { SettingsScreen } from "@/features/studio/screens/SettingsScreen";
import { ChatScreen } from "@/features/pods/screens/ChatScreen";
import { CreatePodScreen } from "@/features/pods/screens/CreatePodScreen";
import { JoinPodScreen } from "@/features/pods/screens/JoinPodScreen";
import { MembersScreen } from "@/features/pods/screens/MembersScreen";
import { PodScreen } from "@/features/pods/screens/PodScreen";
import { SettingsScreen as PodSettingsScreen } from "@/features/pods/screens/SettingsScreen";
import { PodsRealtimeProvider } from "@/features/pods/realtime/PodsRealtimeProvider";
import { ReelsScreen } from "@/features/reels/screens/ReelsScreen";
import { WatchScreen } from "@/features/videos/screens/WatchScreen";
import { ProfileScreen } from "@/features/profile/screens/ProfileScreen";
import { useAuthStore } from "@/store/authStore";
import { colors } from "@/theme";

import { TabNavigator } from "./TabNavigator";
import type { RootStackParamList } from "./types";

const Stack = createNativeStackNavigator<RootStackParamList>();

export function RootNavigator() {
  const hydrating = useAuthStore((s) => s.hydrating);
  const isAuthenticated = useAuthStore((s) => s.isAuthenticated);

  if (hydrating) {
    return (
      <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
        <ActivityIndicator color={colors.primary} size="large" />
      </View>
    );
  }

  return (
    <NavigationContainer>
      <PodsRealtimeProvider>
      <Stack.Navigator screenOptions={{ headerTintColor: colors.textPrimary }}>
        {isAuthenticated ? (
          <>
            <Stack.Screen name="Tabs" component={TabNavigator} options={{ headerShown: false }} />
            <Stack.Screen
              name="PostDetail"
              component={PostDetailScreen}
              options={{ title: "Post" }}
            />
            <Stack.Screen
              name="Reels"
              component={ReelsScreen}
              options={{ headerShown: false, animation: "slide_from_bottom" }}
            />
            <Stack.Screen name="Watch" component={WatchScreen} options={{ title: "" }} />
            <Stack.Screen name="PodCreate" component={CreatePodScreen} options={{ title: "New pod" }} />
            <Stack.Screen name="PodJoin" component={JoinPodScreen} options={{ title: "Join a pod" }} />
            <Stack.Screen name="Pod" component={PodScreen} options={{ title: "Pod" }} />
            <Stack.Screen name="PodChat" component={ChatScreen} options={{ title: "" }} />
            <Stack.Screen name="PodMembers" component={MembersScreen} options={{ title: "Members" }} />
            <Stack.Screen name="PodSettings" component={PodSettingsScreen} options={{ title: "Pod settings" }} />
            <Stack.Screen name="LiveWatch" component={LiveWatchScreen} options={{ title: "Live" }} />
            <Stack.Screen
              name="GoLive"
              component={GoLiveScreen}
              options={{ headerShown: false, gestureEnabled: false }}
            />
            <Stack.Screen
              name="UserProfile"
              component={ProfileScreen}
              options={{ title: "Profile" }}
            />
            <Stack.Screen name="StudioDashboard" component={DashboardScreen} options={{ title: "Dashboard" }} />
            <Stack.Screen name="StudioContent" component={ContentScreen} options={{ title: "Content" }} />
            <Stack.Screen name="StudioAnalytics" component={AnalyticsScreen} options={{ title: "Analytics" }} />
            <Stack.Screen name="StudioComments" component={CommentsScreen} options={{ title: "Comments" }} />
            <Stack.Screen
              name="StudioCustomization"
              component={CustomizationScreen}
              options={{ title: "Customization" }}
            />
            <Stack.Screen name="StudioSettings" component={SettingsScreen} options={{ title: "Settings" }} />
            <Stack.Screen
              name="StudioPlaceholder"
              component={PlaceholderScreen}
              options={({ route }) => ({ title: route.params.title })}
            />
            <Stack.Screen name="Wallet" component={WalletScreen} options={{ title: "Wallet" }} />
            <Stack.Screen name="TopUp" component={TopUpScreen} options={{ title: "Top up" }} />
            <Stack.Screen name="LinkedWallets" component={LinkedWalletsScreen} options={{ title: "Linked wallets" }} />
            <Stack.Screen name="Transactions" component={TransactionsScreen} options={{ title: "Transactions" }} />
            <Stack.Screen name="StudioEarnings" component={EarningsScreen} options={{ title: "Earnings" }} />
            <Stack.Screen name="Store" component={StoreScreen} options={{ title: "Store" }} />
            <Stack.Screen name="StudioStores" component={StudioStoresScreen} options={{ title: "Stores" }} />
            <Stack.Screen name="StudioStore" component={StudioStoreScreen} options={{ title: "Manage store" }} />
            <Stack.Screen name="StudioProduct" component={StudioProductScreen} options={{ title: "Product" }} />
            <Stack.Screen name="StudioTagProducts" component={TagProductsScreen} options={{ title: "Tag products" }} />
            <Stack.Screen name="StudioAds" component={AdsScreen} options={{ title: "Ads" }} />
            <Stack.Screen name="StudioCreateCampaign" component={CreateCampaignScreen} options={{ title: "New campaign" }} />
            <Stack.Screen name="StudioCampaignStats" component={CampaignStatsScreen} options={{ title: "Campaign stats" }} />
            <Stack.Screen name="CreatePost" component={CreatePostScreen} options={{ title: "New post" }} />
            <Stack.Screen name="Record" component={RecordScreen} options={{ headerShown: false }} />
            <Stack.Screen name="CreateDetails" component={DetailsScreen} options={{ title: "Details" }} />
          </>
        ) : (
          <>
            <Stack.Screen name="Login" component={LoginScreen} options={{ headerShown: false }} />
            <Stack.Screen name="Signup" component={SignupScreen} options={{ title: "Create account" }} />
          </>
        )}
      </Stack.Navigator>
      </PodsRealtimeProvider>
    </NavigationContainer>
  );
}

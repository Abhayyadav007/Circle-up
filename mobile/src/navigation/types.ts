import type { NavigatorScreenParams } from "@react-navigation/native";
import type { NativeStackScreenProps } from "@react-navigation/native-stack";

/** Bottom tabs shown once the user is authenticated. */
export type MainTabParamList = {
  Home: undefined;
  Videos: undefined;
  Create: undefined;
  Pods: undefined;
  Account: undefined;
};

/** The app-wide stack. */
export type RootStackParamList = {
  // Auth flow
  Login: undefined;
  Signup: undefined;
  // Main app
  Tabs: NavigatorScreenParams<MainTabParamList>;
  PostDetail: { postId: string };
  UserProfile: { username: string };
  // Studio (Account tab)
  StudioDashboard: undefined;
  StudioContent: undefined;
  StudioAnalytics: undefined;
  StudioComments: undefined;
  StudioCustomization: undefined;
  StudioSettings: undefined;
  StudioPlaceholder: { title: string; project: string };
  // Create flow
  CreatePost: undefined;
  Record: { kind: "reel" | "video" };
  CreateDetails: {
    kind: "reel" | "video";
    uri: string;
    contentType: "video/mp4" | "video/quicktime";
    /** null when the source could not report it; Details looks it up. */
    sizeBytes: number | null;
    durationMs: number | null;
  };
  // Pods
  PodCreate: undefined;
  PodJoin: undefined;
  Pod: { podId: string };
  PodChat: { podId: string; channelId: string; channelName: string };
  PodMembers: { podId: string };
  PodSettings: { podId: string };

  // Wallet (TEST MODE)
  Wallet: undefined;
  TopUp: { method?: "upi" | "evm" | "solana" } | undefined;
  LinkedWallets: undefined;
  Transactions: undefined;
  StudioEarnings: undefined;
  Watch: { videoId: string };
  LiveWatch: { streamId: string };
  GoLive: undefined;
  Reels: { startId?: string };
  // Stores
  Store: { storeId: string };
  StudioStores: undefined;
  StudioStore: { storeId: string };
  StudioProduct: { storeId: string; productId?: string };
  StudioAds: undefined;
  StudioCreateCampaign: undefined;
  StudioCampaignStats: { campaignId: string };
  StudioTagProducts: { target: "videos" | "posts"; id: string; title: string };
};

export type RootStackScreenProps<T extends keyof RootStackParamList> = NativeStackScreenProps<
  RootStackParamList,
  T
>;

declare global {
  // eslint-disable-next-line @typescript-eslint/no-namespace
  namespace ReactNavigation {
    interface RootParamList extends RootStackParamList {}
  }
}

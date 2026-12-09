import { NavigationContext } from "@react-navigation/native";
import * as ImagePicker from "expo-image-picker";
import { useContext, useEffect, useState } from "react";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Switch, View } from "react-native";

import { useQuery } from "@tanstack/react-query";

import { Button, Input, RemoteImage, Screen, Text } from "@/components/ui";
import type { RootStackScreenProps } from "@/navigation/types";
import { colors, radius, spacing } from "@/theme";

import { storesApi } from "../api/storesApi";
import { uploadStoreImage } from "../api/imageUpload";
import { useStoreMutations } from "../hooks/useStores";
import { PRODUCT_IMAGES_MAX, minorToMajor, validateProductForm } from "../lib/rules";

type Img = { key: string; uri: string | null };

const messageOf = (e: unknown) =>
  e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : "Something went wrong.";

/** Create or edit a product (route param `productId` = edit). */
export function StudioProductScreen({ route }: RootStackScreenProps<"StudioProduct">) {
  const { storeId, productId } = route.params;
  const nav = useContext(NavigationContext);
  const { createProduct, updateProduct } = useStoreMutations();
  const existing = useQuery({
    queryKey: ["stores", "product", productId],
    queryFn: () => storesApi.getProduct(productId as string),
    enabled: !!productId,
  });

  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [price, setPrice] = useState("");
  const [currency, setCurrency] = useState("INR");
  const [url, setUrl] = useState("");
  const [stock, setStock] = useState("");
  const [active, setActive] = useState(true);
  const [images, setImages] = useState<Img[]>([]);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [serverError, setServerError] = useState<string | null>(null);
  const [uploading, setUploading] = useState(false);

  useEffect(() => {
    const p = existing.data;
    if (!p) return;
    setTitle(p.title);
    setDescription(p.description);
    setPrice(minorToMajor(p.price_minor));
    setCurrency(p.currency);
    setUrl(p.external_url);
    setStock(p.stock == null ? "" : String(p.stock));
    setActive(p.active);
    setImages(p.images.map((i) => ({ key: i.key, uri: i.image_variants?.thumb_url ?? i.image_url })));
  }, [existing.data]);

  async function addImage() {
    setServerError(null);
    if (images.length >= PRODUCT_IMAGES_MAX) return setErrors((e) => ({ ...e, images: `You can add up to ${PRODUCT_IMAGES_MAX} images.` }));
    const res = await ImagePicker.launchImageLibraryAsync({ mediaTypes: ImagePicker.MediaTypeOptions.Images, quality: 0.85 });
    const asset = !res.canceled ? res.assets?.[0] : undefined;
    if (!asset) return;
    setUploading(true);
    try {
      const key = await uploadStoreImage(asset.uri, asset.mimeType ?? "image/jpeg");
      setImages((cur) => [...cur, { key, uri: asset.uri }]);
    } catch (e) {
      setServerError(`Couldn't upload the image: ${messageOf(e)}`);
    } finally {
      setUploading(false);
    }
  }

  function save() {
    setServerError(null);
    const v = validateProductForm({ title, description, price, currency, externalUrl: url, stock, imageCount: images.length });
    if (!v.ok) return setErrors(v.errors);
    setErrors({});
    const done = { onSuccess: () => nav?.goBack(), onError: (e: unknown) => setServerError(messageOf(e)) };
    const input = { ...v.value, image_keys: images.map((i) => i.key), active };
    if (productId) updateProduct.mutate({ id: productId, input }, done);
    else {
      // Creating: an empty stock is simply omitted (untracked).
      const { stock: s, ...rest } = input;
      createProduct.mutate({ storeId, input: s == null ? { ...rest, stock: undefined } : { ...rest, stock: s } }, done);
    }
  }

  if (productId && existing.isLoading) {
    return (
      <Screen>
        <ActivityIndicator color={colors.primary} />
      </Screen>
    );
  }

  return (
    <Screen padded={false}>
      <ScrollView contentContainerStyle={styles.form}>
        <Input label="Title" accessibilityLabel="Title" value={title} onChangeText={setTitle} error={errors.title} />
        <Input label="Description" accessibilityLabel="Description" multiline value={description} onChangeText={setDescription} />
        <Input label="Price" accessibilityLabel="Price" keyboardType="decimal-pad" value={price} onChangeText={setPrice} error={errors.price} />
        <Input label="Currency" accessibilityLabel="Currency" autoCapitalize="characters" maxLength={3} value={currency} onChangeText={setCurrency} error={errors.currency} />
        <Input label="Shop link" accessibilityLabel="Product URL" autoCapitalize="none" keyboardType="url" value={url} onChangeText={setUrl} error={errors.externalUrl} />
        <Input label="Stock (empty = untracked)" accessibilityLabel="Stock" keyboardType="number-pad" value={stock} onChangeText={setStock} error={errors.stock} />
        <View style={styles.switchRow}>
          <Text>Visible to viewers</Text>
          <Switch accessibilityLabel="Active" value={active} onValueChange={setActive} />
        </View>

        <Text variant="bodyStrong">Images</Text>
        <ScrollView horizontal contentContainerStyle={styles.images}>
          {images.map((img, i) => (
            <View key={img.key}>
              <RemoteImage uri={img.uri} style={styles.image} />
              <Pressable accessibilityRole="button" accessibilityLabel={`Remove image ${i + 1}`} onPress={() => setImages((c) => c.filter((x) => x.key !== img.key))}>
                <Text variant="caption" color="danger">
                  Remove
                </Text>
              </Pressable>
            </View>
          ))}
        </ScrollView>
        {errors.images ? (
          <Text variant="caption" color="danger">
            {errors.images}
          </Text>
        ) : null}
        <Button label="Add image" accessibilityLabel="Add image" variant="outline" loading={uploading} onPress={addImage} />

        {serverError ? (
          <Text variant="caption" color="danger">
            {serverError}
          </Text>
        ) : null}
        <Button
          label="Save"
          accessibilityLabel="Save product"
          loading={createProduct.isPending || updateProduct.isPending}
          onPress={save}
        />
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  form: { padding: spacing.lg, gap: spacing.md },
  switchRow: { flexDirection: "row", alignItems: "center", justifyContent: "space-between" },
  images: { gap: spacing.sm },
  image: { width: 96, height: 96, borderRadius: radius.md },
});

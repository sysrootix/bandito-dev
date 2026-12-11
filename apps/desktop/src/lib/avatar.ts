const imageTypes = ["image/png", "image/jpeg", "image/webp", "image/gif"];
export const avatarAccept = imageTypes.join(",");

export function avatarSource(value?: string | null) {
  return value && /^data:image\/(jpeg|png);base64,/i.test(value) ? value : null;
}

export async function readAvatarFile(file: File): Promise<string> {
  if (!imageTypes.includes(file.type))
    throw new Error("Выберите изображение PNG, JPEG, WebP или GIF.");
  let image: ImageBitmap;
  try {
    image = await createImageBitmap(file);
  } catch {
    throw new Error("Не удалось открыть изображение. Выберите другой файл.");
  }
  try {
    return encodeAvatar(image, image.width, image.height);
  } finally {
    image.close();
  }
}

export async function cropAvatar(source: string): Promise<string> {
  const image = new Image();
  image.src = source;
  await image.decode();
  return encodeAvatar(image, image.naturalWidth, image.naturalHeight);
}

function encodeAvatar(image: CanvasImageSource, width: number, height: number) {
  const side = Math.min(width, height);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 256;
  const ctx = canvas.getContext("2d");
  if (!ctx || !side) throw new Error("Не удалось обработать изображение.");
  ctx.fillStyle = "#242426";
  ctx.fillRect(0, 0, 256, 256);
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(
    image,
    (width - side) / 2,
    (height - side) / 2,
    side,
    side,
    0,
    0,
    256,
    256,
  );
  // Bound the entire serialized data URL, including the base64 overhead.
  for (const quality of [0.86, 0.76, 0.64, 0.48, 0.32]) {
    const url = canvas.toDataURL("image/jpeg", quality);
    if (avatarSource(url) && url.length < 35_000) return url;
  }
  const png = canvas.toDataURL("image/png");
  if (avatarSource(png) && png.length < 35_000) return png;
  throw new Error("Фото не удалось сжать. Выберите другое изображение.");
}

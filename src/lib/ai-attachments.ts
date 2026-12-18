import type { AiAttachment } from "@/types/ai";

export const MAX_AI_ATTACHMENTS = 4;
export const MAX_AI_ATTACHMENT_BYTES = 4 * 1024 * 1024;
export const AI_IMAGE_MEDIA_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"] as const;

export interface AiPendingImage extends AiAttachment {
  id: string;
  dataUrl: string;
  size: number;
  mediaType: string;
  dataBase64: string;
  name: string;
}

export type ImageValidationError = "unsupported" | "too_large" | "limit";
export type ImageValidationResult = ImageValidationError | "ok";

export function normalizeImageMediaType(type: string): string | null {
  const normalized = type.trim().toLowerCase();
  if (normalized === "image/jpg") return "image/jpeg";
  return (AI_IMAGE_MEDIA_TYPES as readonly string[]).includes(normalized) ? normalized : null;
}

export function validateImageCandidate(
  candidate: { type: string; size: number },
  existingCount: number,
): ImageValidationResult {
  if (!normalizeImageMediaType(candidate.type) || candidate.size <= 0) return "unsupported";
  if (candidate.size > MAX_AI_ATTACHMENT_BYTES) return "too_large";
  if (existingCount >= MAX_AI_ATTACHMENTS) return "limit";
  return "ok";
}

export function attachmentDataUrl(
  attachment: Pick<AiAttachment, "mediaType" | "dataBase64">,
): string {
  return `data:${attachment.mediaType};base64,${attachment.dataBase64}`;
}

export function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  let binary = "";
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunkSize));
  }
  return btoa(binary);
}

export async function createPendingImage(file: File, id: string): Promise<AiPendingImage> {
  const mediaType = normalizeImageMediaType(file.type);
  if (!mediaType) throw new Error("unsupported image type");
  const dataBase64 = arrayBufferToBase64(await file.arrayBuffer());
  const name = (file.name || "clipboard-image").slice(0, 80);
  return {
    id,
    name,
    mediaType,
    dataBase64,
    dataUrl: attachmentDataUrl({ mediaType, dataBase64 }),
    size: file.size,
  };
}

export function toAiAttachment(image: AiPendingImage): AiAttachment {
  return { name: image.name, mediaType: image.mediaType, dataBase64: image.dataBase64 };
}

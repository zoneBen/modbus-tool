import { describe, expect, it } from "vitest";
import {
  MAX_AI_ATTACHMENT_BYTES,
  MAX_AI_ATTACHMENTS,
  arrayBufferToBase64,
  attachmentDataUrl,
  normalizeImageMediaType,
  toAiAttachment,
  validateImageCandidate,
} from "./ai-attachments";

describe("ai attachments", () => {
  it("normalizes supported image media types", () => {
    expect(normalizeImageMediaType("image/jpg")).toBe("image/jpeg");
    expect(normalizeImageMediaType(" IMAGE/PNG ")).toBe("image/png");
    expect(normalizeImageMediaType("image/svg+xml")).toBeNull();
    expect(normalizeImageMediaType("text/plain")).toBeNull();
  });

  it("validates image type, size and count limits", () => {
    expect(validateImageCandidate({ type: "image/png", size: 1024 }, 0)).toBe("ok");
    expect(validateImageCandidate({ type: "text/plain", size: 1024 }, 0)).toBe("unsupported");
    expect(validateImageCandidate({ type: "image/png", size: 0 }, 0)).toBe("unsupported");
    expect(
      validateImageCandidate({ type: "image/png", size: MAX_AI_ATTACHMENT_BYTES + 1 }, 0),
    ).toBe("too_large");
    expect(validateImageCandidate({ type: "image/png", size: 1024 }, MAX_AI_ATTACHMENTS)).toBe(
      "limit",
    );
  });

  it("encodes bytes and builds data urls", () => {
    const bytes = new Uint8Array([137, 80, 78, 71]).buffer;
    const base64 = arrayBufferToBase64(bytes);
    expect(base64).toBe("iVBORw==");
    expect(attachmentDataUrl({ mediaType: "image/png", dataBase64: base64 })).toBe(
      "data:image/png;base64,iVBORw==",
    );
  });

  it("strips preview fields when converting to request attachments", () => {
    expect(
      toAiAttachment({
        id: "img-1",
        name: "shot.png",
        mediaType: "image/png",
        dataBase64: "abc",
        dataUrl: "data:image/png;base64,abc",
        size: 3,
      }),
    ).toEqual({ name: "shot.png", mediaType: "image/png", dataBase64: "abc" });
  });
});

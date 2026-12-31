import { afterEach, describe, expect, it, vi } from "vitest";
import {
  bytesToHex,
  decodeBytesRaw,
  decodeBytesToText,
  decodeHexToText,
  detectTextEncoding,
  encodeTextBytes,
  hexToBytes,
  isTextEncoding,
} from "./text-encoding";

const { toolTextConvert } = vi.hoisted(() => ({ toolTextConvert: vi.fn() }));

vi.mock("@/lib/ipc", () => ({
  ipc: {
    toolTextConvert: (input: unknown) => toolTextConvert(input),
  },
}));

afterEach(() => {
  toolTextConvert.mockReset();
});

describe("text encoding helpers", () => {
  it("validates supported encoding values", () => {
    expect(isTextEncoding("gbk")).toBe(true);
    expect(isTextEncoding("utf-8")).toBe(true);
    expect(isTextEncoding("klingon")).toBe(false);
    expect(isTextEncoding(null)).toBe(false);
  });

  it("decodes GBK bytes to Chinese text", () => {
    expect(decodeBytesToText([0xd6, 0xd0, 0xce, 0xc4], "gbk")).toBe("中文");
  });

  it("decodes UTF-8 bytes and replaces control characters", () => {
    const bytes = Array.from(new TextEncoder().encode("温度\r\nOK\t\x00"));
    expect(decodeBytesToText(bytes, "utf-8")).toBe("温度\nOK  ·");
  });

  it("replaces invalid bytes with a visible marker", () => {
    expect(decodeBytesToText([0x41, 0xff, 0x42], "utf-8")).toBe("A·B");
  });

  it("converts between hex strings and bytes", () => {
    expect(hexToBytes("D6 D0 CE C4")).toEqual([0xd6, 0xd0, 0xce, 0xc4]);
    expect(bytesToHex([0x01, 0xab, 0xff])).toBe("01 AB FF");
    expect(decodeHexToText("D6D0CEC4", "gbk")).toBe("中文");
  });

  it("decodes raw bytes without sanitizing control characters", () => {
    const bytes = Array.from(new TextEncoder().encode("a\r\n\tb"));
    expect(decodeBytesRaw(bytes, "utf-8")).toBe("a\r\n\tb");
    expect(decodeBytesRaw([0xd6, 0xd0, 0xce, 0xc4], "gbk")).toBe("中文");
  });

  it("detects UTF-8, BOM UTF-16 and GB18030 bytes", () => {
    expect(detectTextEncoding(new TextEncoder().encode("hello 中文"))).toBe("utf-8");
    expect(detectTextEncoding(new Uint8Array([0xef, 0xbb, 0xbf, 0x61]))).toBe("utf-8");
    expect(detectTextEncoding(new Uint8Array([0xff, 0xfe, 0x61, 0x00]))).toBe("utf-16le");
    expect(detectTextEncoding(new Uint8Array([0xfe, 0xff, 0x00, 0x61]))).toBe("utf-16be");
    expect(detectTextEncoding(new Uint8Array([0xd6, 0xd0, 0xce, 0xc4]))).toBe("gb18030");
  });

  it("encodes UTF-8 locally without IPC", async () => {
    const bytes = await encodeTextBytes("温度", "utf-8");
    expect(Array.from(bytes)).toEqual(Array.from(new TextEncoder().encode("温度")));
    expect(toolTextConvert).not.toHaveBeenCalled();
  });

  it("encodes non-UTF-8 text through the backend codec", async () => {
    toolTextConvert.mockResolvedValue({
      text: "中文",
      hex: "D6D0CEC4",
      bytes: 4,
      encoding: "gbk",
      lossy: false,
    });
    const bytes = await encodeTextBytes("中文", "gbk");
    expect(toolTextConvert).toHaveBeenCalledWith({
      text: "中文",
      inputMode: "text",
      fromEncoding: "utf-8",
      toEncoding: "gbk",
    });
    expect(Array.from(bytes)).toEqual([0xd6, 0xd0, 0xce, 0xc4]);
  });
});

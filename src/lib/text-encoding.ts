import { i18n } from "@/i18n";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";

export type TextEncoding =
  "utf-8" | "gbk" | "gb18030" | "big5" | "shift_jis" | "utf-16le" | "utf-16be" | "iso-8859-1";

export interface TextEncodingOption {
  value: TextEncoding;
  label: string;
}

export const TEXT_ENCODINGS: readonly TextEncodingOption[] = [
  { value: "utf-8", label: "UTF-8" },
  { value: "gbk", label: "GBK" },
  { value: "gb18030", label: "GB18030" },
  { value: "big5", label: "Big5" },
  { value: "shift_jis", label: "Shift_JIS" },
  { value: "utf-16le", label: "UTF-16 LE" },
  { value: "utf-16be", label: "UTF-16 BE" },
  { value: "iso-8859-1", label: "ISO-8859-1" },
];

const TEXT_ENCODING_VALUES = new Set<string>(TEXT_ENCODINGS.map((option) => option.value));

export function isTextEncoding(value: unknown): value is TextEncoding {
  return typeof value === "string" && TEXT_ENCODING_VALUES.has(value);
}

/**
 * Decodes raw bytes with the selected text encoding and makes control characters
 * visible in the same way as the raw log views.
 */
export function decodeBytesToText(bytes: readonly number[], encoding: TextEncoding): string {
  const buffer = Uint8Array.from(bytes);
  let text: string;
  try {
    text = new TextDecoder(encoding).decode(buffer);
  } catch {
    text = new TextDecoder("utf-8").decode(buffer);
  }
  return sanitizeDecodedText(text);
}

export function decodeHexToText(hex: string, encoding: TextEncoding): string {
  return decodeBytesToText(hexToBytes(hex), encoding);
}

export function hexToBytes(hex: string): number[] {
  const cleaned = hex.replace(/[^0-9a-fA-F]/g, "");
  const bytes: number[] = [];
  for (let index = 0; index + 1 < cleaned.length; index += 2) {
    bytes.push(Number.parseInt(cleaned.slice(index, index + 2), 16));
  }
  return bytes;
}

export function bytesToHex(bytes: Iterable<number>): string {
  return Array.from(bytes, (byte) =>
    (byte & 0xff).toString(16).padStart(2, "0").toUpperCase(),
  ).join(" ");
}

/**
 * Encodes text using the selected encoding. UTF-8 is encoded locally; other
 * encodings use the backend text codec (encoding_rs) over IPC.
 */
export async function encodeTextBytes(text: string, encoding: TextEncoding): Promise<Uint8Array> {
  if (encoding === "utf-8") return new TextEncoder().encode(text);
  try {
    const result = await ipc.toolTextConvert({
      text,
      inputMode: "text",
      fromEncoding: "utf-8",
      toEncoding: encoding,
    });
    return Uint8Array.from(hexToBytes(result.hex));
  } catch (cause: unknown) {
    throw new Error(
      toolErrorText((key) => i18n.global.t(key), cause),
      { cause },
    );
  }
}

function sanitizeDecodedText(text: string): string {
  let output = "";
  for (const character of text) {
    const code = character.codePointAt(0) ?? 0;
    if (character === "\n") output += "\n";
    else if (character === "\r") continue;
    else if (character === "\t") output += "  ";
    else if (code < 0x20 || (code >= 0x7f && code <= 0x9f) || code === 0xfffd) output += "·";
    else output += character;
  }
  return output;
}

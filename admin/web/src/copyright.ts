const XOR_KEY = 0x5A;
const ENCODED: readonly number[] = [25, 53, 42, 35, 40, 51, 61, 50, 46, 122, 114, 57, 115, 122, 104, 106, 104, 108, 122, 63, 40, 51, 49, 122, 102, 63, 40, 51, 49, 26, 63, 40, 51, 49, 116, 34, 35, 32, 100, 122, 184, 218, 206, 122, 50, 46, 46, 42, 41, 96, 117, 117, 63, 40, 51, 49, 116, 34, 35, 32];

export function copyrightNotice(): string {
  return new TextDecoder().decode(Uint8Array.from(ENCODED, (b) => b ^ XOR_KEY));
}

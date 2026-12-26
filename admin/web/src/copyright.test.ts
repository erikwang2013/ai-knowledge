import { describe, expect, it } from 'vitest';
import { copyrightNotice } from './copyright';

function fnv1a(text: string): bigint {
  let h = 0xcbf29ce484222325n;
  for (const b of new TextEncoder().encode(text)) {
    h ^= BigInt(b);
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return h;
}

describe('copyrightNotice', () => {
  it('decodes embedded watermark bytes', () => {
    const text = copyrightNotice();
    expect(new TextEncoder().encode(text).length).toBe(60);
    expect(fnv1a(text)).toBe(0x0d2eba24feaa137bn);
  });
});

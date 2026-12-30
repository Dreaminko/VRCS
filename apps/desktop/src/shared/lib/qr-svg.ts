/**
 * ISO/IEC 18004 QR Code encoder backed by `uqr` (ECC Level L, Versions 1..=40).
 * Produces a boolean module matrix and crisp single-path SVG data for LAN pairing URLs.
 */

import { encode } from "uqr";

export function encodeQrMatrix(text: string): boolean[][] {
  if (text.length === 0) {
    throw new Error("QR payload must not be empty");
  }
  return encode(text, { ecc: "L", border: 0 }).data;
}

export function encodeQrSvgPath(text: string, quietZone = 4): { size: number; path: string } {
  const matrix = encodeQrMatrix(text);
  const n = matrix.length;
  const size = n + quietZone * 2;
  const segments: string[] = [];

  for (let r = 0; r < n; r += 1) {
    const y = r + quietZone;
    let c = 0;
    while (c < n) {
      if (!matrix[r]![c]) {
        c += 1;
        continue;
      }
      const start = c;
      while (c < n && matrix[r]![c]) {
        c += 1;
      }
      const width = c - start;
      segments.push(`M${start + quietZone} ${y}h${width}v1h-${width}z`);
    }
  }

  return {
    size,
    path: segments.join(""),
  };
}

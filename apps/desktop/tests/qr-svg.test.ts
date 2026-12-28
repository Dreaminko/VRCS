import assert from "node:assert/strict";
import test from "node:test";

import { encodeQrMatrix, encodeQrSvgPath } from "../src/shared/lib/qr-svg.ts";

function assertFinderPattern(matrix: boolean[][], top: number, left: number) {
  for (let dr = 0; dr < 7; dr += 1) {
    for (let dc = 0; dc < 7; dc += 1) {
      const dist = Math.max(Math.abs(dr - 3), Math.abs(dc - 3));
      const expected = dist !== 2;
      assert.equal(
        matrix[top + dr]?.[left + dc],
        expected,
        `finder mismatch at (${top + dr}, ${left + dc})`,
      );
    }
  }
}

test("encodeQrMatrix builds valid ISO/IEC 18004 structure across single-block and multi-block versions", () => {
  // Version 1 (21x21)
  const v1 = encodeQrMatrix("http://10.0.0.2");
  assert.equal(v1.length, 21);
  assert.equal(v1[0]?.length, 21);
  assertFinderPattern(v1, 0, 0);
  assertFinderPattern(v1, 0, 21 - 7);
  assertFinderPattern(v1, 21 - 7, 0);
  assert.equal(v1[13]?.[8], true, "v1 fixed dark module at (4*1+9, 8)");

  // Version 4 (33x33): typical LAN pairing URL with 32-hex-char QR token
  const url = "http://192.168.1.42:8770/#key=0123456789abcdef0123456789abcdef";
  const v4 = encodeQrMatrix(url);
  assert.equal(v4.length, 33);
  assertFinderPattern(v4, 0, 0);
  assertFinderPattern(v4, 0, 33 - 7);
  assertFinderPattern(v4, 33 - 7, 0);
  for (let i = 8; i < 33 - 8; i += 1) {
    if (i >= 24 && i <= 28) continue;
    assert.equal(v4[6]?.[i], i % 2 === 0, `horizontal timing at col ${i}`);
    assert.equal(v4[i]?.[6], i % 2 === 0, `vertical timing at row ${i}`);
  }
  assert.equal(v4[25]?.[8], true, "v4 fixed dark module at (4*4+9, 8)");

  // Version 6 (41x41): exercises 2-block Reed-Solomon interleaving
  const longUrl = `http://192.168.100.200:8770/#key=${"a".repeat(90)}`;
  const v6 = encodeQrMatrix(longUrl);
  assert.equal(v6.length, 41);
  assertFinderPattern(v6, 0, 0);
  assert.equal(v6[33]?.[8], true, "v6 fixed dark module at (4*6+9, 8)");
});

test("encodeQrSvgPath wraps matrix in quiet zone and emits horizontal run-length SVG path segments", () => {
  const { size, path } = encodeQrSvgPath("http://192.168.1.10:8770/", 4);
  assert.equal(size, 25 + 8); // 25 bytes -> Version 2 (25x25) + 4*2 quiet zone = 33
  assert.match(path, /^(M\d+ \d+h\d+v1h-\d+z)+$/);
  // Top-left finder top bar starts at (4, 4) with width 7
  assert.ok(path.startsWith("M4 4h7v1h-7z"));
});

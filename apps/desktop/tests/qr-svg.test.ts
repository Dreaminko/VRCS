import assert from "node:assert/strict";
import test from "node:test";
import jsQR from "jsqr";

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

function decodeRgbaGrid(grid: boolean[][], scale = 4): string {
  const size = grid.length;
  const pixelSize = size * scale;
  const rgba = new Uint8ClampedArray(pixelSize * pixelSize * 4);
  rgba.fill(255);

  for (let r = 0; r < size; r += 1) {
    for (let c = 0; c < size; c += 1) {
      if (!grid[r]![c]) continue;
      for (let dy = 0; dy < scale; dy += 1) {
        for (let dx = 0; dx < scale; dx += 1) {
          const offset = ((r * scale + dy) * pixelSize + (c * scale + dx)) * 4;
          rgba[offset] = 0;
          rgba[offset + 1] = 0;
          rgba[offset + 2] = 0;
          rgba[offset + 3] = 255;
        }
      }
    }
  }

  const decoded = jsQR(rgba, pixelSize, pixelSize);
  assert.ok(decoded, "expected QR code to decode cleanly");
  return decoded.data;
}

function decodeQrMatrix(matrix: boolean[][], quietZone = 4): string {
  const n = matrix.length;
  const size = n + quietZone * 2;
  const padded: boolean[][] = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  for (let r = 0; r < n; r += 1) {
    for (let c = 0; c < n; c += 1) {
      padded[r + quietZone]![c + quietZone] = matrix[r]![c]!;
    }
  }
  return decodeRgbaGrid(padded);
}

function decodeQrSvg(size: number, path: string, quietZone: number): string {
  const grid: boolean[][] = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const segmentPattern = /M(\d+) (\d+)h(\d+)v1h-(\d+)z/g;
  let matchedLength = 0;

  for (const match of path.matchAll(segmentPattern)) {
    matchedLength += match[0].length;
    const x = Number(match[1]);
    const y = Number(match[2]);
    const width = Number(match[3]);
    const backWidth = Number(match[4]);
    assert.equal(width, backWidth, "horizontal run width must match closing segment");
    assert.ok(x >= quietZone && x + width <= size - quietZone, `x range [${x}, ${x + width}] outside quiet zone`);
    assert.ok(y >= quietZone && y < size - quietZone, `y=${y} outside quiet zone`);
    for (let dx = 0; dx < width; dx += 1) {
      grid[y]![x + dx] = true;
    }
  }

  assert.equal(matchedLength, path.length, "SVG path must consist solely of horizontal run-length segments");
  return decodeRgbaGrid(grid);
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

test("encodeQrMatrix and encodeQrSvgPath round-trip decode for IPv4, IPv6, UTF-8, and >230-byte payloads", () => {
  const payloads = [
    "http://192.168.1.10:8770/",
    "http://192.168.1.42:8770/#key=0123456789abcdef0123456789abcdef",
    "http://[fe80::1ff:fe23:4567:890a]:8770/#key=0123456789abcdef0123456789abcdef",
    "http://[2001:db8:85a3::8a2e:370:7334]:8770/",
    `http://lan-display.local:8770/room/${"x".repeat(220)}#key=0123456789abcdef0123456789abcdef`,
    "http://192.168.1.42:8770/?room=日本語テスト#key=0123456789abcdef0123456789abcdef",
  ];

  for (const payload of payloads) {
    const matrix = encodeQrMatrix(payload);
    assert.equal(matrix.length, matrix[0]?.length, "matrix must be square");
    assert.equal(decodeQrMatrix(matrix), payload);

    const { size, path } = encodeQrSvgPath(payload, 4);
    assert.equal(size, matrix.length + 8);
    assert.equal(decodeQrSvg(size, path, 4), payload);
  }
});

test("encodeQrMatrix supports payloads exceeding the legacy 230-byte Version 9 limit", () => {
  const payload = `http://example.internal:8770/session/${"z".repeat(240)}`;
  assert.ok(new TextEncoder().encode(payload).length > 230);

  const matrix = encodeQrMatrix(payload);
  // Version 9 is 53x53; Version 10+ is >= 57x57
  assert.ok(matrix.length >= 57, `expected Version 10+ (>=57), got ${matrix.length}`);
  assert.equal(decodeQrMatrix(matrix), payload);
});

test("encodeQrMatrix and encodeQrSvgPath throw on empty or oversized payloads", () => {
  assert.throws(() => encodeQrMatrix(""), /empty/i);
  assert.throws(() => encodeQrSvgPath(""), /empty/i);

  // Version 40 Level L byte capacity is 2953 bytes
  const oversized = "a".repeat(3000);
  assert.throws(() => encodeQrMatrix(oversized));
  assert.throws(() => encodeQrSvgPath(oversized));
});

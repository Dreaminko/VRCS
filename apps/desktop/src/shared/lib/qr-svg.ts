/**
 * Zero-dependency ISO/IEC 18004 QR Code encoder (Byte mode, ECC Level L, Versions 1..=9).
 * Produces a boolean module matrix and crisp single-path SVG data for LAN pairing URLs.
 */

interface VersionSpec {
  version: number;
  totalCodewords: number;
  ecPerBlock: number;
  numBlocks: number;
  alignment: readonly number[];
}

const VERSION_SPECS: readonly VersionSpec[] = [
  { version: 1, totalCodewords: 26, ecPerBlock: 7, numBlocks: 1, alignment: [] },
  { version: 2, totalCodewords: 44, ecPerBlock: 10, numBlocks: 1, alignment: [6, 18] },
  { version: 3, totalCodewords: 70, ecPerBlock: 15, numBlocks: 1, alignment: [6, 22] },
  { version: 4, totalCodewords: 100, ecPerBlock: 20, numBlocks: 1, alignment: [6, 26] },
  { version: 5, totalCodewords: 134, ecPerBlock: 26, numBlocks: 1, alignment: [6, 30] },
  { version: 6, totalCodewords: 172, ecPerBlock: 18, numBlocks: 2, alignment: [6, 34] },
  { version: 7, totalCodewords: 196, ecPerBlock: 20, numBlocks: 2, alignment: [6, 22, 38] },
  { version: 8, totalCodewords: 242, ecPerBlock: 24, numBlocks: 2, alignment: [6, 24, 42] },
  { version: 9, totalCodewords: 292, ecPerBlock: 30, numBlocks: 2, alignment: [6, 26, 46] },
];

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);

(() => {
  let x = 1;
  for (let i = 0; i < 255; i += 1) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i += 1) {
    GF_EXP[i] = GF_EXP[i - 255]!;
  }
})();

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a]! + GF_LOG[b]!]!;
}

function rsGeneratorPoly(degree: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i += 1) {
    const next = new Uint8Array(poly.length + 1);
    const root = GF_EXP[i]!;
    for (let j = 0; j < poly.length; j += 1) {
      next[j]! ^= poly[j]!;
      next[j + 1]! ^= gfMul(poly[j]!, root);
    }
    poly = next;
  }
  return poly;
}

function rsRemainder(data: Uint8Array, degree: number): Uint8Array {
  const gen = rsGeneratorPoly(degree);
  const rem = new Uint8Array(degree);
  for (let i = 0; i < data.length; i += 1) {
    const factor = data[i]! ^ rem[0]!;
    rem.copyWithin(0, 1);
    rem[degree - 1] = 0;
    if (factor !== 0) {
      for (let j = 0; j < degree; j += 1) {
        rem[j]! ^= gfMul(gen[j + 1]!, factor);
      }
    }
  }
  return rem;
}

function encodeDataCodewords(bytes: Uint8Array, spec: VersionSpec): Uint8Array {
  const dataCapacity = spec.totalCodewords - spec.ecPerBlock * spec.numBlocks;
  const bits: number[] = [];
  const pushBits = (val: number, len: number) => {
    for (let i = len - 1; i >= 0; i -= 1) {
      bits.push((val >>> i) & 1);
    }
  };

  // Byte mode indicator (0100) + 8-bit character count (Versions 1..=9)
  pushBits(0b0100, 4);
  pushBits(bytes.length, 8);
  for (let i = 0; i < bytes.length; i += 1) {
    pushBits(bytes[i]!, 8);
  }

  const maxBits = dataCapacity * 8;
  const terminator = Math.min(4, maxBits - bits.length);
  pushBits(0, terminator);
  while (bits.length % 8 !== 0) {
    bits.push(0);
  }

  const out = new Uint8Array(dataCapacity);
  const byteLen = bits.length >>> 3;
  for (let i = 0; i < byteLen; i += 1) {
    let b = 0;
    for (let j = 0; j < 8; j += 1) {
      b = (b << 1) | bits[i * 8 + j]!;
    }
    out[i] = b;
  }

  let padToggle = true;
  for (let i = byteLen; i < dataCapacity; i += 1) {
    out[i] = padToggle ? 0xec : 0x11;
    padToggle = !padToggle;
  }
  return out;
}

function interleaveWithEcc(data: Uint8Array, spec: VersionSpec): Uint8Array {
  const blockDataLen = data.length / spec.numBlocks;
  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];

  for (let b = 0; b < spec.numBlocks; b += 1) {
    const slice = data.subarray(b * blockDataLen, (b + 1) * blockDataLen);
    dataBlocks.push(slice);
    ecBlocks.push(rsRemainder(slice, spec.ecPerBlock));
  }

  const finalCodewords = new Uint8Array(spec.totalCodewords);
  let offset = 0;
  for (let i = 0; i < blockDataLen; i += 1) {
    for (let b = 0; b < spec.numBlocks; b += 1) {
      finalCodewords[offset] = dataBlocks[b]![i]!;
      offset += 1;
    }
  }
  for (let i = 0; i < spec.ecPerBlock; i += 1) {
    for (let b = 0; b < spec.numBlocks; b += 1) {
      finalCodewords[offset] = ecBlocks[b]![i]!;
      offset += 1;
    }
  }
  return finalCodewords;
}

function formatBitsLevelL(mask: number): number {
  // ECC Level L indicator = 01
  const data = (0b01 << 3) | mask;
  let rem = data << 10;
  for (let i = 14; i >= 10; i -= 1) {
    if ((rem >>> i) & 1) {
      rem ^= 0x537 << (i - 10);
    }
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function versionInfoBits(version: number): number {
  let rem = version << 12;
  for (let i = 17; i >= 12; i -= 1) {
    if ((rem >>> i) & 1) {
      rem ^= 0x1f25 << (i - 12);
    }
  }
  return (version << 12) | rem;
}

function maskCondition(mask: number, r: number, c: number): boolean {
  switch (mask) {
    case 0: return (r + c) % 2 === 0;
    case 1: return r % 2 === 0;
    case 2: return c % 3 === 0;
    case 3: return (r + c) % 3 === 0;
    case 4: return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
    case 5: return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6: return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
    default: return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
  }
}

function drawFormatBits(modules: boolean[][], isFunc: boolean[][], mask: number): void {
  const n = modules.length;
  const bits = formatBitsLevelL(mask);
  const bit = (idx: number) => ((bits >>> idx) & 1) === 1;

  // Top-left copy (MSB bit 14 -> LSB bit 0)
  const tlCoords: [number, number][] = [
    [8, 0], [8, 1], [8, 2], [8, 3], [8, 4], [8, 5], [8, 7], [8, 8],
    [7, 8], [5, 8], [4, 8], [3, 8], [2, 8], [1, 8], [0, 8],
  ];
  for (let i = 0; i < 15; i += 1) {
    const [r, c] = tlCoords[i]!;
    modules[r]![c] = bit(14 - i);
    isFunc[r]![c] = true;
  }

  // Split copy (bottom-left vertical MSB 14..8, top-right horizontal 7..0)
  for (let i = 0; i < 7; i += 1) {
    modules[n - 1 - i]![8] = bit(14 - i);
    isFunc[n - 1 - i]![8] = true;
  }
  for (let i = 0; i < 8; i += 1) {
    modules[8]![n - 8 + i] = bit(7 - i);
    isFunc[8]![n - 8 + i] = true;
  }
}

function computePenalty(modules: boolean[][]): number {
  const n = modules.length;
  let penalty = 0;

  const linePenalty = (getCell: (i: number) => boolean) => {
    let runColor = getCell(0);
    let runLen = 1;
    const history = [0, 0, 0, 0, 0, 0, 0];
    const pushRun = (len: number) => {
      history.copyWithin(0, 1);
      history[6] = len;
    };

    // Virtual light border of width n before start
    pushRun(n);
    if (runColor) {
      // keep alignment: history expects alternating runs ending in dark-light-dark-light-dark
    }

    for (let i = 1; i < n; i += 1) {
      const c = getCell(i);
      if (c === runColor) {
        runLen += 1;
      } else {
        if (runLen >= 5) penalty += 3 + (runLen - 5);
        pushRun(runLen);
        runColor = c;
        runLen = 1;
      }
    }
    if (runLen >= 5) penalty += 3 + (runLen - 5);
    pushRun(runLen);
  };

  for (let r = 0; r < n; r += 1) {
    linePenalty((c) => modules[r]![c]!);
  }
  for (let c = 0; c < n; c += 1) {
    linePenalty((r) => modules[r]![c]!);
  }

  for (let r = 0; r < n - 1; r += 1) {
    for (let c = 0; c < n - 1; c += 1) {
      const v = modules[r]![c]!;
      if (v === modules[r]![c + 1] && v === modules[r + 1]![c] && v === modules[r + 1]![c + 1]) {
        penalty += 3;
      }
    }
  }

  let dark = 0;
  for (let r = 0; r < n; r += 1) {
    for (let c = 0; c < n; c += 1) {
      if (modules[r]![c]) dark += 1;
    }
  }
  const total = n * n;
  const k = Math.ceil(Math.abs(dark * 20 - total * 10) / total) - 1;
  if (k > 0) penalty += k * 10;
  return penalty;
}

export function encodeQrMatrix(text: string): boolean[][] {
  const bytes = new TextEncoder().encode(text);
  const spec = VERSION_SPECS.find(
    (s) => bytes.length + 2 <= s.totalCodewords - s.ecPerBlock * s.numBlocks,
  );
  if (!spec) {
    throw new Error(`QR payload exceeds supported length (${bytes.length} bytes)`);
  }

  const n = 17 + spec.version * 4;
  const modules: boolean[][] = Array.from({ length: n }, () => Array<boolean>(n).fill(false));
  const isFunc: boolean[][] = Array.from({ length: n }, () => Array<boolean>(n).fill(false));

  const setFunction = (r: number, c: number, dark: boolean) => {
    if (r >= 0 && r < n && c >= 0 && c < n) {
      modules[r]![c] = dark;
      isFunc[r]![c] = true;
    }
  };

  const drawFinder = (top: number, left: number) => {
    for (let dr = -1; dr <= 7; dr += 1) {
      for (let dc = -1; dc <= 7; dc += 1) {
        const dist = Math.max(Math.abs(dr - 3), Math.abs(dc - 3));
        setFunction(top + dr, left + dc, dist !== 2 && dist !== 4);
      }
    }
  };

  drawFinder(0, 0);
  drawFinder(0, n - 7);
  drawFinder(n - 7, 0);

  // Timing patterns
  for (let i = 8; i < n - 8; i += 1) {
    setFunction(6, i, i % 2 === 0);
    setFunction(i, 6, i % 2 === 0);
  }

  // Alignment patterns
  const coords = spec.alignment;
  for (let i = 0; i < coords.length; i += 1) {
    for (let j = 0; j < coords.length; j += 1) {
      if ((i === 0 && j === 0) || (i === 0 && j === coords.length - 1) || (i === coords.length - 1 && j === 0)) {
        continue;
      }
      const cr = coords[i]!;
      const cc = coords[j]!;
      for (let dr = -2; dr <= 2; dr += 1) {
        for (let dc = -2; dc <= 2; dc += 1) {
          setFunction(cr + dr, cc + dc, Math.max(Math.abs(dr), Math.abs(dc)) !== 1);
        }
      }
    }
  }

  // Fixed dark module + reserve format areas
  setFunction(4 * spec.version + 9, 8, true);
  drawFormatBits(modules, isFunc, 0);

  // Version info for v7+
  if (spec.version >= 7) {
    const vBits = versionInfoBits(spec.version);
    for (let i = 0; i < 18; i += 1) {
      const dark = ((vBits >>> i) & 1) === 1;
      const a = Math.floor(i / 3);
      const b = n - 11 + (i % 3);
      setFunction(a, b, dark);
      setFunction(b, a, dark);
    }
  }

  // Place interleaved data + ECC bits in zigzag order
  const codewords = interleaveWithEcc(encodeDataCodewords(bytes, spec), spec);
  let bitIndex = 0;
  const totalBits = codewords.length * 8;
  let upward = true;

  for (let right = n - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let step = 0; step < n; step += 1) {
      const r = upward ? n - 1 - step : step;
      for (let dx = 0; dx < 2; dx += 1) {
        const c = right - dx;
        if (!isFunc[r]![c]) {
          let dark = false;
          if (bitIndex < totalBits) {
            dark = ((codewords[bitIndex >>> 3]! >>> (7 - (bitIndex & 7))) & 1) === 1;
            bitIndex += 1;
          }
          modules[r]![c] = dark;
        }
      }
    }
    upward = !upward;
  }

  // Choose optimal mask 0..7
  let bestMask = 0;
  let bestPenalty = Number.POSITIVE_INFINITY;
  let bestMatrix = modules;

  for (let mask = 0; mask < 8; mask += 1) {
    const candidate = modules.map((row, r) =>
      row.map((val, c) => (!isFunc[r]![c] && maskCondition(mask, r, c) ? !val : val)),
    );
    drawFormatBits(candidate, isFunc, mask);
    const penalty = computePenalty(candidate);
    if (penalty < bestPenalty) {
      bestPenalty = penalty;
      bestMask = mask;
      bestMatrix = candidate;
    }
  }

  drawFormatBits(bestMatrix, isFunc, bestMask);
  return bestMatrix;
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

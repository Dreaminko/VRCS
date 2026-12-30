import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { computePosition, flip, hide, offset, shift, size } from "@floating-ui/react";

import {
  buildCollisionPadding,
  createPointVirtualElement,
  createRangeVirtualElement,
  createRectVirtualElement,
  parseCssLengthPx,
  readFloatingViewportInsets,
  resolveFloatingSide,
  toFloatingPlacement,
} from "../src/shared/hooks/use-floating-layer.ts";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

function createMockPlatform(viewportWidth: number, viewportHeight: number) {
  return {
    getElementRects: async ({
      reference,
      floating,
    }: {
      reference: { getBoundingClientRect: () => DOMRect };
      floating: { width: number; height: number };
    }) => {
      const refRect = reference.getBoundingClientRect();
      return {
        reference: {
          x: refRect.left,
          y: refRect.top,
          width: refRect.width,
          height: refRect.height,
        },
        floating: {
          x: 0,
          y: 0,
          width: floating.width,
          height: floating.height,
        },
      };
    },
    getClippingRect: async () => ({
      x: 0,
      y: 0,
      width: viewportWidth,
      height: viewportHeight,
    }),
    getDimensions: async (element: { width: number; height: number }) => ({
      width: element.width,
      height: element.height,
    }),
    getDocumentElement: () => ({}),
    getOffsetParent: async () => null,
    getScale: async () => ({ x: 1, y: 1 }),
    convertOffsetParentRelativeRectToViewportRelativeRect: async ({ rect }: { rect: unknown }) => rect,
    isElement: () => true,
    isRTL: async () => false,
  };
}

test("resolveFloatingSide and toFloatingPlacement map preferred and resolved sides consistently", () => {
  assert.equal(toFloatingPlacement("auto"), "bottom");
  assert.equal(toFloatingPlacement("below"), "bottom");
  assert.equal(toFloatingPlacement("above"), "top");
  assert.equal(toFloatingPlacement("left"), "left-start");
  assert.equal(toFloatingPlacement("right"), "right-start");

  assert.equal(resolveFloatingSide("bottom"), "below");
  assert.equal(resolveFloatingSide("bottom-start"), "below");
  assert.equal(resolveFloatingSide("top"), "above");
  assert.equal(resolveFloatingSide("top-end"), "above");
  assert.equal(resolveFloatingSide("left-start"), "left");
  assert.equal(resolveFloatingSide("right-start"), "right");
});

test("parseCssLengthPx parses resolved pixels and calc sums safely", () => {
  assert.equal(parseCssLengthPx("54px", 40), 54);
  assert.equal(parseCssLengthPx(" 96.4px ", 0), 96);
  assert.equal(parseCssLengthPx("calc(24px + 60px + 12px)", 0), 96);
  assert.equal(parseCssLengthPx("-10px", 0), 0);
  assert.equal(parseCssLengthPx("", 40), 40);
  assert.equal(parseCssLengthPx(null, 40), 40);
});

test("virtual element builders wrap points, rects, and fallback anchors as DOMRects", () => {
  const point = createPointVirtualElement(120, 240);
  const pointRect = point.getBoundingClientRect();
  assert.equal(pointRect.left, 120);
  assert.equal(pointRect.top, 240);
  assert.equal(pointRect.width, 0);
  assert.equal(pointRect.height, 0);

  const rectEl = createRectVirtualElement({ top: 100, bottom: 130, left: 20, right: 220 });
  const rect = rectEl.getBoundingClientRect();
  assert.equal(rect.top, 100);
  assert.equal(rect.bottom, 130);
  assert.equal(rect.width, 200);
  assert.equal(rect.height, 30);

  const fallback = createRangeVirtualElement(null, { top: 200, bottom: 224, centerX: 350, left: 320, right: 380 });
  assert.ok(fallback);
  const fallbackRect = fallback.getBoundingClientRect();
  assert.equal(fallbackRect.left, 320);
  assert.equal(fallbackRect.top, 200);
  assert.equal(fallbackRect.width, 60);
  assert.equal(fallbackRect.height, 24);
});

test("Floating UI middleware flips above when bottom inset leaves insufficient room below", async () => {
  const anchor = createRectVirtualElement({ top: 650, bottom: 682, left: 360, right: 480 });
  const floatingEl = { width: 300, height: 160 } as unknown as HTMLElement;

  const withoutBottomInset = await computePosition(anchor, floatingEl, {
    platform: createMockPlatform(1024, 880) as never,
    placement: "bottom",
    middleware: [
      offset(10),
      flip({ padding: buildCollisionPadding(12, { top: 44, bottom: 0 }) }),
      shift({ padding: buildCollisionPadding(12, { top: 44, bottom: 0 }) }),
    ],
  });
  assert.equal(resolveFloatingSide(withoutBottomInset.placement), "below");

  const withBottomInset = await computePosition(anchor, floatingEl, {
    platform: createMockPlatform(1024, 880) as never,
    placement: "bottom",
    middleware: [
      offset(10),
      flip({ padding: buildCollisionPadding(12, { top: 44, bottom: 84 }) }),
      shift({ padding: buildCollisionPadding(12, { top: 44, bottom: 84 }) }),
    ],
  });
  assert.equal(resolveFloatingSide(withBottomInset.placement), "above");
});

test("Floating UI middleware shifts inside viewport edges and reports available size and anchor hiding", async () => {
  const anchor = createRectVirtualElement({ top: 260, bottom: 284, left: 320, right: 380 });
  const floatingEl = { width: 360, height: 180 } as unknown as HTMLElement;
  const padding = buildCollisionPadding(12, { top: 40, bottom: 0 });
  let measuredAvailable = { width: 0, height: 0 };

  const result = await computePosition(anchor, floatingEl, {
    platform: createMockPlatform(400, 420) as never,
    placement: "bottom",
    middleware: [
      offset(10),
      flip({ padding }),
      shift({ padding }),
      size({
        padding,
        apply({ availableWidth, availableHeight }) {
          measuredAvailable = {
            width: Math.floor(availableWidth),
            height: Math.floor(availableHeight),
          };
        },
      }),
      hide({ padding: { top: 40, bottom: 0, left: 0, right: 0 } }),
    ],
  });

  assert.equal(resolveFloatingSide(result.placement), "above");
  assert.ok(result.x >= 12);
  assert.ok(result.x + 360 <= 400 - 12);
  assert.equal(measuredAvailable.width, 376);
  assert.equal(result.middlewareData.hide?.referenceHidden, false);

  const hiddenAnchor = createRectVirtualElement({ top: 10, bottom: 38, left: 100, right: 150 });
  const hiddenResult = await computePosition(hiddenAnchor, floatingEl, {
    platform: createMockPlatform(800, 600) as never,
    placement: "bottom",
    middleware: [
      hide({ padding: { top: 40, bottom: 0, left: 0, right: 0 } }),
    ],
  });
  assert.equal(hiddenResult.middlewareData.hide?.referenceHidden, true);
});

test("use-floating-layer.ts reads CSS custom properties without scraping chrome DOM selectors", () => {
  const hookSource = readFileSync(
    join(desktopDirectory, "src", "shared", "hooks", "use-floating-layer.ts"),
    "utf8",
  );
  assert.doesNotMatch(hookSource, /document\.querySelector/);
  assert.doesNotMatch(hookSource, /\.window-chrome\.window-chrome-has-center|\.bottom-dock|\.chatbox-composer/);
  assert.match(hookSource, /--floating-inset-top/);
  assert.match(hookSource, /--floating-inset-bottom/);

  const baseCss = readFileSync(
    join(desktopDirectory, "src", "styles", "base.css"),
    "utf8",
  );
  assert.match(baseCss, /--floating-inset-top:\s*40px;/);
  assert.match(baseCss, /--floating-inset-bottom:\s*0px;/);

  const defaults = readFloatingViewportInsets(null);
  assert.deepEqual(defaults, { top: 40, bottom: 0 });
});

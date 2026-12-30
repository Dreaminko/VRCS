import { copyFileSync, mkdirSync, readFileSync, renameSync, existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import type { Plugin } from "vite";
import react from "@vitejs/plugin-react";

const desktopDir = fileURLToPath(new URL(".", import.meta.url));
const outDir = resolve(desktopDir, "dist/lan-display");
const staticAssetsDir = resolve(desktopDir, "src/lan-display/assets");

function forbidTauriImports(): Plugin {
  return {
    name: "lan-display-forbid-tauri",
    enforce: "pre",
    resolveId(source) {
      if (source === "@tauri-apps" || source.startsWith("@tauri-apps/")) {
        throw new Error(
          `LAN display bundle must not import Tauri runtime package "${source}".`,
        );
      }
      return null;
    },
  };
}

function pruneLanDisplayLocales(): Plugin {
  const localesPattern = /[\\/]src[\\/]i18n[\\/]locales[\\/][^\\/]+\.json$/;
  return {
    name: "lan-display-prune-locales",
    enforce: "pre",
    load(id) {
      const cleanId = id.split("?")[0];
      if (!localesPattern.test(cleanId)) return null;
      const raw = JSON.parse(readFileSync(cleanId, "utf8")) as {
        _meta?: unknown;
        translation?: {
          lanDisplay?: Record<string, string>;
          common?: Record<string, string>;
        };
      };
      const pruned = {
        _meta: raw._meta,
        translation: {
          lanDisplay: raw.translation?.lanDisplay ?? {},
          common: {
            dropdownSearchPlaceholder:
              raw.translation?.common?.dropdownSearchPlaceholder ?? "",
            dropdownEmpty: raw.translation?.common?.dropdownEmpty ?? "",
          },
        },
      };
      return JSON.stringify(pruned);
    },
  };
}

function finalizeLanDisplayOutput(): Plugin {
  return {
    name: "lan-display-finalize-output",
    closeBundle() {
      const htmlSrc = resolve(outDir, "lan-display.html");
      const htmlDst = resolve(outDir, "index.html");
      if (existsSync(htmlSrc)) {
        renameSync(htmlSrc, htmlDst);
      }
      const assetsOut = resolve(outDir, "assets");
      mkdirSync(assetsOut, { recursive: true });
      for (const file of ["manifest.webmanifest", "icon.svg"]) {
        copyFileSync(resolve(staticAssetsDir, file), resolve(assetsOut, file));
      }
    },
  };
}

export default defineConfig({
  plugins: [
    forbidTauriImports(),
    pruneLanDisplayLocales(),
    react(),
    finalizeLanDisplayOutput(),
  ],
  clearScreen: false,
  base: "/",
  publicDir: false,
  build: {
    outDir,
    emptyOutDir: true,
    cssCodeSplit: false,
    assetsInlineLimit: 0,
    modulePreload: false,
    target: ["es2022", "chrome114", "safari16"],
    rolldownOptions: {
      input: fileURLToPath(new URL("./lan-display.html", import.meta.url)),
      output: {
        codeSplitting: false,
        entryFileNames: "assets/app.js",
        chunkFileNames: "assets/app.js",
        assetFileNames: (assetInfo) => {
          const names = assetInfo.names ?? [];
          if (names.some((name) => name.endsWith(".css"))) {
            return "assets/app.css";
          }
          return "assets/[name][extname]";
        },
      },
    },
  },
});

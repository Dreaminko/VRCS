import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const scriptDirectory = dirname(fileURLToPath(import.meta.url));
const defaultRepositoryRoot = join(scriptDirectory, "..");

const TOKEN_SOURCE_FILE = "apps/desktop/src/styles/base.css";
const COLOR_LITERAL_PATTERN = /#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?|oklch|oklab|lab|lch|hwb)\s*\([^)]*\)/gi;
const LIGHT_PRIMARY_RGBA_PATTERN = /\brgba?\(\s*116\s*,\s*214\s*,\s*255\b/i;
const Z_INDEX_KEYWORDS = new Set(["auto", "inherit", "initial", "unset", "revert", "revert-layer"]);
const Z_INDEX_TOKEN_PATTERN = /\bvar\(\s*--z-[a-z0-9-]+\b/i;
const LOCAL_Z_INDEX_MIN = -1;
const LOCAL_Z_INDEX_MAX = 6;

/**
 * Intentionally theme-invariant style rules that are exempt from semantic token enforcement.
 * Each entry is tightly scoped by repository-relative file path and selector/property rule.
 */
const ALLOWLIST = [
  {
    file: "apps/desktop/src/styles/compact.css",
    reason: "Transparent compact overlay window uses theme-invariant contrast strokes, shadows, and white scrollbars over arbitrary desktop backgrounds.",
    matches({ selector, property, literal }) {
      if (LIGHT_PRIMARY_RGBA_PATTERN.test(literal)) return false;
      if (selector.includes(".compact-root-transparent")) return true;
      if (selector === ".compact-icon-outline" && property === "color") return true;
      return false;
    },
  },
  {
    file: "apps/desktop/src/styles/layout/shell.css",
    reason: "macOS window traffic-light controls use platform-standard fixed colors, and mask-image gradients use black/alpha strictly as an alpha mask channel.",
    matches({ selector, property }) {
      if (property === "mask-image" || property === "-webkit-mask-image") return true;
      if (selector.includes('.window-chrome[data-platform="macos"]') && selector.includes(".window-actions")) {
        return true;
      }
      return false;
    },
  },
  {
    file: "apps/desktop/src/vr-preview/preview.css",
    reason: "VR preview pointer reticle keeps a high-contrast white/dark outline over arbitrary 3D preview content.",
    matches({ selector, property, literal }) {
      if (LIGHT_PRIMARY_RGBA_PATTERN.test(literal)) return false;
      return selector === ".vr-preview-pointer" && (property === "border" || property === "box-shadow");
    },
  },
];

function toPosix(filePath) {
  return filePath.replaceAll("\\", "/");
}

function collectCssFiles(directory, output = []) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const fullPath = join(directory, entry.name);
    if (entry.isDirectory()) {
      collectCssFiles(fullPath, output);
    } else if (entry.name.endsWith(".css")) {
      output.push(fullPath);
    }
  }
  return output;
}

function stripCommentsPreservingLines(source) {
  return source.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " "));
}

function lineNumberAt(source, index) {
  let line = 1;
  for (let i = 0; i < index; i += 1) {
    if (source.charCodeAt(i) === 10) line += 1;
  }
  return line;
}

function normalizeWhitespace(value) {
  return value.replace(/\s+/g, " ").trim();
}

function isBaseTokenSelector(selector) {
  const normalized = normalizeWhitespace(selector);
  return (
    normalized === ":root"
    || normalized === ':root[data-theme="dark"]'
    || normalized === ":root[data-theme='dark']"
    || normalized === ':root[data-theme="oled"]'
    || normalized === ":root[data-theme='oled']"
  );
}

function maskStringsAndUrls(value) {
  return value.replace(
    /url\(\s*(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^)]*)\)|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/gi,
    (match) => match.replace(/[^\n]/g, " "),
  );
}

function parseDeclarations(source) {
  const cleaned = stripCommentsPreservingLines(source);
  const declarations = [];
  const stack = [];
  let tokenStart = 0;
  let quote = null;
  let parenDepth = 0;

  function flushDeclaration(endIndex) {
    if (stack.length === 0) return;
    const current = stack[stack.length - 1];
    if (current.isAtRule) return;
    const raw = cleaned.slice(tokenStart, endIndex);
    const colonIndex = raw.indexOf(":");
    if (colonIndex === -1) return;
    const property = normalizeWhitespace(raw.slice(0, colonIndex)).toLowerCase();
    if (!property) return;
    const valueOffset = tokenStart + colonIndex + 1;
    const rawValue = raw.slice(colonIndex + 1);
    if (!rawValue.trim()) return;
    declarations.push({
      property,
      rawValue,
      valueOffset,
      selector: current.selector,
      inTokenBlock: current.isTokenBlock,
    });
  }

  for (let i = 0; i < cleaned.length; i += 1) {
    const ch = cleaned[i];
    if (quote) {
      if (ch === "\\") {
        i += 1;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (ch === "(") {
      parenDepth += 1;
      continue;
    }
    if (ch === ")") {
      parenDepth = Math.max(0, parenDepth - 1);
      continue;
    }
    if (parenDepth > 0) continue;

    if (ch === "{") {
      const prelude = normalizeWhitespace(cleaned.slice(tokenStart, i));
      const isAtRule = prelude.startsWith("@");
      const isTokenBlock = stack.length === 0 && !isAtRule && isBaseTokenSelector(prelude);
      stack.push({ selector: prelude, isAtRule, isTokenBlock });
      tokenStart = i + 1;
    } else if (ch === ";") {
      flushDeclaration(i);
      tokenStart = i + 1;
    } else if (ch === "}") {
      flushDeclaration(i);
      stack.pop();
      tokenStart = i + 1;
    }
  }

  return { cleaned, declarations };
}

function isApprovedZIndexValue(rawValue) {
  const normalized = normalizeWhitespace(rawValue.replace(/\s*!important\s*$/i, ""));
  if (Z_INDEX_KEYWORDS.has(normalized.toLowerCase())) return true;
  if (Z_INDEX_TOKEN_PATTERN.test(normalized)) return true;
  if (/^[+-]?\d+$/.test(normalized)) {
    const parsed = Number.parseInt(normalized, 10);
    return parsed >= LOCAL_Z_INDEX_MIN && parsed <= LOCAL_Z_INDEX_MAX;
  }
  return false;
}

function isAllowlisted(entry) {
  return ALLOWLIST.some((rule) => rule.file === entry.file && rule.matches(entry));
}

export function validateStyles(repositoryRoot = defaultRepositoryRoot) {
  const srcDirectory = join(repositoryRoot, "apps", "desktop", "src");
  const files = collectCssFiles(srcDirectory).sort();
  const errors = [];
  let allowlistedCount = 0;

  for (const filePath of files) {
    const relativeFile = toPosix(relative(repositoryRoot, filePath));
    const isTokenFile = relativeFile === TOKEN_SOURCE_FILE;
    const source = readFileSync(filePath, "utf8");
    const { cleaned, declarations } = parseDeclarations(source);

    for (const declaration of declarations) {
      if (isTokenFile && declaration.inTokenBlock && declaration.property.startsWith("--")) {
        continue;
      }

      if (declaration.property === "z-index" && !isApprovedZIndexValue(declaration.rawValue)) {
        const value = normalizeWhitespace(declaration.rawValue);
        const line = lineNumberAt(cleaned, declaration.valueOffset);
        errors.push(
          `Raw global z-index literal in ${relativeFile}:${line} (${declaration.selector}): "${value}". Use a --z-* token from ${TOKEN_SOURCE_FILE} or a local stacking value (${LOCAL_Z_INDEX_MIN}..${LOCAL_Z_INDEX_MAX}).`,
        );
      }

      const maskedValue = maskStringsAndUrls(declaration.rawValue);
      COLOR_LITERAL_PATTERN.lastIndex = 0;
      let match;
      while ((match = COLOR_LITERAL_PATTERN.exec(maskedValue)) !== null) {
        const literal = declaration.rawValue.slice(match.index, match.index + match[0].length);
        const line = lineNumberAt(cleaned, declaration.valueOffset + match.index);
        const context = {
          file: relativeFile,
          line,
          selector: declaration.selector,
          property: declaration.property,
          literal,
        };

        if (isAllowlisted(context)) {
          allowlistedCount += 1;
          continue;
        }

        if (declaration.property === "box-shadow") {
          errors.push(
            `Literal-color box-shadow in ${relativeFile}:${line} (${declaration.selector}): "${literal}". Use semantic shadow/ring tokens from ${TOKEN_SOURCE_FILE}.`,
          );
        } else {
          errors.push(
            `Raw color literal in ${relativeFile}:${line} (${declaration.selector} -> ${declaration.property}): "${literal}". Use semantic CSS custom properties from ${TOKEN_SOURCE_FILE}.`,
          );
        }
      }
    }
  }

  return {
    errors,
    fileCount: files.length,
    allowlistedCount,
  };
}

function run() {
  const result = validateStyles();
  if (result.errors.length > 0) {
    console.error(`Style token check failed with ${result.errors.length} error(s):`);
    for (const error of result.errors) console.error(`- ${error}`);
    process.exitCode = 1;
    return;
  }
  console.log(
    `Style token check passed for ${result.fileCount} CSS files (0 unapproved literals, ${result.allowlistedCount} allowlisted theme-invariant literals).`,
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) run();

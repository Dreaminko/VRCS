import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const scriptDirectory = dirname(fileURLToPath(import.meta.url));
const defaultRepositoryRoot = join(scriptDirectory, "..");

const TIER_0_MODULES = new Set(["shared", "i18n"]);
const TIER_1_MODULES = new Set(["core-client"]);
const TIER_3_MODULES = new Set(["app", "(root)"]);
const PROTECTED_LAYERS = new Set(["shared", "i18n", "core-client", "app"]);
export const ALLOWED_TIER_2_CYCLE_MODULES = Object.freeze([
  "capture",
  "conversations",
  "learning",
  "subtitles",
]);

function toPosix(filePath) {
  return filePath.replaceAll("\\", "/");
}

function collectTypeScriptFiles(directory, output = []) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const fullPath = join(directory, entry.name);
    if (entry.isDirectory()) {
      collectTypeScriptFiles(fullPath, output);
    } else if (/\.(?:ts|tsx)$/.test(entry.name) && !entry.name.endsWith(".d.ts")) {
      output.push(fullPath);
    }
  }
  return output;
}

function stripCommentsPreservingStrings(source) {
  return source.replace(
    /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\/\*[\s\S]*?\*\/|\/\/[^\r\n]*/g,
    (token) => (token.startsWith("/") ? "" : token),
  );
}

function extractRelativeSpecifiers(source) {
  const cleaned = stripCommentsPreservingStrings(source);
  const specifiers = new Set();
  const pattern = /(?:^|[\s;{}()])(?:import|export)\s+(?:type\s+)?(?:[\s\S]*?\s+from\s+)?["']([^"']+)["']|\bimport\s*\(\s*["']([^"']+)["']\s*\)/g;
  let match;
  while ((match = pattern.exec(cleaned)) !== null) {
    const specifier = match[1] ?? match[2];
    if (specifier && specifier.startsWith(".")) {
      specifiers.add(specifier);
    }
  }
  return [...specifiers];
}

function resolveImportTarget(fromFile, specifier, srcDirectory) {
  const basePath = resolve(dirname(fromFile), specifier);
  const candidates = [
    basePath,
    `${basePath}.ts`,
    `${basePath}.tsx`,
    join(basePath, "index.ts"),
    join(basePath, "index.tsx"),
  ];
  for (const candidate of candidates) {
    if (
      existsSync(candidate)
      && statSync(candidate).isFile()
      && /\.(?:ts|tsx)$/.test(candidate)
      && !candidate.endsWith(".d.ts")
    ) {
      const rel = toPosix(relative(srcDirectory, candidate));
      if (!rel.startsWith("..")) return rel;
    }
  }
  return null;
}

function moduleOf(relativeFile) {
  const slashIndex = relativeFile.indexOf("/");
  return slashIndex === -1 ? "(root)" : relativeFile.slice(0, slashIndex);
}

function tierOf(moduleName) {
  if (TIER_0_MODULES.has(moduleName)) return 0;
  if (TIER_1_MODULES.has(moduleName)) return 1;
  if (TIER_3_MODULES.has(moduleName)) return 3;
  return 2;
}

function findStronglyConnectedComponents(graph) {
  let nextIndex = 0;
  const indices = new Map();
  const lowlinks = new Map();
  const onStack = new Set();
  const stack = [];
  const components = [];

  function visit(node) {
    indices.set(node, nextIndex);
    lowlinks.set(node, nextIndex);
    nextIndex += 1;
    stack.push(node);
    onStack.add(node);

    for (const neighbor of graph.get(node) ?? []) {
      if (!indices.has(neighbor)) {
        visit(neighbor);
        lowlinks.set(node, Math.min(lowlinks.get(node), lowlinks.get(neighbor)));
      } else if (onStack.has(neighbor)) {
        lowlinks.set(node, Math.min(lowlinks.get(node), indices.get(neighbor)));
      }
    }

    if (lowlinks.get(node) === indices.get(node)) {
      const component = [];
      let member;
      do {
        member = stack.pop();
        onStack.delete(member);
        component.push(member);
      } while (member !== node);
      if (component.length > 1) {
        components.push(component.sort());
      }
    }
  }

  for (const node of [...graph.keys()].sort()) {
    if (!indices.has(node)) visit(node);
  }
  return components;
}

export function validateFrontendBoundaries(
  repositoryRoot = defaultRepositoryRoot,
  { allowedTier2CycleModules = ALLOWED_TIER_2_CYCLE_MODULES } = {},
) {
  const srcDirectory = join(repositoryRoot, "apps", "desktop", "src");
  const files = collectTypeScriptFiles(srcDirectory).sort();
  const fileGraph = new Map();
  const moduleGraph = new Map();
  const errors = [];

  for (const filePath of files) {
    const fromRel = toPosix(relative(srcDirectory, filePath));
    const fromModule = moduleOf(fromRel);
    const fromTier = tierOf(fromModule);
    const source = readFileSync(filePath, "utf8");
    const specifiers = extractRelativeSpecifiers(source);
    const targets = new Set();

    if (!moduleGraph.has(fromModule)) moduleGraph.set(fromModule, new Set());

    for (const specifier of specifiers) {
      const toRel = resolveImportTarget(filePath, specifier, srcDirectory);
      if (!toRel || toRel === fromRel) continue;
      targets.add(toRel);

      const toModule = moduleOf(toRel);
      const toTier = tierOf(toModule);
      if (fromModule !== toModule) {
        moduleGraph.get(fromModule).add(toModule);
      }

      if (fromTier < toTier) {
        errors.push(
          `Layer violation: apps/desktop/src/${fromRel} (${fromModule}, Tier ${fromTier}) imports apps/desktop/src/${toRel} (${toModule}, Tier ${toTier}). Move shared contracts/utilities to a lower tier or invert the dependency.`,
        );
      }
    }

    fileGraph.set(fromRel, [...targets].sort());
  }

  const fileSccs = findStronglyConnectedComponents(fileGraph);
  for (const scc of fileSccs) {
    errors.push(
      `File-level import cycle (${scc.length} files): ${scc.map((file) => `apps/desktop/src/${file}`).join(" <-> ")}`,
    );
  }

  const moduleGraphArrays = new Map(
    [...moduleGraph.entries()].map(([mod, neighbors]) => [mod, [...neighbors].sort()]),
  );
  const moduleSccs = findStronglyConnectedComponents(moduleGraphArrays);
  const allowedTier2Set = new Set(allowedTier2CycleModules);
  const cyclicAllowedMembers = new Set();
  const matchedAllowedSccs = [];

  for (const scc of moduleSccs) {
    const protectedMembers = scc.filter((mod) => PROTECTED_LAYERS.has(mod));
    if (protectedMembers.length > 0) {
      errors.push(
        `Protected layer module cycle involving [${protectedMembers.join(", ")}]: ${scc.join(", ")}`,
      );
      continue;
    }

    const allowedMembers = scc.filter((mod) => allowedTier2Set.has(mod));
    const disallowedMembers = scc.filter((mod) => !allowedTier2Set.has(mod));
    for (const mod of allowedMembers) {
      cyclicAllowedMembers.add(mod);
    }

    if (allowedMembers.length === 0) {
      errors.push(
        `Disallowed Tier-2 module cycle (${scc.length} modules): ${scc.join(", ")}. Move shared contracts to apps/desktop/src/shared/ to break the cycle.`,
      );
    } else if (disallowedMembers.length > 0) {
      errors.push(
        `Tier-2 module cycle expanded beyond allowlist (extra: ${disallowedMembers.join(", ")}): ${scc.join(", ")}. Move shared contracts to apps/desktop/src/shared/ instead of expanding ALLOWED_TIER_2_CYCLE_MODULES.`,
      );
    } else {
      matchedAllowedSccs.push(scc);
    }
  }

  if (matchedAllowedSccs.length > 1) {
    errors.push(
      `Allowlisted Tier-2 baseline cycle split into ${matchedAllowedSccs.length} smaller cycles (${matchedAllowedSccs.map((scc) => `[${scc.join(", ")}]`).join("; ")}). Update ALLOWED_TIER_2_CYCLE_MODULES in scripts/check-frontend-boundaries.mjs to tighten the ratchet.`,
    );
  }

  const staleAllowlistMembers = [...allowedTier2Set]
    .filter((mod) => !cyclicAllowedMembers.has(mod))
    .sort();
  if (staleAllowlistMembers.length > 0) {
    errors.push(
      `Stale Tier-2 cycle allowlist entries no longer in a cycle: ${staleAllowlistMembers.join(", ")}. Remove them from ALLOWED_TIER_2_CYCLE_MODULES in scripts/check-frontend-boundaries.mjs to tighten the ratchet.`,
    );
  }

  return {
    errors,
    fileCount: files.length,
    fileCycleCount: fileSccs.length,
    moduleSccs,
  };
}

function run() {
  const result = validateFrontendBoundaries();
  if (result.errors.length > 0) {
    console.error(`Frontend boundary check failed with ${result.errors.length} error(s):`);
    for (const error of result.errors) console.error(`- ${error}`);
    process.exitCode = 1;
    return;
  }
  console.log(
    `Frontend boundary check passed for ${result.fileCount} TypeScript files (0 upward layer violations, 0 file-level cycles).`,
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) run();

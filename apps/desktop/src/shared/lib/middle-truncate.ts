export interface MiddleTruncateParts {
  head: string;
  tail: string;
}

export interface SplitMiddleTruncateOptions {
  minLength?: number;
  tailChars?: number;
}

function sliceUtf16SafeTail(value: string, desiredChars: number): { prefix: string; suffix: string } {
  if (desiredChars <= 0 || value.length <= desiredChars) {
    return { prefix: "", suffix: value };
  }
  let splitIndex = value.length - desiredChars;
  const code = value.charCodeAt(splitIndex);
  if (code >= 0xdc00 && code <= 0xdfff && splitIndex > 0) {
    splitIndex -= 1;
  }
  return {
    prefix: value.slice(0, splitIndex),
    suffix: value.slice(splitIndex),
  };
}

/**
 * Splits a path, repository identifier, URL, or long token into a shrinkable `head`
 * (which truncates with trailing ellipsis in CSS) and a preserved `tail` (filename,
 * quantization suffix, revision tag, or endpoint tail) so middle truncation happens
 * responsively via CSS Flexbox without mutating clipboard copy text.
 */
export function splitMiddleTruncate(
  text: string,
  options?: SplitMiddleTruncateOptions,
): MiddleTruncateParts {
  const minLength = options?.minLength ?? 20;
  const tailChars = options?.tailChars ?? 16;

  if (!text || text.length <= minLength) {
    return { head: text, tail: "" };
  }

  // URLs: preserve port / final route segment while allowing host/middle path to compress.
  if (/^https?:\/\//i.test(text)) {
    const withoutTrailingSlash = text.endsWith("/") && text.length > 9 ? text.slice(0, -1) : text;
    const schemeEnd = withoutTrailingSlash.indexOf("://") + 3;
    const lastSlash = withoutTrailingSlash.lastIndexOf("/");
    if (lastSlash > schemeEnd) {
      const candidateTail = text.slice(lastSlash);
      if (candidateTail.length >= 3 && candidateTail.length <= Math.max(tailChars + 8, 24)) {
        return {
          head: text.slice(0, lastSlash),
          tail: candidateTail,
        };
      }
    }
    const portMatch = /:(\d{2,5})(\/.*)?$/.exec(text.slice(schemeEnd));
    if (portMatch && portMatch.index > 3) {
      const splitAt = schemeEnd + portMatch.index;
      return {
        head: text.slice(0, splitAt),
        tail: text.slice(splitAt),
      };
    }
  }

  // File paths or repository IDs (`C:\...\model.gguf`, `/usr/.../file.zip`, `org/model-Q4_K_M@main`).
  const lastSep = Math.max(text.lastIndexOf("/"), text.lastIndexOf("\\"));
  if (lastSep > 0 && lastSep < text.length - 1) {
    const leaf = text.slice(lastSep + 1);
    const dirWithSep = text.slice(0, lastSep + 1);
    if (leaf.length <= tailChars + 10) {
      return {
        head: dirWithSep,
        tail: leaf,
      };
    }
    const { prefix, suffix } = sliceUtf16SafeTail(leaf, tailChars);
    return {
      head: dirWithSep + prefix,
      tail: suffix,
    };
  }

  const { prefix, suffix } = sliceUtf16SafeTail(text, tailChars);
  return {
    head: prefix,
    tail: suffix,
  };
}

/** Shared UI helpers — input/output is native JSON, never a link-only option. */
export const alpnPresets = [
  "h3", "h2", "http/1.1", "h3,h2,http/1.1", "h3,h2", "h2,http/1.1",
] as const;

export function parseAlpn(text: string): string[] {
  return [...new Set(text.split(/[,\n]/).map((part) => part.trim()).filter(Boolean))];
}

export type HeaderRow = { name: string; value: string; multiple: boolean; emptyArray?: boolean };
export const headerNames = ["Host", "User-Agent", "Origin", "Referer", "Accept",
  "Accept-Language", "Authorization", "Cookie", "X-Forwarded-For"];

export function headerRows(raw: string): HeaderRow[] {
  const parsed = JSON.parse(raw || "{}");
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("Headers must be a JSON object");
  }
  return Object.entries(parsed).map(([name, value]) => {
    if (typeof value !== "string" &&
      !(Array.isArray(value) && value.every((part) => typeof part === "string"))) {
      throw new Error("Header values must be strings or string arrays");
    }
    return {
      name, value: Array.isArray(value) ? value.join("\n") : value as string,
      multiple: Array.isArray(value),
      emptyArray: Array.isArray(value) && value.length === 0,
    };
  });
}

export function headerObject(rows: HeaderRow[]): Record<string, string | string[]> {
  const names = new Set<string>();
  const entries: [string, string | string[]][] = [];
  for (const row of rows) {
    const name = row.name.trim();
    if (!name && !row.value) continue;
    if (!/^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/.test(name) ||
      names.has(name.toLowerCase()) ||
      /[\x00-\x08\x0b-\x1f\x7f]/.test(row.value) || (!row.multiple && /\n/.test(row.value))) {
      throw new Error("Enter valid, unique header names and values");
    }
    names.add(name.toLowerCase());
    entries.push([name, row.multiple ? (row.emptyArray && !row.value ? [] : row.value.split("\n")) : row.value]);
  }
  return Object.fromEntries(entries);
}


type JsonObject = Record<string, any>;
type Definitions = Record<string, string[]>;
type Groups = Record<string, Definitions>;

export function flattenManual(
  value: JsonObject, groups: Groups, prefix = "",
  flat: Record<string, string> = Object.create(null),
): Record<string, string> {
  for (const [key, val] of Object.entries(value)) {
    if (!prefix && key === "type") continue;
    const path = prefix ? prefix + "." + key : key;
    if (val && typeof val === "object" && !Array.isArray(val) && Object.hasOwn(groups, key)) {
      flattenManual(val, groups, path, flat);
    } else {
      flat[path] = typeof val === "string" ? val : JSON.stringify(val);
    }
  }
  return flat;
}

/** Start from the original JSON and change only edited fields. This preserves
 * opaque header objects, unknown options, empty maps and original value types. */
export function rebuildManual(
  original: JsonObject, type: string, fields: Record<string, string>,
  defs: Definitions, groups: Groups,
): JsonObject {
  const out: JsonObject = { ...structuredClone(original), type };
  const baseline = flattenManual(original, groups);
  for (const [path, str] of Object.entries(fields)) {
    if (str === baseline[path]) continue;
    if (str === "__invalid_headers__") throw new Error("Invalid headers");
    const keys = path.split(".");
    const field = keys.pop()!;
    if ([...keys, field].some((key) => ["__proto__", "prototype", "constructor"].includes(key))) {
      throw new Error("Invalid field");
    }
    let obj = out;
    for (const part of keys) obj = obj[part] ??= {};
    if (!str) { delete obj[field]; continue; }
    let format: string | undefined;
    if (!keys.length) format = defs[field]?.[0];
    else {
      let group: Definitions | undefined = groups[keys[0]];
      for (const part of keys.slice(1)) group = group?.[part]?.[0] === "object" ? groups[part] : undefined;
      format = group?.[field]?.[0];
    }
    if (!format) {
      let orig: any = original;
      for (const part of [...keys, field]) orig = orig?.[part];
      format = typeof orig === "number" ? "integer"
        : typeof orig === "boolean" ? "boolean"
        : Array.isArray(orig) ? "array"
        : orig && typeof orig === "object" ? "object" : "string";
    }
    if (format === "integer" && !Number.isFinite(Number(str))) throw new Error("Invalid number");
    obj[field] = format === "integer" ? Number(str)
      : format === "boolean" ? str === "true"
      : format === "array" || format === "object" ? JSON.parse(str) : str;
  }
  return out;
}

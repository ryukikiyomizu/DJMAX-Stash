/**
 * DJMAX Stash - Cloudflare Worker API
 * -----------------------------------
 * Sits in front of an R2 bucket. Cloudflare Access authenticates each invited
 * person; this Worker accepts only the signed-in identity and allows reads.
 *
 * Deploy:  see worker/wrangler.toml.example and the README.
 * Runtime: Workers (ES modules), needs an R2 binding named BUCKET.
 *
 * Environment / vars
 *   BUCKET            (R2 binding)  required
 *   REQUIRE_ACCESS    (var)         set "true" for this shared deployment
 *   ALLOWED_PREFIX    (var)         default "djmax/" - nothing outside this is reachable
 *   APP_VERSION       (var)         default "1.0.0"
 */

const JSON_HEADERS = {
  "Content-Type": "application/json; charset=utf-8",
  "Cache-Control": "private, no-store",
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "no-referrer",
};

const DEFAULTS = {
  allowedPrefix: "djmax/",
  version: "1.0.0",
  maxLimit: 1000,
  statsMaxObjects: 20000,
  searchMaxPages: 80,
  searchMaxResults: 200,
};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

function json(body, status = 200, extra = {}) {
  return new Response(JSON.stringify(body, null, 2), {
    status,
    headers: { ...JSON_HEADERS, ...extra },
  });
}

function fail(status, message, extra = {}) {
  return json({ error: message, status }, status, extra);
}

function normalisePrefix(value) {
  let prefix = String(value ?? "").trim();
  if (prefix.startsWith("/")) prefix = prefix.slice(1);
  if (prefix && !prefix.endsWith("/")) prefix += "/";
  return prefix;
}

function configOf(env) {
  const rawPrefix = env.ALLOWED_PREFIX && String(env.ALLOWED_PREFIX).trim()
    ? String(env.ALLOWED_PREFIX)
    : DEFAULTS.allowedPrefix;
  const prefixes = [normalisePrefix(rawPrefix)];
  const configuredMax = Number(env.MAX_LIST_LIMIT);
  const configuredStatsMax = Number(env.STATS_MAX_OBJECTS);
  return {
    prefixes,
    primaryPrefix: prefixes[0],
    requireAccess: String(env.REQUIRE_ACCESS ?? "").toLowerCase() === "true",
    version: env.APP_VERSION || DEFAULTS.version,
    maxLimit: Number.isFinite(configuredMax) && configuredMax > 0
      ? Math.min(configuredMax, DEFAULTS.maxLimit) : DEFAULTS.maxLimit,
    statsMaxObjects: Number.isFinite(configuredStatsMax) && configuredStatsMax > 0
      ? Math.min(configuredStatsMax, 100000) : DEFAULTS.statsMaxObjects,
  };
}

/** Constant-time-ish token comparison. */
async function tokenMatches(provided, expected) {
  // `wrangler secret put` reads from a terminal or stdin; shell piping can
  // retain a final line ending in the stored secret. Normalize both sides so
  // the same token works whichever input method was used.
  const expectedToken = String(expected || "").trim();
  if (!expectedToken) return false;
  const enc = new TextEncoder();
  const [a, b] = await Promise.all([
    crypto.subtle.digest("SHA-256", enc.encode(provided || "")),
    crypto.subtle.digest("SHA-256", enc.encode(expectedToken)),
  ]);
  const av = new Uint8Array(a);
  const bv = new Uint8Array(b);
  let diff = 0;
  for (let i = 0; i < av.length; i += 1) diff |= av[i] ^ bv[i];
  return diff === 0;
}

function extractToken(request) {
  const auth = request.headers.get("Authorization") || "";
  if (auth.toLowerCase().startsWith("bearer ")) return auth.slice(7).trim();
}

function isSafeObjectKey(key, cfg) {
  if (!key || typeof key !== "string") return false;
  if (key.includes("..") || key.includes("\\") || key.startsWith("/")) return false;
  if (key.length > 1024) return false;
  return cfg.prefixes.some((prefix) => prefix === "" || key.startsWith(prefix));
}

function isSafePrefix(prefix, cfg) {
  if (prefix.includes("..") || prefix.includes("\\")) return false;
  return cfg.prefixes.some((allowed) => allowed === "" || prefix.startsWith(allowed));
}

function objectSummary(object) {
  return {
    key: object.key,
    size: object.size,
    etag: (object.httpEtag || object.etag || "").replace(/"/g, ""),
    uploaded: object.uploaded ? new Date(object.uploaded).toISOString() : "",
  };
}

// ---------------------------------------------------------------------------
// endpoints
// ---------------------------------------------------------------------------

async function handlePing(request, env, cfg) {
  const listed = await env.BUCKET.list({ prefix: cfg.primaryPrefix, limit: 1 });
  return json({
    ok: true,
    app: "djmax-stash-worker",
    version: cfg.version,
    bucket_ok: true,
    scope: cfg.primaryPrefix,
    scope_all: cfg.prefixes,
    sample_keys: (listed.objects || []).map((o) => o.key),
  });
}

async function handleList(request, env, cfg) {
  const url = new URL(request.url);
  const prefix = normalisePrefix(url.searchParams.get("prefix") ?? cfg.primaryPrefix);
  const delimiter = url.searchParams.get("delimiter");
  const cursor = url.searchParams.get("cursor") || undefined;
  const limitParam = Number(url.searchParams.get("limit"));
  const limit = Math.min(Math.max(1, limitParam > 0 ? limitParam : 1000), cfg.maxLimit);

  if (!isSafePrefix(prefix, cfg)) {
    return fail(403, "Prefix is outside the shared folder");
  }
  if (delimiter && delimiter !== "/") return fail(400, "Delimiter must be '/'");
  if (cursor && cursor.length > 4096) return fail(400, "Cursor is too long");

  const options = { prefix, limit };
  if (delimiter) options.delimiter = delimiter;
  if (cursor) options.cursor = cursor;

  const listed = await env.BUCKET.list(options);
  return json({
    prefix,
    delimiter: delimiter || null,
    keys: (listed.objects || []).map(objectSummary),
    prefixes: (listed.delimitedPrefixes || []),
    cursor: listed.truncated ? listed.cursor : null,
    truncated: Boolean(listed.truncated),
  });
}

/**
 * Walk everything under a prefix and return totals.
 * Uses the parallel-HEAD trick: R2's list() already gives sizes, and DELIMITER-less
 * listing is enough, so we only count.  One indexed listing beats thousands of HEADs.
 */
async function handleStats(request, env, cfg) {
  const url = new URL(request.url);
  const prefix = normalisePrefix(url.searchParams.get("prefix") ?? cfg.primaryPrefix);
  if (!isSafePrefix(prefix, cfg)) return fail(403, "Prefix is outside the shared folder");

  let cursor;
  let files = 0;
  let bytes = 0;
  let scanned = 0;
  let capped = false;
  do {
    const options = { prefix, limit: 1000 };
    if (cursor) options.cursor = cursor;
    const listed = await env.BUCKET.list(options);
    for (const object of listed.objects || []) {
      if (scanned >= cfg.statsMaxObjects) {
        capped = true;
        break;
      }
      files += 1;
      bytes += object.size || 0;
      scanned += 1;
    }
    if (capped) break;
    cursor = listed.truncated ? listed.cursor : undefined;
    if (scanned >= cfg.statsMaxObjects && cursor) {
      capped = true;
      break;
    }
  } while (cursor);

  return json({ prefix, files, bytes, scanned, capped });
}

/** Bounded name search across the shared tree; never reads object bodies. */
async function handleSearch(request, env, cfg) {
  const url = new URL(request.url);
  const query = (url.searchParams.get("q") || "").trim().toLowerCase();
  const scope = normalisePrefix(url.searchParams.get("prefix") ?? cfg.primaryPrefix);
  const depth = Math.min(Math.max(1, Number(url.searchParams.get("depth")) || 3), 3);
  if (!isSafePrefix(scope, cfg)) return fail(403, "Prefix is outside the shared folder");
  if (query.length < 2) return fail(400, "Query must be at least 2 characters");
  if (query.length > 100) return fail(400, "Query is too long");

  const results = [];
  let pages = 0;
  let capped = false;
  const walk = async (prefix, level) => {
    let cursor;
    do {
      if (pages >= cfg.searchMaxPages || results.length >= cfg.searchMaxResults) {
        capped = true;
        return;
      }
      pages += 1;
      const options = { prefix, delimiter: "/", limit: 1000 };
      if (cursor) options.cursor = cursor;
      const listed = await env.BUCKET.list(options);
      for (const full of listed.delimitedPrefixes || []) {
        if (results.length >= cfg.searchMaxResults) {
          capped = true;
          return;
        }
        const name = full.slice(prefix.length).replace(/\/$/, "");
        if (name.toLowerCase().includes(query)) {
          results.push({ path: full, name, level });
        }
        if (results.length >= cfg.searchMaxResults) {
          capped = true;
          return;
        }
        if (level + 1 < depth) await walk(full, level + 1);
        if (pages >= cfg.searchMaxPages || results.length >= cfg.searchMaxResults) {
          capped = true;
          return;
        }
      }
      for (const object of listed.objects || []) {
        if (results.length >= cfg.searchMaxResults) {
          capped = true;
          return;
        }
        if (object.key.toLowerCase().includes(query)) {
          results.push({ path: object.key, name: object.key.split("/").pop(), level, size: object.size });
          if (results.length >= cfg.searchMaxResults) {
            capped = true;
            return;
          }
        }
      }
      cursor = listed.truncated ? listed.cursor : undefined;
    } while (cursor && pages < cfg.searchMaxPages && results.length < cfg.searchMaxResults);
    if (cursor) capped = true;
  };
  await walk(scope, 0);
  return json({ query, scope, results, capped });
}

/** Stream an object, honouring Range requests so the GUI can resume. */
async function handleFile(request, env, cfg) {
  const url = new URL(request.url);
  const key = url.searchParams.get("key") || "";
  if (!isSafeObjectKey(key, cfg)) {
    return fail(403, "Object key is missing or outside the shared folder");
  }

  const isHead = request.method === "HEAD";
  const rangeHeader = request.headers.get("Range");
  const options = {};
  if (rangeHeader) {
    const match = /^bytes=(\d*)-(\d*)$/.exec(rangeHeader.trim());
    if (!match || (!match[1] && !match[2])) return fail(416, "Invalid byte range");
    const [, startRaw, endRaw] = match;
    if (startRaw === "" && endRaw !== "") {
      const suffix = Number(endRaw);
      if (!Number.isSafeInteger(suffix) || suffix < 1) return fail(416, "Invalid byte range");
      options.range = { suffix };
    } else if (startRaw !== "") {
      const offset = Number(startRaw);
      const end = endRaw !== "" ? Number(endRaw) : undefined;
      if (!Number.isSafeInteger(offset) || offset < 0 ||
          (end !== undefined && (!Number.isSafeInteger(end) || end < offset))) {
        return fail(416, "Invalid byte range");
      }
      options.range = end === undefined
        ? { offset }
        : { offset, length: Math.max(1, end - offset + 1) };
    }
  }

  const object = await env.BUCKET.get(key, options);
  if (object === null) {
    if (options.range && typeof env.BUCKET.head === "function") {
      const existing = await env.BUCKET.head(key);
      if (existing !== null) {
        return fail(416, "Requested byte range is not satisfiable", {
          "Content-Range": `bytes */${existing.size}`,
        });
      }
    }
    return fail(404, `No such object: ${key}`);
  }
  if (options.range) {
    const offset = options.range.offset ?? Math.max(0, object.size - options.range.suffix);
    if (offset >= object.size) {
      return fail(416, "Requested byte range is not satisfiable", {
        "Content-Range": `bytes */${object.size}`,
      });
    }
  }

  const headers = new Headers();
  object.writeHttpMetadata(headers);
  headers.set("ETag", object.httpEtag || "");
  headers.set("Accept-Ranges", "bytes");
  headers.set("Cache-Control", "private, no-store");
  headers.set("X-Content-Type-Options", "nosniff");

  let status = 200;
  if (object.range) {
    const offset = object.range.offset ?? Math.max(0, object.size - (object.range.length || 0));
    const length = object.range.length ?? (object.size - offset);
    headers.set("Content-Range", `bytes ${offset}-${offset + length - 1}/${object.size}`);
    headers.set("Content-Length", String(length));
    status = 206;
  } else {
    headers.set("Content-Length", String(object.size));
  }

  if (isHead) {
    return new Response(null, { status, headers });
  }
  return new Response(object.body, { status, headers });
}

/** This Worker has no write or delete operation. */

// ---------------------------------------------------------------------------
// router
// ---------------------------------------------------------------------------

export default {
  async fetch(request, env, ctx) {
    const cfg = configOf(env);
    const url = new URL(request.url);
    const path = url.pathname.replace(/\/+$/, "") || "/";

    // Access is enforced at Cloudflare's edge and independently checked here.
    // Keep bearer-token mode only for self-hosted/demo deployments.
    if (cfg.requireAccess) {
      let identity = null;
      try {
        identity = await ctx?.access?.getIdentity?.();
      } catch {
        // Fail closed below if the Worker is not protected by Access.
      }
      if (!identity?.email) {
        return fail(401, "Sign in with an invited Cloudflare Access account");
      }
    } else {
      const tokenOk = await tokenMatches(extractToken(request), env.APP_TOKEN);
      if (!tokenOk) return fail(401, "Bad or missing token");
    }

    if (!env.BUCKET) return fail(500, "R2 bucket is not configured");
    if (request.method !== "GET" && request.method !== "HEAD") {
      return fail(405, "Only GET and HEAD requests are supported", { Allow: "GET, HEAD" });
    }

    try {
      if (path === "/" || path === "/api" || path === "/api/ping") {
        return await handlePing(request, env, cfg);
      }
      switch (path) {
        case "/api/list":
          return await handleList(request, env, cfg);
        case "/api/stats":
          return await handleStats(request, env, cfg);
        case "/api/search":
          return await handleSearch(request, env, cfg);
        case "/api/file":
          return await handleFile(request, env, cfg);
        default:
          return fail(404, "Unknown API route");
      }
    } catch (error) {
      console.error("DJMAX Stash request failed", error);
      return fail(500, "Worker request failed");
    }
  },
};

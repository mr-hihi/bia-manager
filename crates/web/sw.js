const CACHE = "bm-shell-v1";
const PHOTO_CACHE = "bm-photos-v1";
const SHELL_URL = "/";
const NAVIGATION_TIMEOUT_MS = 3000;
const PHOTO_TIMEOUT_MS = 5000;
const CHECK_SHELL_MESSAGE = "bm-check-shell";
const SHELL_UPDATED_MESSAGE = "bm-shell-updated";
const SKIPPED_PREFIXES = ["/api/", "/print/"];
const SKIPPED_PATHS = ["/setup", "/ca.crt", "/sw.js"];
const PHOTO_PATH_PATTERN = /^\/api\/products\/[^/]+\/photo$/;
const PHOTO_VERSION_PARAM = "v";
const SHELL_ASSET_PATTERN = /["'](\/[^"'\s]+\.(?:js|wasm|css))["']/g;
const SHELL_ASSET_SUFFIXES = [".js", ".wasm", ".css"];

// The page load that registers this worker runs outside it, so caching only on fetch would
// leave the cache empty until the second load: install stores the shell and its assets itself.
self.addEventListener("install", (event) => {
  event.waitUntil(refreshShell().then(() => self.skipWaiting()));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(deleteOtherCaches().then(() => self.clients.claim()));
});

self.addEventListener("message", (event) => {
  if (event.data === CHECK_SHELL_MESSAGE) {
    event.waitUntil(checkShell());
  }
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin) {
    return;
  }
  if (PHOTO_PATH_PATTERN.test(url.pathname) && url.searchParams.has(PHOTO_VERSION_PARAM)) {
    event.respondWith(answerPhoto(request, url));
    return;
  }
  if (isSkipped(url.pathname)) {
    return;
  }
  if (request.mode === "navigate") {
    const network = fetch(request).then((response) => ({ response, copy: response.clone() }));
    event.waitUntil(network.then(({ copy }) => keepShell(copy)).catch(() => false));
    event.respondWith(answerNavigation(network.then(({ response }) => response)));
    return;
  }
  event.respondWith(answerAsset(request));
});

function isSkipped(pathname) {
  return (
    SKIPPED_PATHS.includes(pathname) ||
    SKIPPED_PREFIXES.some((prefix) => pathname.startsWith(prefix))
  );
}

async function answerNavigation(fresh) {
  try {
    return await waitAtMost(fresh, NAVIGATION_TIMEOUT_MS);
  } catch {
    const cache = await caches.open(CACHE);
    const cached = await cache.match(SHELL_URL);
    return cached ?? fresh;
  }
}

async function answerAsset(request) {
  const cache = await caches.open(CACHE);
  const cached = await cache.match(request);
  if (cached) {
    return cached;
  }
  const response = await fetch(request);
  if (response.ok && response.type === "basic") {
    await cache.put(request, response.clone());
  }
  return response;
}

// The key is the address alone, so the next staff on this phone finds the photo too.
async function answerPhoto(request, url) {
  const version = encodeURIComponent(url.searchParams.get(PHOTO_VERSION_PARAM));
  const key = `${url.pathname}?${PHOTO_VERSION_PARAM}=${version}`;
  const cache = await caches.open(PHOTO_CACHE);
  const cached = await cache.match(key);
  if (cached) {
    return cached;
  }
  const response = await waitAtMost(fetch(request), PHOTO_TIMEOUT_MS);
  if (response.ok && response.type === "basic") {
    const copy = response.clone();
    await cache
      .delete(url.pathname, { ignoreSearch: true })
      .then(() => cache.put(key, copy))
      .catch((error) => console.warn("Cannot keep a product photo", error));
  }
  return response;
}

function waitAtMost(promise, timeoutMs) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("timed out")), timeoutMs);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        clearTimeout(timer);
        reject(error);
      },
    );
  });
}

async function refreshShell() {
  const response = await fetch(SHELL_URL, { cache: "no-store" });
  return keepShell(response);
}

async function checkShell() {
  const isChanged = await refreshShell().catch(() => false);
  if (!isChanged) {
    return;
  }
  const windows = await self.clients.matchAll({ type: "window" });
  for (const client of windows) {
    client.postMessage(SHELL_UPDATED_MESSAGE);
  }
}

// The new page is stored only after every asset it names is cached, so a cached page never
// points at assets the cache lacks when the phone reloads with the computer off.
async function keepShell(response) {
  const contentType = response.headers.get("Content-Type") ?? "";
  if (!response.ok || response.type !== "basic" || !contentType.startsWith("text/html")) {
    return false;
  }
  const html = await response.text();
  const cache = await caches.open(CACHE);
  const previous = await cache.match(SHELL_URL);
  const previousHtml = previous ? await previous.text() : null;
  if (previousHtml === html) {
    return false;
  }
  const assets = listShellAssets(html);
  await cacheMissingAssets(cache, assets);
  await cache.put(SHELL_URL, new Response(html, { headers: response.headers }));
  await deleteUnlistedAssets(cache, assets);
  return previousHtml !== null;
}

function listShellAssets(html) {
  const paths = [...html.matchAll(SHELL_ASSET_PATTERN)].map((match) => match[1]);
  return [...new Set(paths)].filter((path) => !isSkipped(path));
}

async function cacheMissingAssets(cache, assets) {
  const missing = [];
  for (const asset of assets) {
    if (!(await cache.match(asset))) {
      missing.push(asset);
    }
  }
  await cache.addAll(missing);
}

async function deleteUnlistedAssets(cache, assets) {
  for (const request of await cache.keys()) {
    const path = new URL(request.url).pathname;
    const isShellAsset = SHELL_ASSET_SUFFIXES.some((suffix) => path.endsWith(suffix));
    if (isShellAsset && !assets.includes(path)) {
      await cache.delete(request);
    }
  }
}

async function deleteOtherCaches() {
  for (const name of await caches.keys()) {
    if (name !== CACHE && name !== PHOTO_CACHE) {
      await caches.delete(name);
    }
  }
}

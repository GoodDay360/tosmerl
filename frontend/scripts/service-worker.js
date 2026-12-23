/*
 * TosMerl service worker template.
 * The precache URL list and build id placeholders are replaced by the Vite plugin
 * in vite.config.ts; this file is never served directly.
 */
/* global self, caches, clients, Request, Response */
const PRECACHE_URLS = __TOSMERL_PRECACHE_URLS__ // eslint-disable-line no-undef
const BUILD_ID = __TOSMERL_BUILD_ID__ // eslint-disable-line no-undef
const CACHE_PREFIX = 'tosmerl-precache-'
const CACHE_NAME = CACHE_PREFIX + BUILD_ID
const SHELL_URL = '/index.html'
const STATIC_DESTINATIONS = new Set(['script', 'style', 'image', 'font', 'manifest'])

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE_NAME)
      .then((cache) =>
        cache.addAll(PRECACHE_URLS.map((url) => new Request(url, { cache: 'reload', credentials: 'same-origin' }))),
      )
      .then(() => self.skipWaiting()),
  )
})

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys.filter((key) => key.startsWith(CACHE_PREFIX) && key !== CACHE_NAME).map((key) => caches.delete(key)),
        ),
      )
      .then(() => clients.claim()),
  )
})

async function handleNavigation(request) {
  try {
    const response = await fetch(request)
    if (response && response.ok) {
      const cache = await caches.open(CACHE_NAME)
      await cache.put(SHELL_URL, response.clone())
      return response
    }
    const cached = await caches.match(SHELL_URL)
    return cached || response
  } catch {
    const cached = await caches.match(SHELL_URL)
    if (cached) return cached
    return new Response('Offline', {
      status: 503,
      statusText: 'Service Unavailable',
      headers: { 'Content-Type': 'text/plain; charset=utf-8' },
    })
  }
}

async function handleAsset(request) {
  const cache = await caches.open(CACHE_NAME)
  const cached = await cache.match(request)
  if (cached) return cached
  try {
    const response = await fetch(request)
    if (response && response.ok && response.type === 'basic') {
      await cache.put(request, response.clone())
    }
    return response
  } catch {
    return new Response('', { status: 504, statusText: 'Gateway Timeout' })
  }
}

self.addEventListener('fetch', (event) => {
  const request = event.request
  if (request.method !== 'GET') return
  const url = new URL(request.url)
  if (url.origin !== self.location.origin) return
  if (url.pathname === '/api' || url.pathname.startsWith('/api/')) return
  if (url.pathname === '/health' || url.pathname.startsWith('/health/')) return
  if (url.pathname === '/sw.js') return
  if (request.headers.has('range')) return

  if (request.mode === 'navigate') {
    event.respondWith(handleNavigation(request))
    return
  }
  if (STATIC_DESTINATIONS.has(request.destination)) {
    event.respondWith(handleAsset(request))
  }
})

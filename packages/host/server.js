// Serves the page, a newline-delimited frame stream, and the intent door.
// A slow client misses frames. The pump does not wait for it.

import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));

/**
 * Accepts only loopback Host headers (127.0.0.1, localhost, [::1]) with an
 * optional port to block DNS rebinding attacks against the local debug server.
 * @param {string | undefined} rawHost
 * @returns {boolean}
 */
export function isLoopbackHost(rawHost) {
  if (typeof rawHost !== 'string' || rawHost.length === 0) {
    return false;
  }
  const value = rawHost.trim().toLowerCase();
  if (value.startsWith('[')) {
    const close = value.indexOf(']');
    if (close < 0) {
      return false;
    }
    const addr = value.slice(0, close + 1);
    if (addr !== '[::1]') {
      return false;
    }
    const rest = value.slice(close + 1);
    if (rest === '') {
      return true;
    }
    return /^:\d{1,5}$/.test(rest) && Number(rest.slice(1)) >= 1 && Number(rest.slice(1)) <= 65535;
  }
  const colon = value.indexOf(':');
  const hostname = colon >= 0 ? value.slice(0, colon) : value;
  if (hostname !== '127.0.0.1' && hostname !== 'localhost') {
    return false;
  }
  if (colon < 0) {
    return true;
  }
  const portText = value.slice(colon + 1);
  if (!/^\d{1,5}$/.test(portText)) {
    return false;
  }
  const port = Number(portText);
  return port >= 1 && port <= 65535;
}

/**
 * Validates Host, Origin, and Sec-Fetch-Site headers on every request so
 * cross-site webpages and DNS-rebound origins cannot read frames or inject intents.
 * @param {import('node:http').IncomingMessage} req
 * @returns {{ ok: true } | { ok: false, status: number, reason: string }}
 */
function checkRequestTrust(req) {
  const host = typeof req.headers.host === 'string' ? req.headers.host.trim() : '';
  if (!isLoopbackHost(host)) {
    return { ok: false, status: 403, reason: 'forbidden host' };
  }

  const fetchSite = req.headers['sec-fetch-site'];
  if (fetchSite !== undefined) {
    const siteValue = Array.isArray(fetchSite) ? fetchSite[0] : fetchSite;
    const normalized = String(siteValue).trim().toLowerCase();
    if (normalized !== 'same-origin' && normalized !== 'none') {
      return { ok: false, status: 403, reason: 'cross-site request blocked' };
    }
  }

  const origin = req.headers.origin;
  if (origin !== undefined) {
    const originValue = Array.isArray(origin) ? origin[0] : origin;
    if (typeof originValue !== 'string' || originValue === '' || originValue === 'null') {
      return { ok: false, status: 403, reason: 'forbidden origin' };
    }
    /** @type {URL} */
    let parsed;
    try {
      parsed = new URL(originValue);
    } catch {
      return { ok: false, status: 403, reason: 'forbidden origin' };
    }
    if (parsed.protocol !== 'http:' || !isLoopbackHost(parsed.host) || parsed.host.toLowerCase() !== host.toLowerCase()) {
      return { ok: false, status: 403, reason: 'forbidden origin' };
    }
  }

  return { ok: true };
}

/**
 * @param {string | string[] | undefined} rawContentType
 * @returns {boolean}
 */
function isJsonContentType(rawContentType) {
  if (typeof rawContentType !== 'string') {
    return false;
  }
  const mediaType = rawContentType.split(';')[0].trim().toLowerCase();
  return mediaType === 'application/json';
}

/**
 * @param {ReturnType<import('./session.js').createSession>} session
 */
export function createHostServer(session) {
  /** @type {Set<import('node:http').ServerResponse>} */
  const clients = new Set();

  session.watch((frame) => {
    const line = JSON.stringify(session.frameRecord(frame)) + '\n';
    for (const res of clients) {
      if (res.destroyed || res.writableEnded) {
        clients.delete(res);
        continue;
      }
      if (res.writableNeedDrain) {
        continue;
      }
      res.write(line);
    }
  });

  return createServer((req, res) => {
    res.setHeader('x-content-type-options', 'nosniff');
    res.setHeader('x-frame-options', 'DENY');
    res.setHeader('referrer-policy', 'no-referrer');

    const trust = checkRequestTrust(req);
    if (!trust.ok) {
      res.writeHead(trust.status, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ admitted: false, reason: trust.reason }));
      return;
    }

    const url = req.url || '/';
    if (req.method === 'GET' && (url === '/' || url === '/index.html')) {
      res.setHeader('content-type', 'text/html; charset=utf-8');
      res.setHeader('cache-control', 'no-store');
      res.end(readFileSync(join(here, 'page.html')));
      return;
    }
    if (req.method === 'GET' && url === '/view.js') {
      res.setHeader('content-type', 'text/javascript; charset=utf-8');
      res.setHeader('cache-control', 'no-store');
      res.end(readFileSync(join(here, 'view.js')));
      return;
    }
    if (req.method === 'GET' && url === '/frames') {
      res.writeHead(200, {
        'content-type': 'application/x-ndjson; charset=utf-8',
        'cache-control': 'no-cache',
      });
      res.write(JSON.stringify(session.worldRecord()) + '\n');
      res.write(JSON.stringify(session.frameRecord(session.frame())) + '\n');
      clients.add(res);
      res.on('close', () => clients.delete(res));
      return;
    }
    if (req.method === 'POST' && url === '/intent') {
      if (!isJsonContentType(req.headers['content-type'])) {
        res.writeHead(415, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ admitted: false, reason: 'content-type must be application/json' }));
        return;
      }
      /** @type {Buffer[]} */
      const chunks = [];
      let size = 0;
      req.on('data', (chunk) => {
        size = size + chunk.length;
        if (size > 4096) {
          res.writeHead(413);
          res.end();
          req.destroy();
          return;
        }
        chunks.push(chunk);
      });
      req.on('end', () => {
        if (res.writableEnded) {
          return;
        }
        /** @type {object} */
        let body;
        try {
          body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        } catch {
          res.writeHead(400, { 'content-type': 'application/json' });
          res.end(JSON.stringify({ admitted: false, reason: 'not json' }));
          return;
        }
        const result = session.intent(body);
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify(result));
      });
      return;
    }
    res.writeHead(404);
    res.end();
  });
}

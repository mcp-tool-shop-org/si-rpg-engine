import { test } from 'node:test';
import assert from 'node:assert/strict';
import { request as httpRequest } from 'node:http';
import { readFileSync } from 'node:fs';
import { blendBody, canvasToWorld, fit, groundTarget, projectionAxes, projectedOutline, projectedSpan, worldToCanvas } from './view.js';
import { createSession, startPump } from './session.js';
import { createMemory } from '../tick/memory.js';
import { loadIntentRules } from '../tick/predicates.js';
import { createTick } from '../tick/tick.js';
import { createWorld } from '../tick/world.js';
import { loadScene } from '../tick/scene.js';
import { createHostServer, isLoopbackHost } from './server.js';

test('the blend cuts a jump and slides an ordinary step', () => {
  const dt = 1 / 64;
  const slide = blendBody({ x: 1, y: 1 }, { x: 1 + dt, y: 1, vx: 1, vy: 0 }, 0.5, dt);
  assert.equal(slide.cut, false);
  assert.ok(Math.abs(slide.x - (1 + dt / 2)) < 1e-9);
  const cut = blendBody({ x: 1, y: 1 }, { x: 3, y: 1, vx: 0, vy: 0 }, 0.5, dt);
  assert.equal(cut.cut, true);
  assert.equal(cut.x, 3);
  const first = blendBody(null, { x: 1, y: 1, vx: 0, vy: 0 }, 0, dt);
  assert.equal(first.cut, true);
});

test('a key names the axis the debug view looks along', () => {
  assert.equal(projectionAxes('z').label, 'x-y, looking along z');
  assert.equal(projectionAxes('x').label, 'z-y, looking along x');
  assert.equal(projectionAxes('y').label, 'x-z, looking along y');
  const body = { x: 1, y: 2, z: 3, hx: 0.25, hy: 0.5, hz: 0.1 };
  const side = projectedSpan('z', body, true);
  assert.equal(side.h0, 0.75);
  assert.equal(side.v0, 1.5);
  const top = projectedSpan('y', body, true);
  assert.equal(top.v0, 2.9);
  const yaw = Math.SQRT1_2;
  const turned = projectedOutline('y', { x: 0, y: 0, z: 0, hx: 0.4, hy: 0.2, hz: 0.1, qx: 0, qy: yaw, qz: 0, qw: yaw });
  const width = Math.max(...turned.map((point) => point.h)) - Math.min(...turned.map((point) => point.h));
  assert.ok(Math.abs(width - 0.2) < 1e-9, 'a quarter turn about y swaps the ground extents');
  const actor = { x: 1, z: 0 };
  assert.deepEqual(groundTarget('z', 2.5, 4, actor), { x: 2.5, z: 0 });
  assert.deepEqual(groundTarget('y', 2.5, 1.25, actor), { x: 2.5, z: 1.25 });
  assert.deepEqual(groundTarget('x', 1.25, 4, actor), { x: 1, z: 1.25 });
  const page = readFileSync(new URL('./page.html', import.meta.url), 'utf8');
  assert.match(page, /projection: x-y, looking along z/);
  assert.match(page, /event\.key === 'x'/);
  assert.match(page, /projectedOutline/);
});

test('canvas coordinates round-trip inside the room', () => {
  const view = fit(600, 400);
  const canvas = worldToCanvas(view, 1, 1);
  const world = canvasToWorld(view, canvas.x, canvas.y);
  assert.ok(Math.abs(world.x - 1) < 1e-9);
  assert.ok(Math.abs(world.y - 1) < 1e-9);
});

test('an intent is stamped with the newest hash, and a second one waits', () => {
  const session = createSession();
  const stale = session.frame().hash;
  session.advance();
  session.advance();
  const admitted = session.intent({
    verb: 'move',
    actor: 'walker',
    target: { x: 2, z: 0 },
    frameHash: stale,
  });
  assert.equal(admitted.admitted, true);
  assert.equal(admitted.hash, session.frame().hash);
  assert.notEqual(admitted.hash, stale);
  assert.equal(session.log()[0].hash, session.frame().hash);
  const again = session.intent({ direction: 'right', actor: 'walker' });
  assert.equal(again.admitted, false);
  assert.match(/** @type {{ reason: string }} */ (again).reason, /quanta remain/);
  session.advance();
  assert.equal(session.idle(), false);
});

test('a direction is taken from the newest body, and the pump fires once per tick', () => {
  const session = createSession();
  for (let i = 0; i < 20; i = i + 1) {
    session.advance();
  }
  const body = session.frame().bodies[0];
  const admitted = session.intent({ direction: 'right' });
  assert.equal(admitted.admitted, true);
  const target = session.log()[0].proposal;
  assert.equal(target.kind, 'intent');
  if (target.kind === 'intent' && 'x' in target.target) {
    assert.ok(Math.abs(target.target.x - (body.x + 1)) < 1e-9);
    assert.ok(Math.abs(target.target.z - body.z) < 1e-9);
  }
  /** @type {Array<() => void>} */
  const fires = [];
  const pump = startPump(session, {
    every(_ms, fn) {
      fires.push(fn);
      return 1;
    },
    cancel() {},
  });
  const before = session.frame().tick;
  fires[0]();
  assert.equal(session.frame().tick, before + 1);
  pump.stop();
});

test('up and down are refused, and a ground click is a target', () => {
  const session = createSession();
  const x = session.frame().bodies[0].x;
  const up = session.intent({ direction: 'up' });
  assert.equal(up.admitted, false);
  assert.match(/** @type {{ reason: string }} */ (up).reason, /no vertical/);
  const down = session.intent({ direction: 'down' });
  assert.equal(down.admitted, false);
  assert.equal(session.log().length, 0);
  assert.equal(session.frame().bodies[0].x, x);
  const click = session.intent({ verb: 'move', actor: 'walker', target: { x: 2, z: 0.5 } });
  assert.equal(click.admitted, true);
  const proposal = session.log()[0].proposal;
  assert.equal(proposal.kind, 'intent');
  if (proposal.kind === 'intent' && 'x' in proposal.target) {
    assert.equal(proposal.target.x, 2);
    assert.equal(proposal.target.z, 0.5);
  }
  const oldShape = session.intent({ verb: 'move', actor: 'walker', target: { x: 2, y: 2 } });
  assert.equal(oldShape.admitted, false);
});

test('the page stream is a world line, then frames, and a posted intent is admitted', async () => {
  const session = createSession();
  const server = createHostServer(session);
  await new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve(undefined));
  });
  const address = server.address();
  const port = address && typeof address === 'object' ? address.port : 0;
  const frames = await fetch('http://127.0.0.1:' + port + '/frames');
  if (!frames.body) {
    throw new Error('frame stream has no body');
  }
  const reader = frames.body.getReader();
  const decoder = new TextDecoder();
  let text = '';
  while (text.split('\n').filter((line) => line.length > 0).length < 2) {
    const chunk = await reader.read();
    text += decoder.decode(chunk.value, { stream: true });
  }
  const lines = text.split('\n').filter((line) => line.length > 0);
  const world = JSON.parse(lines[0]);
  const frame = JSON.parse(lines[1]);
  assert.equal(world.kind, 'world');
  assert.equal(world.version, 1);
  assert.equal(world.colliders.length, 3);
  assert.equal(frame.kind, 'frame');
  assert.equal(frame.tick, 0);
  assert.equal(frame.bodies[0].id, 'walker');
  const posted = await fetch('http://127.0.0.1:' + port + '/intent', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ verb: 'move', actor: 'walker', target: { x: 2, z: 0 }, frameHash: 'displayed' }),
  });
  const result = await posted.json();
  assert.equal(result.admitted, true);
  assert.equal(result.hash, frame.hash);
  const page = readFileSync(new URL('./page.html', import.meta.url), 'utf8');
  assert.equal(page.includes('node:fs'), false);
  assert.equal(page.includes('packages/tick'), false);
  await reader.cancel();
  await new Promise((resolve) => server.close(resolve));
});

test('P pushes the nearest body on the newest frame', () => {
  const loaded = loadScene('worlds/crate-and-door.json');
  assert.equal(loaded.ok, true);
  if (!loaded.ok) {
    return;
  }
  const session = createSession(loaded.scene);
  const stale = 'displayed';
  const result = session.intent({ verb: 'push', actor: 'walker', frameHash: stale });
  assert.equal(result.admitted, true);
  assert.equal(result.hash, session.frame().hash);
  assert.notEqual(result.hash, stale);
  const proposal = session.log()[0].proposal;
  assert.equal(proposal.kind, 'intent');
  if (proposal.kind === 'intent' && 'body' in proposal.target) {
    assert.equal(proposal.target.body, 'crate');
  }
  const world = session.worldRecord();
  assert.ok(world.goal);
  assert.equal(world.goal.minX, 3.3);
});

test('the door tick is sticky: a frame drawn late still names the tick the sim reached it', () => {
  const loaded = loadScene('worlds/crate-and-door.json');
  assert.equal(loaded.ok, true);
  if (!loaded.ok) {
    return;
  }
  const session = createSession(loaded.scene, 'reference');
  for (let i = 0; i < 200; i = i + 1) {
    session.advance();
  }
  const pushed = session.intent({ verb: 'move', actor: 'walker', target: { x: 3.6, z: 0 }, frameHash: session.frame().hash });
  assert.equal(pushed.admitted, true);
  let first = null;
  for (let i = 0; i < 600 && first === null; i = i + 1) {
    const frame = session.advance();
    first = session.doorTick(frame);
  }
  assert.ok(first !== null, 'the walker reached the door');
  for (let i = 0; i < 50; i = i + 1) {
    session.advance();
  }
  assert.equal(session.frameRecord(session.frame()).door, first, 'a later frame still reports the first tick');
});

test('a host session includes the scene mesh in the same initial frame as a direct tick', () => {
  const loaded = loadScene('worlds/crate-and-door.json');
  assert.ok(loaded.ok);
  const scene = { ...loaded.scene, mesh: { positions: [0, 0, 0, 0, 0, 1, 1, 0, 0], indices: [0, 1, 2] } };
  const catalog = loadIntentRules();
  const tick = createTick({ seed: scene.seed, world: createWorld(scene, 'reference'), rules: catalog.rules,
    retired: catalog.retired, memory: createMemory() });
  assert.equal(createSession(scene, 'reference').frame().hash, tick.frame().hash);
  assert.notEqual(createSession(loaded.scene, 'reference').frame().hash, tick.frame().hash);
});

/**
 * Send a raw HTTP request with explicit Host/Origin/Sec-Fetch-Site/Content-Type headers.
 * @param {number} port
 * @param {{ method: string, path: string, headers?: Record<string, string>, body?: string }} opts
 * @returns {Promise<{ status: number, body: string, headers: import('node:http').IncomingHttpHeaders }>}
 */
function rawRequest(port, opts) {
  return new Promise((resolve, reject) => {
    const req = httpRequest(
      {
        host: '127.0.0.1',
        port,
        method: opts.method,
        path: opts.path,
        headers: opts.headers,
      },
      (res) => {
        /** @type {Buffer[]} */
        const chunks = [];
        res.on('data', (chunk) => chunks.push(chunk));
        res.on('end', () => {
          resolve({
            status: res.statusCode ?? 0,
            body: Buffer.concat(chunks).toString('utf8'),
            headers: res.headers,
          });
        });
      },
    );
    req.on('error', reject);
    if (opts.body !== undefined) {
      req.write(opts.body);
    }
    req.end();
  });
}

test('isLoopbackHost accepts only loopback hosts with valid optional ports', () => {
  assert.equal(isLoopbackHost('127.0.0.1'), true);
  assert.equal(isLoopbackHost('127.0.0.1:4173'), true);
  assert.equal(isLoopbackHost('localhost:4173'), true);
  assert.equal(isLoopbackHost('[::1]:4173'), true);
  assert.equal(isLoopbackHost('[::1]'), true);
  assert.equal(isLoopbackHost('evil.example:4173'), false);
  assert.equal(isLoopbackHost('127.0.0.1.evil.example:4173'), false);
  assert.equal(isLoopbackHost('127.0.0.1:99999'), false);
  assert.equal(isLoopbackHost(''), false);
  assert.equal(isLoopbackHost(undefined), false);
});

test('host server blocks DNS rebinding, cross-site CSRF, and non-JSON POST /intent requests', async () => {
  const session = createSession();
  const server = createHostServer(session);
  await new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve(undefined));
  });
  const address = server.address();
  const port = address && typeof address === 'object' ? address.port : 0;
  const intentPayload = JSON.stringify({ verb: 'move', actor: 'walker', target: { x: 2, z: 0 } });

  try {
    // 1. DNS rebinding via non-loopback Host header is blocked on /frames and /intent
    const rebindFrames = await rawRequest(port, {
      method: 'GET',
      path: '/frames',
      headers: { host: 'attacker.example:' + port },
    });
    assert.equal(rebindFrames.status, 403);
    assert.equal(rebindFrames.headers['x-content-type-options'], 'nosniff');
    assert.equal(rebindFrames.headers['x-frame-options'], 'DENY');

    const rebindIntent = await rawRequest(port, {
      method: 'POST',
      path: '/intent',
      headers: { host: 'attacker.example:' + port, 'content-type': 'application/json' },
      body: intentPayload,
    });
    assert.equal(rebindIntent.status, 403);

    // 2. Cross-site Origin / null Origin / mismatched port Origin are blocked
    for (const badOrigin of ['https://evil.example', 'null', 'http://127.0.0.1:9999']) {
      const res = await rawRequest(port, {
        method: 'POST',
        path: '/intent',
        headers: {
          host: '127.0.0.1:' + port,
          origin: badOrigin,
          'content-type': 'application/json',
        },
        body: intentPayload,
      });
      assert.equal(res.status, 403, 'expected 403 for Origin: ' + badOrigin);
    }

    // 3. Cross-site Sec-Fetch-Site is blocked
    for (const badSite of ['cross-site', 'same-site']) {
      const res = await rawRequest(port, {
        method: 'POST',
        path: '/intent',
        headers: {
          host: '127.0.0.1:' + port,
          'sec-fetch-site': badSite,
          'content-type': 'application/json',
        },
        body: intentPayload,
      });
      assert.equal(res.status, 403, 'expected 403 for Sec-Fetch-Site: ' + badSite);
    }

    // 4. Non-JSON Content-Type (simple-request CSRF) is blocked with 415
    for (const badCt of ['text/plain', 'application/x-www-form-urlencoded']) {
      const res = await rawRequest(port, {
        method: 'POST',
        path: '/intent',
        headers: {
          host: '127.0.0.1:' + port,
          'content-type': badCt,
        },
        body: intentPayload,
      });
      assert.equal(res.status, 415, 'expected 415 for Content-Type: ' + badCt);
    }

    // Zero intents were admitted by any rejected request
    assert.equal(session.log().length, 0);

    // 5. Same-origin loopback browser POST with application/json succeeds
    const ok = await rawRequest(port, {
      method: 'POST',
      path: '/intent',
      headers: {
        host: '127.0.0.1:' + port,
        origin: 'http://127.0.0.1:' + port,
        'sec-fetch-site': 'same-origin',
        'content-type': 'application/json; charset=utf-8',
      },
      body: intentPayload,
    });
    assert.equal(ok.status, 200);
    assert.equal(JSON.parse(ok.body).admitted, true);
    assert.equal(session.log().length, 1);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
});

test('debug host page and docs stylesheet provide semantic landmarks, keyboard controls, live regions, and light-theme contrast', () => {
  const page = readFileSync(new URL('./page.html', import.meta.url), 'utf8');
  assert.match(page, /<header>/);
  assert.match(page, /<h1>/);
  assert.match(page, /<main\b/);
  assert.match(page, /role="toolbar"/);
  assert.match(page, /id="run-verb"/);
  assert.match(page, /<canvas id="room"[^>]*tabindex="0"[^>]*aria-label=/);
  assert.match(page, /id="status"[^>]*aria-live="polite"/);
  assert.match(page, /id="projection"[^>]*aria-live="polite"/);
  assert.match(page, /id="reason"[^>]*role="alert"[^>]*aria-live="assertive"/);
  assert.match(page, /isShortcutScopedOut/);
  assert.match(page, /:focus-visible/);

  const css = readFileSync(new URL('../../site/src/styles/starlight-custom.css', import.meta.url), 'utf8');
  assert.match(css, /:root\[data-theme='light'\]/);
  assert.match(css, /--sl-color-accent-high:\s*#1e3a8a/);
  assert.match(css, /:focus-visible/);
});

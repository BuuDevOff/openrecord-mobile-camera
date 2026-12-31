// The plugin with a real browser in place of a phone. No camera of the
// computer is opened: Chrome makes up a picture and a sound, or a canvas that
// holds the time it was drawn stands for the camera.
//
//   cargo build --release --bin mobile-camera --example host
//   PUPPETEER=<folder of puppeteer-core> CHROME=<chrome> BUILT=target/release \
//     node tests/browser.mjs [measure]
//
// The plugin listens on this computer only (127.0.0.1), as for a USB cable.

import { spawn } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import assert from "node:assert/strict";

const { PUPPETEER, CHROME, BUILT = "target/release", SHOTS } = process.env;
const entry = createRequire(import.meta.url).resolve(resolve(PUPPETEER));
const { default: puppeteer } = await import(pathToFileURL(entry));
const end = process.platform === "win32" ? ".exe" : "";
const folder = mkdtempSync(join(tmpdir(), "or-mobile-"));
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const cable = "address=127.0.0.1";

// ---- The plugin, in the hands of examples/host.rs ----

const host = spawn(resolve(BUILT, `examples/host${end}`), [resolve(BUILT, `mobile-camera${end}`), join(folder, "data")]);
host.stderr.pipe(process.stderr);
const seen = { code: null, pid: null, last: {}, saved: 0 };
createInterface({ input: host.stdout }).on("line", (line) => {
  const said = JSON.parse(line);
  if ("fps" in said) seen.last = said;
  if (said.saved) seen.saved += 1;
  Object.assign(seen, said.code && { code: said.code }, said.pid && { pid: said.pid }, "ended" in said && { ended: said.ended });
});
const tell = (line) => host.stdin.write(`${line}\n`);

async function until(what, done, patience = 40000) {
  const start = Date.now();
  for (;;) {
    const value = await done();
    if (value) return value;
    if (Date.now() - start > patience) throw new Error(`${what} never came: ${JSON.stringify(seen)}`);
    await sleep(50);
  }
}
const second = async (what, done, patience) => {
  seen.last = {};
  await until(what, () => "fps" in seen.last && done(seen.last), patience);
  return seen.last;
};
const shot = async (name) => {
  if (!SHOTS) return;
  mkdirSync(SHOTS, { recursive: true });
  const before = seen.saved;
  tell(`save ${resolve(SHOTS, name)}`);
  await until("the file", () => seen.saved > before);
};

// ---- The browser ----

const launch = (more = {}, args = []) => puppeteer.launch({
  executablePath: CHROME, headless: true, acceptInsecureCerts: true,
  args: ["--use-fake-device-for-media-stream=device-count=2,fps=30", "--use-fake-ui-for-media-stream", "--mute-audio", "--lang=en-US", ...args],
  defaultViewport: { width: 390, height: 844, deviceScaleFactor: 2, isMobile: true, hasTouch: true },
  ...more,
});

const elsewhere = [];
async function open(browser, before) {
  const page = await browser.newPage();
  page.on("pageerror", (error) => { throw error; });
  page.on("console", (line) => { if (line.type() === "error") console.log("  console:", line.text(), line.location()?.url); });
  page.on("request", (one) => { if (!/^(https:\/\/localhost:|data:|blob:)/.test(one.url())) elsewhere.push(one.url()); });
  if (before) await before(page);
  return page;
}
const stage = (page) => page.evaluate(() => document.body.dataset.stage);
const at = (page, name) => until(`the page: ${name}`, async () => (await stage(page)) === name);
const press = (page, id) => page.evaluate((id) => document.getElementById(id).click(), id);
const begin = async (page) => {
  await until("the button", () => page.evaluate(() => !document.getElementById("go").disabled));
  await press(page, "go");
  await at(page, "live");
};

/** In the page: a camera that is a canvas with the time drawn in it. */
function timedCamera() {
  navigator.mediaDevices.getUserMedia = async ({ video }) => {
    const canvas = document.createElement("canvas");
    canvas.width = video.width.ideal;
    canvas.height = video.height.ideal;
    const paint = canvas.getContext("2d");
    const stream = canvas.captureStream(video.frameRate.ideal);
    const side = canvas.width / 40;
    let n = 0;
    const draw = () => {
      n += 1;
      const sky = paint.createLinearGradient(0, 0, canvas.width, canvas.height);
      sky.addColorStop(0, `hsl(${n % 360} 60% 45%)`);
      sky.addColorStop(1, "#201040");
      paint.fillStyle = sky;
      paint.fillRect(0, 0, canvas.width, canvas.height);
      for (let i = 0; i < 60; i += 1) {
        paint.fillStyle = `hsl(${i * 6} 80% 60%)`;
        paint.fillRect(((i * 97 + n * (1 + i % 7)) % canvas.width), 120 + ((i * 53) % (canvas.height - 200)), 60, 60);
      }
      const bits = (0b1010n << 36n) | (BigInt(Date.now()) & 0xfffffffffn);
      for (let i = 0; i < 40; i += 1) {
        paint.fillStyle = (bits >> BigInt(39 - i)) & 1n ? "#fff" : "#000";
        paint.fillRect(i * side, 0, side + 1, side * 2);
      }
      if (stream.getVideoTracks()[0].readyState === "live") requestAnimationFrame(draw);
    };
    draw();
    return stream;
  };
}

// ---- What is checked ----

async function warning() {
  const browser = await launch({ acceptInsecureCerts: false });
  const page = await open(browser);
  await page.goto(seen.code).catch(() => {});
  // Chrome's own page about the certificate.
  await page.waitForSelector("#details-button");
  await page.evaluate(() => { document.getElementById("details-button").click(); document.getElementById("proceed-link").click(); });
  await until("the page after the warning", () => page.evaluate(() => Boolean(document.getElementById("go"))).catch(() => false));
  assert.equal(await page.evaluate(() => isSecureContext && Boolean(navigator.mediaDevices)), true);
  await begin(page);
  await second("a picture", (now) => now.fps > 8 && now.width === 1280 && now.height === 720);
  await browser.close();
  console.log("ok: past the warning of the browser, the camera opens");
}

async function whole() {
  const browser = await launch();
  const page = await open(browser);
  const code = seen.code;
  await page.goto(code);
  await at(page, "ready");
  assert.equal(await page.evaluate(() => location.hash), "", "the code left the address");
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "page-ready.png") });
  await begin(page);
  const normal = await second("H.264", (now) => now.fps > 8 && now.width === 1280);
  await until("the figures", () => page.evaluate(() => /ms$/.test(document.getElementById("figures").textContent)));
  if (SHOTS) {
    await sleep(6000);
    await page.screenshot({ path: join(SHOTS, "page-live.png") });
  }
  await shot("camera.png");
  console.log("ok: pictures", JSON.stringify(normal));

  tell(`set ${cable} turn=90 size=360 format=jpeg`);
  await second("a turned JPEG picture", (now) => now.width === 360 && now.height === 640 && now.fps > 8);
  tell(`set ${cable} size=1080`);
  await second("1080", (now) => now.width === 1920 && now.height === 1080 && now.fps > 8);
  tell(`set ${cable} fps=15`);
  await second("15 a second", (now) => now.fps >= 13 && now.fps <= 17);
  console.log("ok: turned, larger, slower, while it runs");

  tell(`set ${cable} sound=true`);
  await until("the microphone", () => page.evaluate(() => !document.getElementById("mic").hidden));
  assert.equal((await second("silence", () => true)).loudest, 0, "no sound before the button");
  await press(page, "mic");
  const heard = await second("the sound", (now) => now.loudest > 0.05 && now.sounds > 25);
  await press(page, "mic");
  await second("silence", (now) => now.loudest === 0);
  console.log("ok: sound", heard.loudest);

  tell("hide");
  await at(page, "lost");
  await assert.rejects(fetch(code.split("#")[0]), "the port is closed");
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "page-lost.png") });
  tell(`set ${cable}`);
  await at(page, "live");
  await second("pictures again", (now) => now.fps > 8);
  console.log("ok: no source, no port; it comes back by itself");

  await page.reload();
  await begin(page);
  await second("pictures after a reload", (now) => now.fps > 8);
  tell(`set ${cable} away=nothing`);
  await press(page, "go");
  await at(page, "off");
  await second("nothing", (now) => now.width === 16);
  await begin(page);
  await second("pictures after Stop", (now) => now.fps > 8);
  console.log("ok: loaded again, stopped, started");

  // The used code opens nothing; the next one belongs to another phone.
  const thief = await (await browser.createBrowserContext()).newPage();
  await thief.goto(code);
  await at(thief, "error");
  await press(page, "go");
  tell(`set ${cable}`);
  const next = await until("another code", () => seen.code !== code && seen.code);
  await shot("card-left.png");
  await begin(page);
  await second("the first phone", (now) => now.fps > 8);
  await thief.goto("about:blank");
  await thief.goto(next);
  await at(thief, "ready");
  await at(page, "error");
  assert.equal(await page.evaluate(() => Boolean(document.body.dataset.camera)), false, "its camera is off");
  await begin(thief);
  await second("the second phone", (now) => now.fps > 8);
  console.log("ok: one phone at a time, a code is good once");
  await browser.close();
  await until("the code again", () => seen.code !== next);

  // French, and a camera that is refused.
  const other = await launch();
  const french = await open(other, async (page) => {
    await page.setExtraHTTPHeaders({ "Accept-Language": "fr-FR" });
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, "languages", { get: () => ["fr-FR"] });
      navigator.mediaDevices.getUserMedia = async () => { throw new DOMException("no", "NotAllowedError"); };
    });
  });
  await french.goto(seen.code);
  await at(french, "ready");
  await press(french, "go");
  await at(french, "error");
  assert.equal(await french.evaluate(() => document.getElementById("title").textContent), "La caméra est bloquée");
  if (SHOTS) await french.screenshot({ path: join(SHOTS, "page-refused-fr.png") });
  await other.close();
  console.log("ok: in French, a refused camera is explained");
}

const processor = () => new Promise((done) => {
  const ask = process.platform === "win32"
    ? spawn("powershell", ["-NoProfile", "-Command", `$p = Get-Process -Id ${seen.pid}; [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0} {1}', $p.TotalProcessorTime.TotalSeconds, $p.PeakPagedMemorySize64)`])
    : spawn("ps", ["-o", "cputimes=,rss=", "-p", String(seen.pid)]);
  let text = "";
  ask.stdout.on("data", (part) => { text += part; });
  ask.on("close", () => { const [cpu, memory] = text.trim().split(/\s+/).map(Number); done({ cpu, memory: Math.round(memory / 1048576) }); });
});

async function measure() {
  const seconds = 10;
  for (const [size, fps, format] of [[720, 30, "auto"], [1080, 30, "auto"], [1080, 60, "auto"], [720, 30, "jpeg"], [1080, 30, "jpeg"]]) {
    tell(`set ${cable} size=${size} fps=${fps} format=${format}`);
    const browser = await launch();
    const page = await open(browser, (page) => page.evaluateOnNewDocument(timedCamera));
    await sleep(500);
    await until("a code", () => seen.code !== measure.used && seen.code);
    measure.used = seen.code;
    await page.goto(seen.code);
    await begin(page);
    await second("the time in the pictures", (now) => now.delay !== null && now.height === size);
    await sleep(2000);
    const before = await processor();
    const start = Date.now();
    const all = [];
    for (let n = 0; n < seconds; n += 1) all.push(await second("a second", () => true));
    const after = await processor();
    const mean = (key) => Math.round(all.reduce((sum, one) => sum + (one[key] ?? NaN), 0) / all.length * 10) / 10;
    const cpu = Math.round((after.cpu - before.cpu) / (Date.now() - start) * 1e5 * 10) / 10;
    console.log(JSON.stringify({
      size, fps, format, got: mean("fps"), delay: mean("delay"), delay95: mean("delay95"), answer95: mean("answer95"),
      phone: await page.evaluate(() => document.getElementById("figures").textContent),
      cpuOfOneCore: `${cpu}%`, peakMiB: after.memory,
    }));
    await browser.close();
    await second("the end", (now) => now.fps === 0);
    await sleep(4500);
  }
  tell(`set ${cable}`);
  const before = await processor();
  await sleep(10000);
  const after = await processor();
  console.log(JSON.stringify({ waiting: true, cpuOfOneCore: `${Math.round((after.cpu - before.cpu) * 100) / 10}%` }));
}

try {
  tell(`set ${cable}`);
  await until("the code", () => seen.code);
  assert.match(seen.code, /^https:\/\/localhost:\d+\/#[0-9a-f]{32}$/);
  if (SHOTS) await shot("card.png");
  if (process.argv[2] === "measure") {
    await measure();
  } else {
    const first = seen.code;
    await warning();
    await until("another code", () => seen.code !== first);
    await whole();
  }
  assert.deepEqual(elsewhere, [], "the page asks nothing of anyone else");
  tell("quit");
  await until("the end", () => "ended" in seen);
  assert.equal(seen.ended, 0);
  console.log("done");
} finally {
  host.kill();
  await sleep(200);
  rmSync(folder, { recursive: true, force: true });
}
process.exit(0);

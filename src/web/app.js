"use strict";

// The page of the phone. It opens the camera, turns each picture upright on a
// canvas, and sends it to the computer that gave the page: nowhere else.

const TEXTS = {
  en: {
    ready: "Ready", live: "Live", lost: "Searching", off: "Off", wait: "Connecting", error: "Stopped",
    start: "Start", stop: "Stop", flip: "Flip", micOn: "Sound on", micOff: "Sound off",
    readyTitle: "Connected to OpenRecord",
    readyText: "Press Start and allow the camera. The picture goes to your computer and nowhere else.",
    waitTitle: "One moment", waitText: "Connecting to your computer.",
    lostTitle: "Your computer does not answer",
    lostText: "Keep this page open: it connects again by itself. Check that both are on the same Wi-Fi and that a source shows the plugin.",
    codeTitle: "Scan the code again",
    codeText: "This code was used already, or OpenRecord was started again. A new code is shown in the source.",
    otherText: "Another phone or another page took the place of this one, or OpenRecord was started again. Scan the code shown in the source.",
    denied: "The camera is blocked", deniedText: "Allow the camera for this page in the settings of the browser, then press Start.",
    none: "No camera found", noneText: "This device has no camera that the browser can use.",
    busy: "The camera is in use", busyText: "Close the other app that uses the camera, then press Start.",
    old: "This browser cannot open the camera", oldText: "Open the page in Safari on iPhone, or in Chrome on Android.",
    failed: "The camera did not start",
    noLock: "Turn off the automatic screen lock: this browser lets the screen go dark, and the camera stops with it.",
    noMic: "The microphone is blocked: only the picture is sent.",
    tapMic: "Press the microphone to turn the sound on.",
  },
  fr: {
    ready: "Prêt", live: "En direct", lost: "Recherche", off: "Arrêté", wait: "Connexion", error: "Arrêté",
    start: "Démarrer", stop: "Arrêter", flip: "Retourner", micOn: "Son activé", micOff: "Son coupé",
    readyTitle: "Connecté à OpenRecord",
    readyText: "Appuyez sur Démarrer et autorisez la caméra. L'image va à votre ordinateur et nulle part ailleurs.",
    waitTitle: "Un instant", waitText: "Connexion à votre ordinateur.",
    lostTitle: "Votre ordinateur ne répond pas",
    lostText: "Gardez cette page ouverte : elle se reconnecte seule. Vérifiez que les deux sont sur le même Wi-Fi et qu'une source affiche le plugin.",
    codeTitle: "Scannez à nouveau le code",
    codeText: "Ce code a déjà servi, ou OpenRecord a redémarré. Un nouveau code est affiché dans la source.",
    otherText: "Un autre téléphone ou une autre page a pris la place de celle-ci, ou OpenRecord a redémarré. Scannez le code affiché dans la source.",
    denied: "La caméra est bloquée", deniedText: "Autorisez la caméra pour cette page dans les réglages du navigateur, puis appuyez sur Démarrer.",
    none: "Aucune caméra", noneText: "Cet appareil n'a pas de caméra utilisable par le navigateur.",
    busy: "La caméra est occupée", busyText: "Fermez l'autre application qui utilise la caméra, puis appuyez sur Démarrer.",
    old: "Ce navigateur ne peut pas ouvrir la caméra", oldText: "Ouvrez la page dans Safari sur iPhone, ou dans Chrome sur Android.",
    failed: "La caméra n'a pas démarré",
    noLock: "Désactivez le verrouillage automatique : ce navigateur laisse l'écran s'éteindre, et la caméra s'arrête avec lui.",
    noMic: "Le microphone est bloqué : seule l'image est envoyée.",
    tapMic: "Appuyez sur le microphone pour activer le son.",
  },
};
const french = (navigator.languages || [navigator.language]).find((l) => /^(fr|en)/i.test(l));
const language = /^fr/i.test(french || "") ? "fr" : "en";
const T = TEXTS[language];
document.documentElement.lang = language;

const $ = (id) => document.getElementById(id);
const [video, go, flip, mic, tip] = ["video", "go", "flip", "mic", "tip"].map($);
const label = (button, text) => { button.querySelector("span").textContent = text; };
const sleep = (ms) => new Promise((done) => { setTimeout(done, ms); });

function stage(name, title, text) {
  document.body.dataset.stage = name;
  $("state").textContent = T[name];
  if (title) {
    $("title").textContent = title;
    $("text").textContent = text || "";
  }
}

function hint(text) {
  tip.textContent = text || "";
  tip.hidden = !text;
}

// ---- The computer ----

const KEPT = "openrecord-mobile-camera";
let token = null;
try { token = localStorage.getItem(KEPT); } catch { /* A private page keeps nothing. */ }
let run = null;
let turn = 0;
let told = null;
let camera = "back";
/** Milliseconds from this page's clock to the computer's. */
let offset = 0;
let clocks = [];
let looping = false;

async function ask(path, headers, body, patience) {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), patience);
  try {
    const answer = await fetch(path, {
      method: "POST", headers, body, signal: stop.signal, cache: "no-store", credentials: "omit",
    });
    return { status: answer.status, body: await answer.json() };
  } finally {
    clearTimeout(timer);
  }
}

/** Join with the code of the address, or with what this phone was given. */
async function join() {
  const code = location.hash.slice(1) || null;
  if (!code && !token) return false;
  const { status, body } = await ask("/hello", {}, JSON.stringify({ code, token }), 8000);
  if (status !== 200) return false;
  token = body.token;
  run = body.run;
  turn = 0;
  clocks = [];
  try { localStorage.setItem(KEPT, token); } catch { /* As above. */ }
  // The code is of no more use: it stays neither in the address nor in the
  // history.
  history.replaceState(null, "", "/");
  follow(body.told);
  return true;
}

/** Tell the two clocks apart, by the quickest of the last answers. */
function tell(sent, got, body) {
  const away = got - sent - (body.sent - body.got);
  clocks.push({ away, offset: ((body.got - sent) + (body.sent - got)) / 2 });
  if (clocks.length > 40) clocks.shift();
  offset = clocks.reduce((best, one) => (one.away < best.away ? one : best)).offset;
}

// ---- What waits to be sent ----

let records = [];
let picture = null;
let bytes = 0;
let wake = null;
const counts = { sent: 0, since: 0, fps: 0 };

function record(kind, flags, extra, at, data) {
  const head = new DataView(new ArrayBuffer(16));
  head.setUint8(0, kind);
  head.setUint8(1, flags);
  head.setUint16(2, extra, true);
  head.setUint32(4, data.byteLength ?? data.size, true);
  head.setFloat64(8, at === null ? 0 : at + offset, true);
  return [head.buffer, data];
}

function push(kind, flags, extra, at, data) {
  const parts = record(kind, flags, extra, at, data);
  if (kind === 1) {
    // A JPEG picture not sent yet gives its place to the newer one.
    picture = parts;
  } else {
    records.push(...parts);
    bytes += data.byteLength;
  }
  if (kind !== 3) wake?.();
}

function forget() {
  records = [];
  picture = null;
  bytes = 0;
}

/** Something to send, or a second of nothing. */
async function waiting() {
  if (picture || records.length) return;
  let timer;
  await new Promise((done) => {
    wake = done;
    timer = setTimeout(done, stream ? 1000 / (told.wanted.fps || 30) + 15 : 1000);
  });
  clearTimeout(timer);
  wake = null;
}

/** Send, one request at a time, until the page is told to stop. */
async function loop() {
  if (looping) return;
  looping = true;
  let failures = 0;
  while (run) {
    const mine = run;
    if (turn > 0) await waiting();
    if (run !== mine) continue;
    const body = new Blob(picture ? [...records, ...picture] : records);
    if (picture) counts.sent += 1;
    forget();
    turn += 1;
    const sent = performance.now();
    let answer;
    try {
      answer = await ask("/feed", { "X-Run": mine, "X-Turn": String(turn) }, body, 5000);
    } catch {
      // What was on its way is lost: the next H.264 picture has to be whole.
      failures += 1;
      video2.restart();
      stage("lost", T.lostTitle, T.lostText);
      figures();
      await sleep(Math.min(3000, 250 * 2 ** failures));
      forget();
      continue;
    }
    if (run !== mine) continue;
    if (answer.status !== 200) {
      await close();
      stage("error", T.codeTitle, T.otherText);
      go.disabled = !token;
      break;
    }
    if (failures) {
      failures = 0;
      clocks = [];
    }
    tell(sent, performance.now(), answer.body);
    if (stream) stage("live"); else stage("ready", T.readyTitle, T.readyText);
    follow(answer.body.told);
    figures();
  }
  looping = false;
}

/** Do what OpenRecord asks for. What it says last goes before what was
 * pressed here. */
function follow(now) {
  const before = told?.wanted;
  const wanted = now.wanted;
  told = now;
  if (now.key) video2.restart();
  if (!before || before.camera !== wanted.camera) camera = wanted.camera;
  mic.hidden = !wanted.sound;
  if (!wanted.sound) sound.close();
  if (!before || !stream) return;
  const same = ["camera", "long", "short", "fps"].every((key) => before[key] === wanted[key]);
  if (!same) reopen();
  if (wanted.sound && !before.sound) hint(T.tapMic);
}

function figures() {
  const now = performance.now();
  if (now - counts.since >= 1000) {
    counts.fps = Math.round((counts.sent * 1000) / (now - counts.since));
    counts.sent = 0;
    counts.since = now;
  }
  const delay = told?.delay;
  const live = stream && document.body.dataset.stage === "live" && canvas.width > 1;
  $("figures").textContent = live
    ? `${canvas.width} x ${canvas.height} · ${counts.fps} fps${delay == null ? "" : ` · ${Math.round(delay)} ms`}`
    : "";
}

// ---- The pictures ----

const canvas = document.createElement("canvas");
canvas.width = 1;
canvas.height = 1;
const paint = canvas.getContext("2d", { alpha: false, desynchronized: true });
const JPEG_QUALITY = [0.6, 0.8, 0.92];
const BITS_PER_PIXEL = [0.08, 0.16, 0.3];

/** The H.264 encoder of the phone, when the browser gives one. */
const video2 = {
  encoder: null,
  made: "",
  key: true,
  /** Sizes this browser refused. */
  refused: new Set(),
  /** When the pictures the encoder has not given back were handed over. */
  inside: [],
  emptying: false,
  emptied: 0,

  restart() { this.key = true; },

  close() {
    if (this.encoder && this.encoder.state !== "closed") this.encoder.close();
    this.encoder = null;
    this.made = "";
    this.inside = [];
    this.emptying = false;
  },

  config(width, height) {
    const { fps, quality } = told.wanted;
    const large = width * height * fps > 1920 * 1088 * 30;
    const middle = width * height * fps > 1280 * 720 * 30;
    return {
      // Constrained baseline: no picture needs a later one.
      codec: `avc1.42E0${large ? "2A" : middle ? "28" : "1F"}`,
      width,
      height,
      bitrate: Math.round(width * height * fps * BITS_PER_PIXEL[quality]),
      framerate: fps,
      latencyMode: "realtime",
      avc: { format: "annexb" },
    };
  },

  /** Whether the encoder takes the next picture. */
  async ready() {
    const { fps, quality, h264 } = told.wanted;
    const size = `${canvas.width}x${canvas.height}@${fps}/${quality}`;
    if (!h264 || !("VideoEncoder" in window) || !("VideoFrame" in window) || this.refused.has(size)) {
      this.close();
      return false;
    }
    if (this.made === size && this.encoder?.state === "configured") return true;
    this.close();
    const config = this.config(canvas.width, canvas.height);
    try {
      const { supported } = await VideoEncoder.isConfigSupported(config);
      if (!supported) throw new Error("not supported");
      let flags = 0;
      const encoder = new VideoEncoder({
        output: (chunk, about) => {
          const space = about?.decoderConfig?.colorSpace;
          if (space) {
            const bt601 = space.matrix === "smpte170m" || space.matrix === "bt470bg";
            flags = (space.fullRange ? 2 : 0) | (bt601 ? 4 : 0);
          }
          const data = new Uint8Array(chunk.byteLength);
          chunk.copyTo(data);
          this.inside.shift();
          counts.sent += 1;
          push(2, flags | (chunk.type === "key" ? 1 : 0), 0, chunk.timestamp / 1000, data);
        },
        error: () => {
          this.refused.add(size);
          this.close();
        },
      });
      encoder.configure(config);
      this.encoder = encoder;
      this.made = size;
      this.key = true;
      return true;
    } catch {
      this.refused.add(size);
      return false;
    }
  },

  /** Whether the encoder is late, and is to be given nothing now. After a
   * jam some keep a few pictures for good and give one back for each new one:
   * they are emptied, which takes a key picture. */
  held(now) {
    if (this.emptying) return true;
    if (this.inside.length < 2 || now - this.inside[0] < 150) return false;
    // Emptied a moment ago: it is only slow. Fewer pictures, then.
    if (now - this.emptied < 2000) return this.inside.length > 3;
    const { encoder } = this;
    this.emptying = true;
    encoder.flush().catch(() => {}).then(() => {
      if (this.encoder !== encoder) return;
      this.emptying = false;
      this.emptied = performance.now();
      this.inside = [];
      this.key = true;
    });
    return true;
  },

  encode(at) {
    // Behind, or the network is: leave this picture out, before it is encoded.
    // A tenth of a second may wait, no more.
    const most = this.config(canvas.width, canvas.height).bitrate / 80;
    if (this.encoder.encodeQueueSize > 2 || bytes > most) return;
    const now = performance.now();
    if (this.held(now)) return;
    const frame = new VideoFrame(canvas, { timestamp: Math.round(at * 1000) });
    try {
      this.encoder.encode(frame, { keyFrame: this.key });
      this.inside.push(now);
      this.key = false;
    } finally {
      frame.close();
    }
  },
};

let due = 0;
let drawing = false;

/** The picture of the camera, upright, turned and no larger than asked. */
function draw() {
  const { long, short, turn: angle, mirror } = told.wanted;
  const [w, h] = [video.videoWidth, video.videoHeight];
  const scale = Math.min(1, long / Math.max(w, h), short / Math.min(w, h));
  const [width, height] = [w, h].map((side) => Math.max(2, Math.round((side * scale) / 2) * 2));
  const side = angle === 90 || angle === 270;
  const [cw, ch] = side ? [height, width] : [width, height];
  if (canvas.width !== cw || canvas.height !== ch) {
    canvas.width = cw;
    canvas.height = ch;
  }
  paint.setTransform(mirror ? -1 : 1, 0, 0, 1, cw / 2, ch / 2);
  paint.rotate((angle * Math.PI) / 180);
  paint.drawImage(video, -width / 2, -height / 2, width, height);
}

async function take(at) {
  if (drawing || !stream || !video.videoWidth || document.body.dataset.stage === "lost") return;
  drawing = true;
  try {
    draw();
    if (await video2.ready()) {
      video2.encode(at);
    } else {
      const quality = JPEG_QUALITY[told.wanted.quality];
      const blob = await new Promise((done) => { canvas.toBlob(done, "image/jpeg", quality); });
      if (blob) push(1, 0, 0, at, blob);
    }
  } finally {
    drawing = false;
  }
}

function each(now, about) {
  if (!stream) return;
  next();
  const step = 1000 / told.wanted.fps;
  if (now < due - step * 0.3) return;
  due = Math.max(due + step, now);
  // When the camera took it, if the browser knows.
  const taken = about?.captureTime;
  const at = taken > 0 && now - taken >= 0 && now - taken < 1000 ? taken : performance.now();
  take(at);
}

let last = -1;
function next() {
  if (video.requestVideoFrameCallback) {
    video.requestVideoFrameCallback(each);
  } else {
    requestAnimationFrame((now) => {
      if (video.currentTime === last) {
        if (stream) next();
        return;
      }
      last = video.currentTime;
      each(now);
    });
  }
}

// ---- The camera ----

let stream = null;
let lock = null;
let opening = Promise.resolve();

async function open() {
  const { long, short, fps } = told.wanted;
  stopTracks();
  const got = await navigator.mediaDevices.getUserMedia({
    audio: false,
    video: {
      facingMode: { ideal: camera === "front" ? "user" : "environment" },
      width: { ideal: long },
      height: { ideal: short },
      frameRate: { ideal: fps },
    },
  });
  stream = got;
  const [track] = got.getVideoTracks();
  // Taken by a call or another app.
  track.addEventListener("ended", () => { if (stream === got) stop(T.busy, T.busyText); });
  video.srcObject = got;
  video.classList.toggle("front", track.getSettings().facingMode === "user");
  await video.play();
  document.body.dataset.camera = "on";
  last = -1;
  due = 0;
  next();
}

function reopen() {
  opening = opening.then(() => (stream ? open() : null)).catch((error) => stop(...reason(error)));
}

function stopTracks() {
  for (const track of stream?.getTracks() ?? []) track.stop();
  stream = null;
}

/** Turn everything off, and leave the page as it is. */
async function close() {
  run = null;
  stopTracks();
  sound.close();
  video2.close();
  forget();
  video.srcObject = null;
  delete document.body.dataset.camera;
  label(go, T.start);
  flip.hidden = true;
  figures();
  await lock?.release().catch(() => {});
  lock = null;
}

async function stop(title, text) {
  const mine = run;
  await close();
  hint();
  stage(title ? "error" : "off", title || T.readyTitle, text || T.readyText);
  if (mine) ask("/bye", { "X-Run": mine }, "", 3000).catch(() => {});
}

function reason(error) {
  switch (error?.name) {
    case "NotAllowedError": case "SecurityError": return [T.denied, T.deniedText];
    case "NotFoundError": case "OverconstrainedError": return [T.none, T.noneText];
    case "NotReadableError": case "AbortError": return [T.busy, T.busyText];
    default: return [T.failed, String(error?.message || error || "")];
  }
}

/** Keep the screen on: a phone that locks stops its camera. */
async function stayAwake() {
  if (!navigator.wakeLock) {
    hint(T.noLock);
    return;
  }
  try {
    lock = await navigator.wakeLock.request("screen");
  } catch {
    hint(T.noLock);
  }
}

// ---- The sound ----

const sound = {
  context: null,
  stream: null,

  /** Called from a press: phones start no sound without one. */
  async open() {
    if (this.context) return;
    let context;
    try {
      context = new AudioContext({ sampleRate: 48000, latencyHint: "interactive" });
      this.context = context;
      const raw = { echoCancellation: false, noiseSuppression: false, autoGainControl: false };
      const got = await navigator.mediaDevices.getUserMedia({ audio: raw });
      if (this.context !== context) {
        got.getTracks().forEach((track) => track.stop());
        return;
      }
      this.stream = got;
      await context.audioWorklet.addModule("/sound.js");
      // Without a press, a phone never answers this.
      await Promise.race([context.resume(), sleep(1500)]);
      if (context.state !== "running") {
        if (this.context === context) this.close();
        hint(T.tapMic);
        return;
      }
      const node = new AudioWorkletNode(context, "take", { numberOfOutputs: 1 });
      const rate = Math.round(context.sampleRate / 25);
      node.port.onmessage = ({ data }) => {
        // Not sent for half a second: the network is gone, and the sound old.
        if (this.context === context && records.length < 100) push(3, 0, rate, null, data);
      };
      context.createMediaStreamSource(got).connect(node);
      // Safari runs only what is connected; the node gives silence.
      node.connect(context.destination);
      hint();
    } catch {
      if (this.context === context) this.close();
      hint(T.noMic);
    }
    this.show();
  },

  close() {
    for (const track of this.stream?.getTracks() ?? []) track.stop();
    this.context?.close().catch(() => {});
    this.stream = null;
    this.context = null;
    this.show();
  },

  show() {
    mic.setAttribute("aria-pressed", String(Boolean(this.stream)));
    label(mic, this.stream ? T.micOn : T.micOff);
  },
};

// ---- The buttons ----

go.addEventListener("click", async () => {
  if (stream) {
    await stop();
    return;
  }
  go.disabled = true;
  hint();
  try {
    if (!navigator.mediaDevices?.getUserMedia) {
      stage("error", T.old, T.oldText);
      return;
    }
    if (!run) {
      const joined = await join().catch(() => null);
      if (!joined) {
        if (joined === null) stage("lost", T.lostTitle, T.lostText);
        else stage("error", T.codeTitle, T.codeText);
        return;
      }
    }
    // In the press itself, before anything that takes time.
    if (told.wanted.sound) sound.open();
    await open();
    label(go, T.stop);
    flip.hidden = false;
    loop();
    await stayAwake();
  } catch (error) {
    await stop(...reason(error));
  } finally {
    go.disabled = false;
  }
});

flip.addEventListener("click", () => {
  camera = camera === "front" ? "back" : "front";
  reopen();
});

mic.addEventListener("click", () => {
  if (sound.stream) sound.close(); else sound.open();
});

document.addEventListener("visibilitychange", async () => {
  if (document.hidden || !stream) return;
  // The lock goes with the page. A camera the phone stopped meanwhile starts
  // again.
  await stayAwake();
  if (stream?.getVideoTracks()[0]?.readyState === "ended") reopen();
  else video.play().catch(() => {});
  sound.context?.resume().catch(() => {});
});

window.addEventListener("pagehide", () => {
  if (run) fetch("/bye", { method: "POST", headers: { "X-Run": run }, keepalive: true }).catch(() => {});
});

// Scanned again with the page still open.
window.addEventListener("hashchange", () => { if (location.hash.length > 1) location.reload(); });

(async () => {
  label(go, T.start);
  label(flip, T.flip);
  sound.show();
  stage("wait", T.waitTitle, T.waitText);
  for (let wait = 500; ; wait = Math.min(4000, wait * 2)) {
    try {
      if (await join()) {
        stage("ready", T.readyTitle, T.readyText);
        go.disabled = false;
        loop();
      } else {
        stage("error", T.codeTitle, T.codeText);
      }
      return;
    } catch {
      stage("lost", T.lostTitle, T.lostText);
      await sleep(wait);
    }
  }
})();

# OR Mobile Camera

An [OpenRecord](https://openrecord.studio) plugin that makes your phone a camera
of your scene, over your own Wi-Fi. The phone needs its browser and nothing else:
scan the code shown in the source, allow the camera.

![The card of the source with its code, and the page of the phone while it sends a test picture](listing/banner.png)

- Front or back camera, 640 x 360 to 1920 x 1080, 15 to 60 frames per second.
- Rotation, mirror, three qualities.
- The sound of the phone, if you want it.
- Connects again by itself when the Wi-Fi drops or the page is loaded again.
- The delay is measured and shown on the phone.
- The page is in English and in French.

**No real phone was tried yet.** Everything was tested with Chrome on a computer
in place of the phone. See [Limits](#limits).

## Install

Needs host API 0.1.3, which OpenRecord has since 1.0.0-beta.1. It was tested with the
plugin host of the version after that one.

```sh
or plugin add https://github.com/BuuDevOff/openrecord-mobile-camera
```

The plugin is then in the Marketplace of OpenRecord. Install it, turn it on, then
in Production choose **Add source > Plugin**. The
[user guide](docs/guide.md) ([en français](docs/guide.fr.md)) goes on from there:
the warning of the browser on iPhone and Android, each setting, USB cables, and
what to do when it does not work.

## Your picture stays with you

- The picture goes from the phone to your computer, encrypted (TLS). There is no
  other server: no relay, no STUN or TURN, no script or font from elsewhere. The
  page is part of the plugin.
- The port, 47811 or one of the nine after it, is open only while a source shows
  the plugin, on one local address of the computer. OpenRecord says that a source
  is gone 10 seconds after it was last shown.
- Only local addresses are answered, and only requests of the plugin's own page.
- The code holds a secret of 128 bits, good once. The phone that used it gets
  another one, which lets it come back until OpenRecord is closed. One phone at a
  time: a new one puts the one before out.
- The plugin keeps one file, its certificate and key, in its own folder.

What this does not do: the browser cannot check a certificate nobody vouches for,
so someone who already controls your network could stand between the phone and the
computer. Use the plugin on a network you trust, not on the Wi-Fi of a café.

## How it works, and why this way

**A certificate made on the spot.** Browsers give the camera only to a page in a
secure context, so https. The plugin makes a certificate for the local address,
and the user accepts it once on the phone. The other ways:

| Way | Why not |
|---|---|
| Plain http | no browser gives the camera to it, but on the device itself |
| A certificate authority to install on the phone | no warning afterwards, but many steps in the settings, and a phone that trusts whoever has its key |
| A public name that points to the local address | no warning, but it needs a server and a name kept up by someone, and the internet for the phone |
| A page on the internet that joins the two | the same, and the picture's way is no more yours alone to see |
| An app on the phone | no warning and more control of the camera, but an app to install on each phone |

**H.264 in requests, or JPEG.** The phone encodes with WebCodecs and sends what is
ready in one https request after another; Windows decodes with its own Media
Foundation, in software. No decoder is in the package. When one side cannot, the
page sends JPEG pictures, which any browser makes. What waits is bounded: when the
network is slow, pictures are left out before they are encoded, and the delay does
not grow.

Not a WebSocket: [Safari on iPhone is reported to refuse one](https://cockpit-project.org/running/safari)
to a certificate the user accepted by hand. Not WebRTC, which loses less time to a
bad network: it needs a decoder for what arrives, a second secure channel, and
ways around browsers that hide local addresses. On a local network the gain was
not worth it for a first version.

## Measured

On one computer (Ryzen 7 7800X3D, Windows 11) that was busy with other builds, its
processor at 100 %, with Chrome on the same computer in place of the phone. A camera
made of a canvas holds the time each picture was drawn; the delay is from there to the
picture received from the plugin by a stand-in for OpenRecord that asks 60 times a
second. Wi-Fi, a phone's camera and OpenRecord's own drawing are not in it. Each line is
10 seconds. Chrome could use the graphics card of the computer to encode H.264.

| Camera, 30 a second | Delay, middle | Delay, 95th | Pictures shown a second | Processor, of one core |
|---|---|---|---|---|
| 1280 x 720, H.264 | 39 ms | 53 ms | 23.5 | 20 % |
| 1920 x 1080, H.264 | 50 ms | 62 ms | 28.2 | 40 % |
| 1280 x 720, JPEG | 38 ms | 52 ms | 27.8 | 5 % |
| 1920 x 1080, JPEG | 60 ms | 74 ms | 26.2 | 10 % |

Showing the code and waiting for a phone took 0.3 % of one core. The plugin's memory
peaked at 49 MiB.

1920 x 1080 at 60 a second was not reached there: 18 to 40 pictures a second were shown.
The same run on a computer at rest is still to be done.

## Limits

- **No real phone was tried**, neither iPhone nor Android. What the guide says of
  their warnings comes from their documentation and from reports. Heat, battery and
  Wi-Fi were not measured.
- Chrome on Windows stood for the phone, with the picture it makes up for tests.
  Past its real warning page, the camera opened.
- The tests listen on this computer only (127.0.0.1). The question of the Windows
  firewall, and a phone that comes from the network, were therefore not seen.
- No USB way was tried with a phone. The address `adb reverse` uses was, from the
  same computer.
- H.264 is decoded on Windows only. On Linux and macOS the plugin takes JPEG
  pictures. It was not run there.
- The camera stops when the phone locks or shows another app. That is the
  browser's rule.
- No zoom, focus, exposure or light: browsers offer them on some phones only.
- IPv6 is not used.
- Sound and picture are not aligned to each other. The sound is kept about 80 ms
  ahead to cover the gaps of the network.
- One phone at a time.

## Work on it

| File | What it does |
|---|---|
| [`src/plugin.rs`](src/plugin.rs) | the conversation with OpenRecord |
| [`src/server.rs`](src/server.rs) | the port, https and the requests |
| [`src/phone.rs`](src/phone.rs) | who may send, and the last picture |
| [`src/decode`](src/decode.rs) | JPEG, H.264 and colours |
| [`src/sound.rs`](src/sound.rs) | the sound, between two clocks |
| [`src/card.rs`](src/card.rs) | the card and its code |
| [`src/web`](src/web) | the page of the phone |
| [`examples/host.rs`](examples/host.rs) | stands in for OpenRecord |
| [`tests/browser.mjs`](tests/browser.mjs) | the whole, with Chrome and its made-up camera |

```sh
cargo test
cargo build --release --bin mobile-camera --example host
PUPPETEER=<folder of puppeteer-core> CHROME=<chrome> node tests/browser.mjs
```

## Licence

[MIT](LICENSE). Every crate in the program is under MIT, Apache-2.0, BSD, ISC, Zlib
or the Unicode licence.

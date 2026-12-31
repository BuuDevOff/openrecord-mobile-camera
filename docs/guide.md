# OR Mobile Camera: user guide

[Français](guide.fr.md)

## Start

1. Install the plugin in OpenRecord and turn it on.
2. In Production, choose **Add source > Plugin** and pick **OR Mobile Camera**. A
   code appears in the source.
3. Put the phone on the same Wi-Fi, or the same router, as the computer.
4. Scan the code with the camera app of the phone and open the link, in Safari on
   iPhone or in Chrome on Android.
5. The browser shows a warning. [Go past it](#the-warning-of-the-browser).
6. Press **Start** and allow the camera.

Keep the page open and in front. The page keeps the screen on when the browser
lets it; if it cannot, it says so: turn off the automatic lock of the phone.

The first time, the system of your computer may ask whether the plugin may
receive connections. On Windows, allow **private networks**. Without that the
phone waits for a page that never comes.

## The warning of the browser

A browser gives the camera only to a page that comes over https, and https needs
a certificate. Your computer has a local address and no name on the internet, so
nobody can vouch for it: the plugin makes its own certificate on your computer,
and the browser says that it does not know it.

**iPhone (Safari)**: *This Connection Is Not Private* > **Show Details** >
**visit this website** > **Visit Website**.

**Android (Chrome)**: *Your connection is not private* > **Advanced** >
**Proceed to 192.168… (unsafe)**.

The words change a little with the version. Before you continue, check that the
address is the one written on the card in OpenRecord.

The certificate is kept, so the phone finds the same one next time. The browser
still decides how long it remembers your choice: the warning can come back after
some days, or when the computer has another address.

## On the phone

| Button | |
|---|---|
| Start, Stop | turns the camera on and off |
| Flip | the other camera |
| Microphone | shown when **Sound of the phone** is on: turns the sound on and off |

At the bottom of the picture are the size, the pictures sent each second, and
the delay: from the camera to the picture being ready on your computer. The time
OpenRecord then takes to show it is not counted.

## Settings of the source

| Setting | |
|---|---|
| Camera | back or front. The Flip button changes it too: the last of the two counts |
| Resolution | 640 x 360, 1280 x 720 or 1920 x 1080. A phone that has less gives less |
| Frames per second | 15, 24, 30 or 60. Many phones give 30 in low light, or on the front camera |
| Rotation, Mirror | for a phone that stands on its side or its head |
| Quality | how much data is sent for each picture |
| Video sent as | H.264 needs a phone browser that encodes it, and Windows on the computer. Otherwise JPEG pictures are sent, which take more of the network |
| Sound of the phone | off at first. Add the plugin as an input in the audio routing of OpenRecord to hear it |
| When the phone leaves | the code, the last picture, or nothing |
| Address of this computer | leave it on Automatic, unless the phone is on another of the networks listed |

Several sources can show the plugin: they show the same phone, and the settings
of the source set last are used.

The code shows the local address of your computer. If you stream, scan it before
you go live, and choose what is shown when the phone leaves.

## One phone, one code

A code works once. The phone that used it can come back, after a cut or when its
page is loaded again, until OpenRecord is closed. When another phone scans the
new code, it takes the place of the first.

## With a USB cable

The plugin needs a network between the phone and the computer, and a cable can
be one. None of these ways was tried with a real phone.

- **Android, with adb** (for those who have Google's platform tools and USB
  debugging on): choose **USB cable, Android (adb)** as the address, read the port
  on the card (47811 most of the time), run `adb reverse tcp:47811 tcp:47811`, then
  scan the code.
- **Android, USB tethering**, and **iPhone, Personal Hotspot over USB**: the phone
  makes a network of the cable. The computer then has one more address: choose it
  under **Address of this computer** and scan the code. The computer may use the
  phone's mobile data while this is on.

A cable without any of these gives nothing to a web page: that takes an app on
the phone.

## When it does not work

| | |
|---|---|
| The page never opens | same network on both? Guest Wi-Fi often keeps devices apart. Allow the plugin in the firewall, private networks. A VPN on the phone or the computer can be in the way |
| The card shows a wrong address | choose the right one under **Address of this computer** |
| *This browser cannot open the camera* | the link was opened inside another app: open it in Safari or Chrome |
| *The camera is blocked* | allow the camera for the page in the settings of the browser |
| *Scan the code again* | the code was used, or OpenRecord was started again |
| The picture stutters | lower the resolution or the quality, come closer to the router, prefer 5 GHz Wi-Fi |

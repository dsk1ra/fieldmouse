<p align="center"><img src="data/io.github.dsk1ra.Fieldmouse.svg" width="128" alt=""></p>
<h1 align="center">Fieldmouse</h1>

Settings for the **SteelSeries Rival 3 Wireless** on Linux: a window, a tray icon and a command line.
Everything is saved in the mouse, so it keeps working on other computers.

<p align="center"><img src="data/screenshots/sensitivity.png" width="760" alt="The Sensitivity page with DPI presets and the polling rate"></p>
<p align="center">
  <img src="data/screenshots/light.png" width="378" alt="The Light page with a color shift">
  <img src="data/screenshots/buttons.png" width="378" alt="The Buttons page with the wheel pointed out">
</p>

It works with the 2.4 GHz receiver with the USB ID `1038:1830` (check with `lsusb`). Other mice, including the
Rival 3 Wireless Gen 2, aren't supported.

## What it does

- **Sensitivity:** one to five DPI presets from 100 to 18000. Polling at 125, 250, 500 or 1000 Hz, and the
  rate that really arrives while you move the mouse. Press and release debounce.
- **Buttons:** all six buttons and both wheel directions can be a mouse button, a keyboard shortcut, a media
  key, the DPI switch, scrolling, or nothing. One of them always stays a left click.
- **Wheel light:** steady, breathe, shift through up to 14 colors, react to clicks, or off. The drawing in the
  window shows the same effect.
- **Power:** High Efficiency Mode, smart illumination (the light goes off while the mouse moves), and sleep
  after 1 to 20 minutes.
- **Battery:** the level in percent, in the window, the tray and the command line. The tray warns at 15% and 5%.
- **Profiles:** save, apply, export and import all settings at once.
- **Receiver:** pair a mouse, restart the receiver, see the firmware versions, reset the mouse.

## Install

Download the archive from the [releases page](https://github.com/dsk1ra/fieldmouse/releases), unpack it and run:

```sh
./install.sh
```

It needs GTK 4.18 and libadwaita 1.7 or newer, as in Fedora 42, Ubuntu 25.04, Debian 13, Arch and anything newer. It
installs to `~/.local` and asks for your password once, to let your account open the mouse's receiver
([this udev rule](data/70-fieldmouse.rules)). `./install.sh uninstall` removes everything again except your
profiles.

To build it yourself you also need Rust 1.92 or newer. The same script builds and installs:

```sh
sudo dnf install cargo gtk4-devel libadwaita-devel     # Fedora
sudo pacman -S --needed rust gtk4 libadwaita           # Arch
git clone https://github.com/dsk1ra/fieldmouse && cd fieldmouse && ./install.sh
```

No mouse at hand? `fieldmouse-app --simulate` runs with a pretend one.

## Command line

```sh
fieldmouse                                 # everything the mouse reports
fieldmouse dpi 400,800,1600 --active 2
fieldmouse polling 1000
fieldmouse light shift red "#00ff00" blue --seconds 6
fieldmouse light reactive blue --flash white --fade 500
fieldmouse button back key:ctrl+shift+t
fieldmouse profile apply Work
fieldmouse --help                          # the rest
```

`fieldmouse status --json` is meant for scripts. It always prints an object with `connection`, which is
`connected`, `asleep`, `no-receiver`, `no-access`, `bluetooth` or `error`. The command line doesn't need GTK:
`cargo build --release --no-default-features` builds it alone.

For [Waybar](https://github.com/Alexays/Waybar), if you would rather not use the tray icon:

```json
"custom/mouse": {
    "exec": "fieldmouse status --waybar",
    "return-type": "json",
    "interval": 300,
    "format": "󰍽 {}",
    "on-click": "fieldmouse app"
}
```

## Good to know

- **The battery level.** The mouse works it out from the voltage, and only around the moment it connects. The
  voltage sags while the radio is busy: one old battery read 33% after a rest and 4% after a few reconnects.
  Fieldmouse therefore shows the highest reading of the last 24 hours, and the latest one next to it if they
  differ (`battery_now` in the JSON).
- **Buttons and light can't be read back.** The window shows what was last set on this computer. If another
  program changed them, use *Apply again*.
- **Reconnecting is normal.** The mouse drops its connection for up to a few seconds when the polling rate or
  a power setting changes.
- **Over Bluetooth there are no settings**, only movement and clicks. Use the receiver to change something.

## Left out on purpose

| | Why |
|---|---|
| Firmware updates | A failed update can break the mouse. SteelSeries GG does it safely. |
| Macros, acceleration, smoothing | The mouse can't do them, only a program between it and the desktop, which costs latency. Your desktop has pointer acceleration, and tools like [keyd](https://github.com/rvaiya/keyd) do macros. |
| Other mice | I can only test this one. [rivalcfg](https://github.com/flozz/rivalcfg) supports dozens of SteelSeries mice. |
| Windows and macOS | [ssmouse](https://github.com/ViktorPetrov0605/ssmouse) runs there too. |

## How it is built

A Rust library with two programs on top. `fieldmouse` is the command line and the tray; it doesn't load GTK and
the tray sleeps in about 3 MB of memory until the mouse reports something. `fieldmouse-app` is the window, in
GTK 4 and libadwaita. [PROTOCOL.md](PROTOCOL.md) describes what is sent to the mouse.

`cargo test` runs everything against a pretend mouse that answers packets like the real one. All features were
also tested on a real mouse with firmware 1.04.

Most of the code was written with Claude Code, an AI assistant, and checked on the real mouse.

## Thanks

The protocol was worked out by several people before and during this project:
[Mousework](https://github.com/mlkonrad/mousework) and [ssmouse](https://github.com/ViktorPetrov0605/ssmouse),
which are also good alternatives for the same mouse, [rivalcfg](https://github.com/flozz/rivalcfg) and the
captures in its [issue 146](https://github.com/flozz/rivalcfg/issues/146), and [OpenRGB](https://openrgb.org).

[MIT license](LICENSE). Not affiliated with SteelSeries. SteelSeries and Rival are trademarks of SteelSeries ApS.

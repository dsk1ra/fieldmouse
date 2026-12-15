<p align="center"><img src="data/io.github.dsk1ra.Fieldmouse.svg" width="112" alt=""></p>
<h1 align="center">Fieldmouse</h1>
<p align="center">Settings for the SteelSeries Rival 3 Wireless on Linux: GTK app, tray icon and command line</p>

<p align="center">
  <img src="data/screenshots/sensitivity.png" width="49%" alt="The Sensitivity page: DPI presets, polling rate and click response">
  <img src="data/screenshots/light.png" width="49%" alt="The Light page in dark mode: a color shift and its colors">
</p>

Fieldmouse sets the DPI, polling rate, buttons, wheel light and power saving without SteelSeries GG. The mouse
stores the settings itself, so they also work on computers without Fieldmouse.

**Supported:** the 2.4 GHz receiver with the USB ID `1038:1830` (`lsusb` lists it), tested with firmware 1.04.
**Not supported:** the Rival 3 Wireless Gen 2, other mice, and changing settings over Bluetooth.

## Features

- **Sensitivity:** up to five DPI presets from 100 to 18000, polling at 125 to 1000 Hz, debounce. The app also
  measures the polling rate that really arrives.
- **Buttons:** six buttons and both wheel directions, each set to a click, shortcut, media key, scrolling, DPI
  switch or nothing.
- **Wheel light:** steady, breathe, shift through up to 14 colors, react to clicks, or off, with a live preview.
- **Power:** High Efficiency Mode, light off while moving, and sleep after 1 to 20 minutes.
- **Battery:** the level in percent, with a warning at 15% and 5% from the tray.
- **Profiles:** save, apply, export and import all settings together.
- **Receiver:** pairing, restart, firmware versions and factory reset.

## Install

You need an x86_64 system with GTK 4.18 and libadwaita 1.7, as in Fedora 42, Ubuntu 25.04, Debian 13, Arch, or
newer. Download the archive from the [latest release](https://github.com/dsk1ra/fieldmouse/releases/latest) and run:

```sh
tar -xf fieldmouse-linux-x86_64.tar.gz
cd fieldmouse-linux-x86_64
./install.sh
```

This installs to `~/.local`. It asks for your password once, for a [udev rule](data/70-fieldmouse.rules) that lets
your account open the receiver. `./install.sh uninstall` removes everything except your profiles.

<details>
<summary>Build from source</summary>

This also needs Rust 1.92 or newer.

```sh
sudo dnf install cargo gtk4-devel libadwaita-devel   # Fedora
sudo pacman -S --needed rust gtk4 libadwaita         # Arch
git clone https://github.com/dsk1ra/fieldmouse
cd fieldmouse
./install.sh
```

For the command line alone, without GTK, run `cargo build --release --no-default-features`.

</details>

## Use

Open **Fieldmouse** from your apps. Clicking a button on the drawn mouse leads to its setting. To try the app without
the hardware, run `fieldmouse-app --simulate`.

Switch the tray icon on under *Power*, or with `fieldmouse tray on`. On GNOME this needs the
[AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/), which Ubuntu includes.

The command line can do the same as the app. `fieldmouse --help` lists every command.

```sh
fieldmouse                                        # show all settings
fieldmouse dpi 400,800,1600 --active 2
fieldmouse light shift red "#00ff00" blue --seconds 6
fieldmouse button back key:ctrl+shift+t
fieldmouse profile apply Work
```

For scripts, `fieldmouse status --json` always prints an object. Its `connection` is `connected`, `asleep`,
`no-receiver`, `no-access`, `bluetooth` or `error`.

<details>
<summary>Waybar module</summary>

```json
"custom/mouse": {
    "exec": "fieldmouse status --waybar",
    "return-type": "json",
    "interval": 300,
    "format": "󰍽 {}",
    "on-click": "fieldmouse app"
}
```

</details>

## How the mouse behaves

- **The battery reading drops under load.** One old battery read 33% at rest and 4% after a few reconnects.
  Fieldmouse shows the highest reading of the last 24 hours, and the latest one beside it if they differ.
- **Buttons and light can't be read back.** Fieldmouse shows what was last set on this computer. If another program
  changed them, choose *Apply again*.
- **Some changes reconnect the mouse.** It stops for up to a few seconds after a new polling rate or power setting.

## When to use something else

| You need | Use |
|---|---|
| Firmware updates | SteelSeries GG, or [ssmouse](https://github.com/ViktorPetrov0605/ssmouse) |
| Windows or macOS | SteelSeries GG, or ssmouse |
| Acceleration and smoothing | your desktop's settings, or [Mousework](https://github.com/mlkonrad/mousework) |
| Macros | [keyd](https://github.com/rvaiya/keyd) |
| Another SteelSeries mouse | [rivalcfg](https://github.com/flozz/rivalcfg) |

## Development

`src/` holds a Rust library and two programs: `fieldmouse` (command line and tray, without GTK) and `fieldmouse-app`
(GTK 4 and libadwaita). `cargo test` needs no hardware. [PROTOCOL.md](PROTOCOL.md) documents what is sent to the
mouse.

Most of the code was written with Claude Code, an AI assistant, and every feature was tested on a real mouse.

## Credits

The protocol builds on the work of [Mousework](https://github.com/mlkonrad/mousework),
[ssmouse](https://github.com/ViktorPetrov0605/ssmouse), [rivalcfg](https://github.com/flozz/rivalcfg), the captures in
its [issue 146](https://github.com/flozz/rivalcfg/issues/146), and [OpenRGB](https://openrgb.org).

[MIT license](LICENSE). Not affiliated with SteelSeries. SteelSeries and Rival are trademarks of SteelSeries ApS.

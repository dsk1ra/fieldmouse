# Protocol of the SteelSeries Rival 3 Wireless

For the 2.4 GHz receiver `1038:1830`, with mouse and receiver firmware 1.04. The facts come from USB captures of
SteelSeries GG, from [rivalcfg](https://github.com/flozz/rivalcfg), [Mousework](https://github.com/mlkonrad/mousework),
[ssmouse](https://github.com/ViktorPetrov0605/ssmouse) and [OpenRGB](https://openrgb.org), and from measurements on
a real mouse in December 2026. Bytes are in hex, multi-byte numbers are little endian.

## Transport

| USB interface | Use |
|---|---|
| 0 | movement, one report per position |
| 1 | keyboard and media keys |
| 2 | events from the receiver |
| 3 | commands and replies |

A command is an output report without a report ID: 64 bytes, filled up with zeros. With hidraw that is a `00` and
the 64 bytes. Keep 30 ms between commands.

**A reply doesn't say which command it answers.** It is 64 bytes of plain data, and every program that has the
device open gets it. Check that a reply has the right length and only zeros after it, ask again if not, and don't
let two programs ask at the same time.

## Reading

| Send | Reply | Meaning |
|---|---|---|
| `aa 01` | `1a` | battery in percent |
| `a0` | `05 04` `04 00` `09 00` ... | number of DPI presets, the active one (from 1), then five sensor codes |
| `97` | `00` | polling rate: 0, 1, 2, 3 = 1000, 500, 250, 125 Hz. Always 3 in High Efficiency Mode |
| `ab` | `01 64 2c01 2c01` | High Efficiency Mode, smart illumination (0 or 64), light timeout (s), sleep (s) |
| `9e` | `06 14` | debounce in ms: press, release |
| `90` | `01 04` | mouse firmware |
| `d0` | `01 04` | receiver firmware |
| `e8` | `04` | link: 4 = connected. The receiver answers even while the mouse sleeps |

Only `e8` and `d0` are answered while the mouse isn't connected. There is no command to read the buttons or the light.

## Writing

Send `09` at the end to keep the settings when the mouse is switched off.

| Send | Meaning |
|---|---|
| `20 n active` + 5 × code | DPI presets, as in the reply to `a0`. `src/protocol.rs` has the code of every step |
| `17 level` | polling rate. Reconnects |
| `2b` + 6 bytes | power, as in the reply to `ab`. Reconnects |
| `1e press release` | debounce |
| `19` + 7 × 5 bytes | left, right, wheel click, back, forward, DPI, unused |
| `1a` + 2 × 5 bytes | wheel up, wheel down |
| `09` | save |
| `1b` | factory reset. Reconnects |
| `41` | restart the receiver |
| `71 00`, `73` | start and stop pairing |

Smart illumination turns the light off while the mouse moves. In High Efficiency Mode the light stays off, and
effects that are sent are kept but not shown.

### What a button does

Five bytes: `00` nothing, `01` to `05` left, right, middle, back, forward, `30` next DPI preset, `31` and `32`
scroll up and down, `51` + up to 4 keyboard usages with the modifiers first, `61` + one consumer usage.

### Light

Four commands. The first two upload an effect of 92 bytes, the third shows it on the wheel, the fourth places the
LED for effects that depend on its position.

```
03 00 0000 3000  bytes 0 to 47
03 00 3000 2c00  bytes 48 to 91
05 00 10 ff 00000000 5c00
1c 00 5500 0e01 01
```

| Byte | Meaning |
|---|---|
| 0 to 3 | duration in ms, at least about 330 for each color |
| 16 | 0 = loop, 1 = play once and stay |
| 20 to 23 | 7 = start on a left, right or wheel click |
| 24 | number of colors |
| 25 to 27 | the color before the first click |
| 28 ... | r, g, b, share for each color |

The share is the part of the duration, out of 255, that it takes **from the color before** to this one. The first
is 0 and together they make 255. A list of positions instead of shares looks almost right with two colors and
wrong with more.

## Events

| Bytes | Meaning |
|---|---|
| `28 00`, `28 01` | the link is down, up |
| `16 n` | the active DPI preset. Also sent each time the mouse has connected |
| `2a n` | the battery, rounded to tens |

After a command that reconnects, the link can come up and drop again two or three times. Only `16 n` means that the
mouse is back for good. Commands that are sent before that get lost.

| Sent | Back after |
|---|---|
| `17`, High Efficiency Mode off | 0.4 s |
| `2b` with High Efficiency Mode on | 2 to 4.5 s, over 15 s when the mouse lies still |
| `2b` with High Efficiency Mode off | 6 s |
| the same with `17` right behind it | 0.5 s |

## Battery

The mouse measures around the moment it connects and then repeats that number. Within a few minutes the same
battery read 32%, 14%, 21% and 4%, lowest after a burst of reconnects. After ten minutes of sleep it read 33%.

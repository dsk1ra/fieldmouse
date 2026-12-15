# Rival 3 Wireless protocol

How to configure the SteelSeries Rival 3 Wireless through its 2.4 GHz receiver, USB ID `1038:1830`. Tested with
firmware 1.04 on the mouse and the receiver in December 2026. What couldn't be tested is listed under
[Unconfirmed](#unconfirmed).

Bytes are in hex, all other numbers are decimal. `u16` and `u32` are little endian. Offsets count from 0.

## Transport

| USB interface | Direction | Use |
|---|---|---|
| 0 | in | movement and clicks |
| 1 | in | keyboard and media keys |
| 2 | in | [events](#events) |
| 3 | in and out | commands and replies |

A command is an output report of 64 bytes on interface 3: the command byte, its payload, then zeros. The report has
no ID, so hidraw expects a `00` in front of the 64 bytes. Leave 30 ms between commands.

A reply is an input report of 64 bytes: the payload, then zeros. Writes have no reply.

**A reply doesn't name its command**, and every program that has the device open receives it. Accept a reply only if
its length and values fit the question, ask again if they don't, and let only one program ask at a time.

## Commands

A setting has the same payload in both directions: the reply to `97` is what `17` takes.

| Setting | Read | Write | Payload | Reconnects |
|---|---|---|---|---|
| [DPI presets](#dpi-presets) | `a0` | `20` | 12 bytes | no |
| [Polling rate](#polling-rate) | `97` | `17` | 1 byte | yes |
| [Power](#power) | `ab` | `2b` | 6 bytes | yes |
| [Debounce](#debounce) | `9e` | `1e` | 2 bytes | no |
| [Buttons](#buttons) | none | `19` | 35 bytes | no |
| [Wheel directions](#buttons) | none | `1a` | 10 bytes | no |
| [Light](#light) | none | `03`, `05`, `1c` | 4 commands | no |

| Read only | Command | Reply |
|---|---|---|
| Battery | `aa 01` | level in percent, `00 00`. See [Battery](#battery) |
| Mouse firmware | `90` | major, minor: `01 04` is 1.04 |
| Receiver firmware | `d0` | major, minor |
| Connection | `e8` | `04` = connected |

| Action | Command |
|---|---|
| Save all settings in the mouse | `09` |
| Factory reset, reconnects | `1b` |
| Restart the receiver | `41` |
| Start pairing, stop pairing | `71 00`, `73` |

`09` keeps the settings when the mouse is switched off. While the mouse isn't connected, only `d0` and `e8`
are answered, both by the receiver.

### Changing a setting

1. Send `e8` until the reply is `04`. Commands sent while the mouse isn't connected are lost.
2. Send the setting.
3. If it reconnects, wait for the [event](#events) `16`.
4. Read the setting back and compare.
5. Send `09`.

## Payloads

### DPI presets

| Offset | Type | Meaning |
|---|---|---|
| 0 | u8 | number of presets, 1 to 5 |
| 1 | u8 | active preset, from 1 |
| 2 | 5 × u16 | sensor code of each preset, 0 if unused |

The sensor code isn't proportional to the DPI. `DPI_CODES` in [`src/protocol.rs`](src/protocol.rs) lists the codes for
100 to 18000 DPI in steps of 100.

Example, 400, 800, 1200, 1600 and 2000 DPI with the second one active:

```
20  05 02  0400 0900 0d00 1200 1700
```

### Polling rate

One byte: `00` = 1000 Hz, `01` = 500 Hz, `02` = 250 Hz, `03` = 125 Hz. It always reads `03` in High Efficiency Mode.

### Power

| Offset | Type | Meaning |
|---|---|---|
| 0 | u8 | High Efficiency Mode: 0 or 1. 125 Hz and no light |
| 1 | u8 | smart illumination: 0 or 100. Turns the light off while the mouse moves |
| 2 | u16 | light timeout in seconds |
| 4 | u16 | sleep timeout in seconds, 60 to 1200 in SteelSeries GG |

Light effects sent in High Efficiency Mode are stored, and shown once it is off.

Example, the factory settings with sleep after 5 minutes:

```
2b  00 64  2c01 2c01
```

### Debounce

Two bytes: the press and the release time in milliseconds. The factory settings are `06 14`, 6 ms and 20 ms.

### Buttons

`19` takes seven slots of 5 bytes: left, right, wheel click, back, forward, DPI button, and one unused slot of zeros.
`1a` takes two: wheel up and wheel down. The first byte of a slot is the action:

| Action | Meaning | Next 4 bytes |
|---|---|---|
| `00` | nothing | zeros |
| `01` to `05` | left, right, middle, back, forward click | zeros |
| `30` | next DPI preset | zeros |
| `31`, `32` | scroll up, scroll down | zeros |
| `51` | keyboard shortcut | up to 4 usages of the HID keyboard page, modifiers first |
| `61` | media key | 1 usage of the HID consumer page |

Examples, Ctrl+Shift+T and mute:

```
51 e0 e1 17 00
61 e2 00 00 00
```

### Light

An effect is a block of 92 bytes. Four commands upload it, show it and assign it to the LED:

```
03 00  0000 3000  ...                 offset 0, length 48, bytes 0 to 47
03 00  3000 2c00  ...                 offset 48, length 44, bytes 48 to 91
05 00  10ff 00000000 5c00             show the 92 bytes
1c 00  5500 0e01 01                   assign to the LED
```

The block:

| Offset | Type | Meaning |
|---|---|---|
| 0 | u32 | duration in ms, at least about 330 for each color |
| 4 | 12 bytes | 0 |
| 16 | u8 | 0 = repeat, 1 = play once and keep the last color |
| 17 | 3 bytes | 0 |
| 20 | u32 | 0 = start at once, 7 = start on a left, right or wheel click |
| 24 | u8 | number of colors, up to 16 |
| 25 | 3 × u8 | red, green, blue of the first color again |
| 28 | 16 × 4 × u8 | red, green, blue and share of each color, 0 if unused |

The share is the part of the duration that the change **from the previous color** to this one takes, out of 255. The
first share is 0, and all shares add up to 255. An effect with one color has the share 0.

Example, the first command for a steady red, with the zeros at the end left out:

```
03 00  0000 3000
88130000                              5000 ms
00000000 00000000 00000000
01 000000                             play once
00000000                              start at once
01  ff0000                            one color, and the first color again
ff0000 00                             red, share 0
```

## Events

The receiver sends these on interface 2 without being asked:

| Bytes | Meaning |
|---|---|
| `28 00`, `28 01` | disconnected, connected |
| `16 n` | active DPI preset, from 1. Also sent when the mouse is ready after connecting |
| `2a n` | battery in percent, rounded to tens |

## Reconnecting

After a command that reconnects, the mouse can connect and drop again two or three times. Only `16` means that it is
back for good.

| Sent | Time until the mouse is back |
|---|---|
| `17` with High Efficiency Mode off | 0.4 s |
| `2b` that turns High Efficiency Mode on | 2 to 4.5 s, over 15 s if the mouse lies still |
| `2b` that leaves High Efficiency Mode off | 6 s |
| the same, with `17` right behind it | 0.5 s |

## Battery

The mouse measures the level around the moment it connects, and repeats that number until the next time. The level
drops under load. The same battery read 32%, 14%, 21% and 4% within a few minutes, the lowest after several
reconnects in a row, and 33% after ten minutes of sleep.

## Unconfirmed

These come from the [sources](#sources) and weren't tested, or had no visible effect:

- the light timeout in the [power](#power) payload. SteelSeries GG writes 300 and doesn't show it
- bytes 4 to 15 of a [light](#light) block. ssmouse names them wave, position and scale
- when the color in bytes 25 to 27 is visible. All known programs repeat the first color there
- the fields of `1c`. SteelSeries GG sends 85, 270 and 1, which looks like the position of the LED
- the last two bytes of the battery reply, which were always 0

## Sources

- USB captures of SteelSeries GG in [rivalcfg issue 146](https://github.com/flozz/rivalcfg/issues/146)
- [rivalcfg](https://github.com/flozz/rivalcfg), [Mousework](https://github.com/mlkonrad/mousework),
  [ssmouse](https://github.com/ViktorPetrov0605/ssmouse) and [OpenRGB](https://openrgb.org)
- tests and measurements on a real mouse for this project

# USB spike

Question: are screenshots and flashing over USB reliable on X3, X4 and X4 Pro,
and is firmware story WCA-39 needed? Results go in [REPORT.md](REPORT.md).

This is a throwaway command-line tool, not part of the workspace.

## Build

```sh
cd spikes/usb
cargo build --release
cargo test
```

The binary is `target/release/usb-spike` (`usb-spike.exe` on Windows). On
Linux, install `libudev-dev` and `pkg-config` first and add your user to the
`dialout` group.

## Commands

```sh
usb-spike list
usb-spike screenshot --port PORT [--count 50] [--tries 3] [--timeout-ms 5000] [--out screenshot.pbm]
usb-spike info --port PORT [--known-boards known-boards.txt]
usb-spike flash --port PORT --app firmware.bin --boot-app0 boot_app0.bin \
                [--baud 460800] [--known-boards known-boards.txt] \
                [--dry-run | --i-read-the-usb-warning]
```

- `list` prints every serial port with its USB VID:PID, serial number,
  manufacturer and product. It does not open any port. Readers show as
  Espressif USB-Serial/JTAG `303a:1001`.
- `screenshot` opens the app's serial console, reports whether opening the port
  reset the reader, then sends `CMD:SCREENSHOT` `--count` times with up to
  `--tries` tries each. A capture is good only when exactly N bytes arrive
  between `SCREENSHOT_START:<N>` and `SCREENSHOT_END`. It prints first-try and
  after-retry counts and saves the first good frame as a PBM image, as stored
  (landscape rows). It does not work while the reader is in USB drive mode: the
  firmware skips serial commands then.
- `info` resets the reader into the ROM bootloader and prints the chip, MAC,
  security flags, partition table and the board tag of the installed apps in
  app0 and app1. It writes nothing to the reader. It records the MAC and board
  in `known-boards.txt`.
- `flash` prints the USB-locked warning first. Without `--dry-run` or
  `--i-read-the-usb-warning` it stops before opening the port. It then checks,
  in this order, and stops before any write on:
  1. secure boot, flash encryption or restricted (secure) download mode;
  2. a chip other than the one the image is built for;
  3. a partition table at 0x8000 that differs from crossmx `partitions.csv`;
  4. a board tag (`CROSSPOINT-BOARD-V1:<name>;`) on the reader (app0 or app1;
     two different tags also stop) that differs from the image, or no tag on
     the reader, unless `known-boards.txt` already records that chip MAC with
     the image's board.

  It then writes the app at 0x10000, checks its MD5 on the reader, and only
  then writes boot_app0 at 0xe000, last. `--dry-run` runs every check and
  writes nothing.

Exit codes: 0 done, 1 error, 2 usage, 3 safety stop.

## Images

- App: the crossmx `firmware.bin` (app only). The X3 and X4 share the ESP32-C3
  build tagged `x4`; the X4 Pro build is ESP32-S3 and tagged `x4pro`.
- boot_app0: `boot_app0.bin` from the Arduino ESP32 framework, 8192 bytes, for
  example `~/.platformio/packages/framework-arduinoespressif32/tools/partitions/boot_app0.bin`.

## Host tests

`cargo test` covers the safety stops, the write order, the MD5 stop before
boot_app0, the known-MAC rule, the confirmation flag, the screenshot byte count
and retries, and partition and image parsing. The tests use fake ports and a
fake bootloader; nothing touches hardware.

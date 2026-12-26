# USB spike report

Status: **not run on hardware yet.** Every result below is pending until the
owner runs the steps in this report. Nothing here is a measured result.

**Go or no-go for WCA-39: pending.**

## Decision rule

WCA-39 (firmware story) is needed when any of the 50 screenshot captures on any
reader still fails after three tries. The tool prints `WCA-39 needed on this
reader: yes|no` at the end of each `screenshot` run. The answer is "go" (needed)
if any run prints `yes`, and "no-go" (not needed) only when every run on every
reader prints `no`.

## What host tests prove

`cargo test` in `spikes/usb`, with fake ports and a fake bootloader:

- The write path needs `--i-read-the-usb-warning` and prints the USB-locked
  warning first; without the flag it stops before opening the port.
- It stops with no write on secure boot, flash encryption (odd
  `flash_crypt_cnt`), restricted download (secure download mode or its flag), a
  wrong chip, a missing, corrupt or different partition table, a missing reader
  MAC, a different board tag, and a missing board tag on a MAC not recorded
  with the same board.
- Security is checked before any flash read.
- The app is written at 0x10000 and MD5-checked before boot_app0 is written at
  0xe000, last. An MD5 mismatch stops before boot_app0.
- A screenshot is good only when exactly N bytes come between
  `SCREENSHOT_START:<N>` and `SCREENSHOT_END`. Extra bytes, missing bytes, no
  end marker, silence and a closed port all fail. First-try, after-retry and
  failed counts are kept apart.

## Not verified until the owner runs it

- That espflash 4.7.0 connects through the reader's USB-Serial/JTAG on each
  system, and the real `UsbReset` into the bootloader.
- Real security flags, MAC reads and partition table reads on each reader.
- That the board tag is found in the data segments of the installed app
  (app0 or app1).
- That the reader stays in the flasher stub between the app write, its MD5
  check and the boot_app0 write, and hard-resets only at the end.
- Screenshot reliability, picture size, orientation and bit polarity (the tool
  assumes a set bit is white).
- Whether opening the port resets the reader.
- Flash time and speed, and what unplugging looks like.
- How to enter USB download mode by hand and how to recover after a cut write.

## Firmware facts used

From crossmx-reader:

- `CMD:SCREENSHOT\n` is answered with `SCREENSHOT_START:<N>\n`, N raw bytes and
  `SCREENSHOT_END\n`, where N is the framebuffer size (`src/main.cpp`, around
  lines 1126-1136). Log lines share the stream.
- In USB drive mode `loop()` returns before the serial command block, so
  screenshots get no answer (`src/main.cpp`, around lines 1078-1095).
- The framebuffer is 1 bit per pixel in landscape rows. X4 and X4 Pro are
  800x480 (N = 48000); X3 is 792x528 (N = 52272). X3 and X4 share one ESP32-C3
  build, and the panel is picked at run time, so the tool reads N from the
  header.
- X3 and X4 use ESP32-C3; X4 Pro uses ESP32-S3. Both use the native
  USB-Serial/JTAG port, `303a:1001`.
- `partitions.csv`: nvs 0x9000, otadata 0xe000, app0 0x10000 (0x640000), app1
  0x650000, spiffs 0xc90000, coredump 0xff0000.
- Board tag `CROSSPOINT-BOARD-V1:<name>;` (`src/network/FirmwareBoardTag.cpp`):
  `x4` for the X3/X4 build, `x4pro` for X4 Pro.

## Owner steps

Run these on X3, X4 and X4 Pro, and on each system at least once: macOS,
Windows and Linux. Read the USB-locked warning that `flash` prints before step 7.
Record the results in the tables below.

### Prepare each system

1. Install Rust (rustup). On Linux: `sudo apt install pkg-config libudev-dev`,
   then `sudo usermod -aG dialout $USER` and log in again. On Windows: Visual
   Studio Build Tools with "Desktop development with C++".
2. Build: `cd spikes/usb && cargo build --release`. Run the tool from that
   folder as `target/release/usb-spike` (`target\release\usb-spike.exe` on
   Windows) so every run uses the same `known-boards.txt`.
3. Get the app image for the model (`firmware.bin`, tag `x4` for X3 and X4,
   `x4pro` for X4 Pro) and `boot_app0.bin` (8192 bytes) from the Arduino ESP32
   framework.

### For each model on each system

1. Reader on, booted into crossmx, not in USB drive mode. Plug it in.
2. `usb-spike list`. Record the port name, VID:PID, serial number,
   manufacturer and product of the reader's line.
3. `usb-spike screenshot --port PORT`. Record whether opening the port reset
   the reader (first output line, and whether the screen restarted), the
   first-try, after-retry and failed counts, and the `WCA-39 needed` line. Open
   `screenshot.pbm` and record its size and how it is turned compared with the
   screen, and whether black and white are swapped.
4. Turn on USB drive mode on the reader and run
   `usb-spike screenshot --port PORT --count 1`. Record that it fails (it is
   expected to time out). Turn USB drive mode off again.
5. `usb-spike info --port PORT`. Record chip, MAC, security flags and the three
   booleans, whether the partition table matches crossmx, and the board tag.
   If it prints `would STOP`, do not go on with this reader; record the reason.
6. `usb-spike flash --port PORT --app firmware.bin --boot-app0 boot_app0.bin --dry-run`.
   It must print `dry run: all checks pass`. Record any `STOP` line instead.
7. Read the warning, then
   `usb-spike flash --port PORT --app firmware.bin --boot-app0 boot_app0.bin --i-read-the-usb-warning`.
   Record the app time and KiB/s line and whether the reader boots after
   `done`.
8. Unplug test: during a `screenshot --count 50` run, pull the cable. Record
   the error the tool prints and whether the port name is the same after
   plugging back in.

### Once per model: download mode and recovery

1. With the reader off, find how to enter the ROM download mode by hand (the
   ESP32-C3 and ESP32-S3 enter it when the boot strap pin is held low at
   reset; record which buttons do this on the reader, if any). Confirm with
   `usb-spike info`.
2. Optional, only on a reader you can recover: start step 7 and pull the cable
   during the app write. Record what the reader does on the next power on. The
   expected recovery is to enter download mode and run step 7 again; the ROM
   bootloader cannot be overwritten by this tool, and boot_app0 is written
   only after the app MD5 matches. Record whether that worked.

## Results

Fill one row per system. "Reset on open" is yes or no. "Screenshots" is
first try / after retry / failed out of 50.

### X3

| System | Port, VID:PID, serial | Reset on open | Screenshots | Picture size, orientation | USB drive mode | Flash time, speed | Unplug |
| --- | --- | --- | --- | --- | --- | --- | --- |
| macOS | pending | pending | pending | pending | pending | pending | pending |
| Windows | pending | pending | pending | pending | pending | pending | pending |
| Linux | pending | pending | pending | pending | pending | pending | pending |

Download mode by hand: pending. Recovery after a cut write: pending.

### X4

| System | Port, VID:PID, serial | Reset on open | Screenshots | Picture size, orientation | USB drive mode | Flash time, speed | Unplug |
| --- | --- | --- | --- | --- | --- | --- | --- |
| macOS | pending | pending | pending | pending | pending | pending | pending |
| Windows | pending | pending | pending | pending | pending | pending | pending |
| Linux | pending | pending | pending | pending | pending | pending | pending |

Download mode by hand: pending. Recovery after a cut write: pending.

### X4 Pro

| System | Port, VID:PID, serial | Reset on open | Screenshots | Picture size, orientation | USB drive mode | Flash time, speed | Unplug |
| --- | --- | --- | --- | --- | --- | --- | --- |
| macOS | pending | pending | pending | pending | pending | pending | pending |
| Windows | pending | pending | pending | pending | pending | pending | pending |
| Linux | pending | pending | pending | pending | pending | pending | pending |

Download mode by hand: pending. Recovery after a cut write: pending.

## Go or no-go for WCA-39

Pending. Fill in after every run above: "go" if any reader has a capture that
failed after three tries, otherwise "no-go".

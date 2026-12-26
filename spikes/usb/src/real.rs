//! The real reader: serial ports and the ESP ROM bootloader through espflash.
//! Host tests never reach this module; they use fakes of `flash::Device`.

use crate::flash::{Device, Security};
use crate::image::Chip;
use espflash::connection::{Connection, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::{DeviceInfo, Flasher};
use espflash::target::{Chip as EspChip, DefaultProgressCallback};
use serialport::{FlowControl, SerialPortType, UsbPortInfo};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

/// Espressif USB-Serial/JTAG, the native USB port of the C3 and S3.
pub const ESPRESSIF_VID: u16 = 0x303A;
pub const USB_SERIAL_JTAG_PID: u16 = 0x1001;

pub struct Port {
    pub name: String,
    pub usb: Option<UsbPortInfo>,
}

pub fn ports() -> Result<Vec<Port>, String> {
    let ports = serialport::available_ports().map_err(|e| format!("cannot list ports: {e}"))?;
    Ok(ports
        .into_iter()
        .map(|p| Port {
            name: p.port_name,
            usb: match p.port_type {
                SerialPortType::UsbPort(info) => Some(info),
                _ => None,
            },
        })
        .collect())
}

fn usb_info(name: &str) -> UsbPortInfo {
    ports()
        .ok()
        .and_then(|ps| ps.into_iter().find(|p| p.name == name).and_then(|p| p.usb))
        .unwrap_or(UsbPortInfo {
            vid: 0,
            pid: 0,
            serial_number: None,
            manufacturer: None,
            product: None,
        })
}

/// Opens the app's serial console (for screenshots). Opening may reset the
/// reader; the screenshot command reports whether it did.
pub fn open_console(name: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    serialport::new(name, 115_200)
        .timeout(Duration::from_millis(200))
        .open()
        .map_err(|e| format!("cannot open {name}: {e}"))
}

/// espflash resets the reader after every write unless told not to, which
/// would come before the MD5 check and the boot_app0 write. `reset` does the
/// one hard reset at the end.
pub const AFTER_OPERATION: ResetAfterOperation = ResetAfterOperation::NoResetNoStub;

pub struct EspDevice {
    flasher: Flasher,
    scratch: PathBuf,
}

/// Resets the reader into the ROM bootloader and connects with the stub.
pub fn connect(name: &str, baud: u32) -> Result<EspDevice, String> {
    let info = usb_info(name);
    let before = if info.vid == ESPRESSIF_VID && info.pid == USB_SERIAL_JTAG_PID {
        ResetBeforeOperation::UsbReset
    } else {
        ResetBeforeOperation::DefaultReset
    };
    let serial = serialport::new(name, 115_200)
        .flow_control(FlowControl::None)
        .open_native()
        .map_err(|e| format!("cannot open {name}: {e}"))?;
    let conn = Connection::new(serial, info, AFTER_OPERATION, before, 115_200);
    let flasher = Flasher::connect(conn, true, false, false, None, Some(baud))
        .map_err(|e| format!("cannot reach the bootloader: {e}"))?;
    let scratch = std::env::temp_dir().join(format!("usb-spike-read-{}.bin", std::process::id()));
    Ok(EspDevice { flasher, scratch })
}

impl EspDevice {
    pub fn device_info(&mut self) -> Result<DeviceInfo, String> {
        self.flasher.device_info().map_err(|e| e.to_string())
    }

    /// Hard-resets the reader so it boots its app.
    pub fn reset(mut self) -> Result<(), String> {
        let _ = fs::remove_file(&self.scratch);
        self.flasher.connection().reset().map_err(|e| e.to_string())
    }
}

impl Device for EspDevice {
    fn chip(&self) -> Chip {
        match self.flasher.chip() {
            EspChip::Esp32c3 => Chip::Esp32c3,
            EspChip::Esp32s3 => Chip::Esp32s3,
            other => Chip::Other(other.to_string()),
        }
    }

    fn mac(&mut self) -> Result<Option<String>, String> {
        Ok(self.device_info()?.mac_address)
    }

    fn security(&mut self) -> Result<Security, String> {
        let sdm = self.flasher.secure_download_mode();
        let info = self.flasher.security_info().map_err(|e| e.to_string())?;
        Ok(Security {
            flags: info.flags,
            flash_crypt_cnt: info.flash_crypt_cnt,
            secure_download_mode: sdm,
        })
    }

    fn read(&mut self, offset: u32, len: u32) -> Result<Vec<u8>, String> {
        self.flasher
            .read_flash(offset, len, 0x1000, 64, self.scratch.clone())
            .map_err(|e| e.to_string())?;
        let data = fs::read(&self.scratch).map_err(|e| e.to_string())?;
        if data.len() != len as usize {
            return Err(format!("read {} of {len} bytes at {offset:#x}", data.len()));
        }
        Ok(data)
    }

    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), String> {
        self.flasher
            .write_bin_to_flash(offset, data, &mut DefaultProgressCallback)
            .map_err(|e| e.to_string())
    }

    fn md5(&mut self, offset: u32, len: u32) -> Result<[u8; 16], String> {
        Ok(self
            .flasher
            .checksum_md5(offset, len)
            .map_err(|e| e.to_string())?
            .to_be_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_do_not_reset_the_reader() {
        assert!(matches!(
            AFTER_OPERATION,
            ResetAfterOperation::NoResetNoStub
        ));
    }
}

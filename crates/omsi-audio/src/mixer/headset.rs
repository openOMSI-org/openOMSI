//! Whether the sound comes out of headphones, as far as the system says.

use cpal::DeviceType;
use cpal::traits::DeviceTrait;

/// Words in the name of a device whose type the system does not give (Bluetooth, macOS, ALSA).
const NAMES: [&str; 9] = [
    "headphone",
    "headset",
    "earphone",
    "airpods",
    "buds",
    "casque",
    "écouteurs",
    "kopfhörer",
    "auriculares",
];

pub(super) fn is_headset(device: &cpal::Device) -> bool {
    let Ok(d) = device.description() else {
        return false;
    };
    says_headset(d.device_type(), d.name()) || jack()
}

fn says_headset(kind: DeviceType, name: &str) -> bool {
    match kind {
        DeviceType::Headphones | DeviceType::Headset => true,
        DeviceType::Speaker => false,
        _ => {
            let name = name.to_lowercase();
            NAMES.iter().any(|n| name.contains(n))
        }
    }
}

/// The default output plays into a headphone socket, whatever language its name is in.
#[cfg(target_os = "macos")]
fn jack() -> bool {
    use std::ffi::c_void;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }
    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyData(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
            data: *mut c_void,
        ) -> i32;
    }
    let read = |object: u32, selector: &[u8; 4], scope: &[u8; 4]| {
        let address = Address {
            selector: u32::from_be_bytes(*selector),
            scope: u32::from_be_bytes(*scope),
            element: 0,
        };
        let (mut value, mut size) = (0u32, 4u32);
        // SAFETY: both properties are one u32, and `size` says that is all there is room for
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                (&raw mut value).cast(),
            )
        };
        (status == 0).then_some(value)
    };
    const SYSTEM: u32 = 1;
    read(SYSTEM, b"dOut", b"glob").and_then(|device| read(device, b"ssrc", b"outp"))
        == Some(u32::from_be_bytes(*b"hdpn"))
}

#[cfg(not(target_os = "macos"))]
fn jack() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_decides_and_the_name_where_there_is_none() {
        let says = |kind, name| says_headset(kind, name);
        assert!(says(DeviceType::Headphones, "WH-1000XM4"));
        assert!(says(DeviceType::Unknown, "Léa's AirPods Pro"));
        assert!(says(DeviceType::Unknown, "Kopfhörer"));
        assert!(!says(DeviceType::Speaker, "Speakers (Headset dock)"));
        assert!(!says(DeviceType::Unknown, "JBL Flip 5"));
        assert!(!says(DeviceType::Unknown, ""));
    }
}

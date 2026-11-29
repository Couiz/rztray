//! SetupAPI enumeration shared by HID, BLE, camera and serial transports.

use std::io;
use std::mem::size_of;
use std::ptr::{addr_of, null, null_mut};

use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_Status, CM_Get_Device_IDW, CM_Get_Parent, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
    SetupDiGetDeviceRegistryPropertyW, SetupDiOpenDevRegKey, CR_SUCCESS, DICS_FLAG_GLOBAL,
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, DIREG_DEV, DN_DEVICE_DISCONNECTED, GUID_DEVCLASS_PORTS,
    HDEVINFO, MAX_DEVICE_ID_LEN, SPDRP_FRIENDLYNAME, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPROPTYPE, DEVPROP_TYPE_GUID,
};
use windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows_sys::Win32::System::Registry::{RegCloseKey, RegQueryValueExW, KEY_READ, REG_SZ};

use crate::wide;

pub fn hid_class() -> GUID {
    let mut guid = GUID::from_u128(0);
    // SAFETY: The output points to a writable GUID.
    unsafe { HidD_GetHidGuid(&mut guid) };
    guid
}

fn container_id(set: HDEVINFO, dev: &SP_DEVINFO_DATA) -> Option<u128> {
    let mut ty: DEVPROPTYPE = 0;
    let mut g = GUID::from_u128(0);
    // SAFETY: All output pointers reference initialized, writable values.
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            set,
            dev,
            &DEVPKEY_Device_ContainerId,
            &mut ty,
            (&mut g as *mut GUID).cast(),
            size_of::<GUID>() as u32,
            null_mut(),
            0,
        )
    };
    (ok != 0 && ty == DEVPROP_TYPE_GUID).then(|| {
        ((g.data1 as u128) << 96)
            | ((g.data2 as u128) << 80)
            | ((g.data3 as u128) << 64)
            | u64::from_be_bytes(g.data4) as u128
    })
}

struct DeviceSet(HDEVINFO);

impl DeviceSet {
    fn new(class: &GUID, flags: u32) -> io::Result<Self> {
        // SAFETY: The class GUID is valid for this call; optional pointers are null.
        let set = unsafe { SetupDiGetClassDevsW(class, null(), null_mut(), flags) };
        if set == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(set))
        }
    }
}

impl Drop for DeviceSet {
    fn drop(&mut self) {
        // SAFETY: The set is owned and is destroyed exactly once.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

pub struct Interface {
    pub path: String,
    pub devinst: u32,
    pub container: Option<u128>,
}

/// Enumerate the present interfaces; `accept` runs before the optional
/// container query, preserving the transport's filter and call order.
pub fn interfaces(
    class: &GUID,
    containers: bool,
    mut accept: impl FnMut(&str, u32) -> bool,
) -> io::Result<(Vec<Interface>, bool)> {
    let set = DeviceSet::new(class, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)?;
    let mut out = Vec::new();
    let mut complete = true;
    let mut iface = SP_DEVICE_INTERFACE_DATA {
        cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
        ..Default::default()
    };
    let mut index = 0;
    // SAFETY: The device set and interface data are live and writable.
    while unsafe { SetupDiEnumDeviceInterfaces(set.0, null(), class, index, &mut iface) } != 0 {
        index += 1;
        let mut needed = 0u32;
        // SAFETY: This first call queries the required detail size.
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(set.0, &iface, null_mut(), 0, &mut needed, null_mut())
        };
        if (needed as usize) < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() {
            complete = false;
            continue;
        }
        // u64 storage keeps the detail struct aligned.
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: `buf` is aligned and has space for the detail header.
        unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        let mut dev = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        // SAFETY: The aligned buffer has `needed` bytes and both outputs live.
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(set.0, &iface, detail, needed, null_mut(), &mut dev)
        } == 0
        {
            complete = false;
            continue;
        }
        let chars = (needed as usize - 4) / 2;
        // SAFETY: The OS filled the detail buffer and `chars` lies within it.
        let path = unsafe {
            std::slice::from_raw_parts(addr_of!((*detail).DevicePath).cast::<u16>(), chars)
        };
        let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        let path = String::from_utf16_lossy(&path[..end]);
        if !accept(&path, dev.DevInst) {
            continue;
        }
        let container = if containers {
            container_id(set.0, &dev)
        } else {
            None
        };
        out.push(Interface {
            path,
            devinst: dev.DevInst,
            container,
        });
    }
    // The listing ends with ERROR_NO_MORE_ITEMS; anything else cut it short.
    // SAFETY: GetLastError has no pointer arguments.
    if crate::last_error() != ERROR_NO_MORE_ITEMS {
        complete = false;
    }
    Ok((out, complete))
}

pub fn disconnected(devinst: u32) -> bool {
    let gone = |dn| {
        let (mut status, mut problem) = (0u32, 0u32);
        // SAFETY: Both outputs are valid and writable.
        let r = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, dn, 0) };
        r == CR_SUCCESS && status & DN_DEVICE_DISCONNECTED != 0
    };
    let mut parent = 0u32;
    // SAFETY: The parent output is valid and writable.
    let r = unsafe { CM_Get_Parent(&mut parent, devinst, 0) };
    gone(devinst) || (r == CR_SUCCESS && gone(parent))
}

/// The instance ids of a device node's ancestors, nearest first, up to
/// the root of the device tree: what tells which device an interface is
/// part of when it has no container id. Empty for a node that is not
/// there.
pub fn ancestor_ids(devinst: u32) -> Vec<String> {
    let mut out = Vec::new();
    let mut node = devinst;
    // A device tree is a few levels deep.
    for _ in 0..16 {
        let mut parent = 0u32;
        // SAFETY: The parent output is valid and writable.
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            break;
        }
        let mut buf = [0u16; MAX_DEVICE_ID_LEN as usize + 1];
        // SAFETY: The output buffer is writable for its stated length.
        let r = unsafe { CM_Get_Device_IDW(parent, buf.as_mut_ptr(), buf.len() as u32, 0) };
        if r != CR_SUCCESS {
            break;
        }
        out.push(utf16(&buf));
        node = parent;
    }
    out
}

pub struct PortDevice {
    pub instance_id: String,
    pub port_name: String,
    pub container: Option<u128>,
}

fn utf16(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Walks present COM device nodes. `accept` controls whether to query a
/// port's registry values, exactly after the instance-id filter.
pub fn ports(
    mut accept: impl FnMut(&str) -> bool,
    mut valid_port: impl FnMut(&str) -> bool,
    mut friendly_port: impl FnMut(&str) -> Option<String>,
) -> (Vec<PortDevice>, bool) {
    let Ok(set) = DeviceSet::new(&GUID_DEVCLASS_PORTS, DIGCF_PRESENT) else {
        return (Vec::new(), false);
    };
    let mut out = Vec::new();
    let mut complete = true;
    let mut dev = SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };
    let mut index = 0;
    // SAFETY: Device set and output data are live and writable.
    while unsafe { SetupDiEnumDeviceInfo(set.0, index, &mut dev) } != 0 {
        index += 1;
        let mut idbuf = [0u16; 512];
        // SAFETY: The output buffer is writable for its stated length.
        let ok = unsafe {
            SetupDiGetDeviceInstanceIdW(
                set.0,
                &dev,
                idbuf.as_mut_ptr(),
                idbuf.len() as u32,
                null_mut(),
            )
        };
        if ok == 0 {
            complete = false;
            continue;
        }
        let id = utf16(&idbuf);
        if !accept(&id) {
            continue;
        }
        // The port's name: PortName in the hardware key, else friendly name.
        // SAFETY: This device belongs to the live set; other arguments are scalar.
        let key =
            unsafe { SetupDiOpenDevRegKey(set.0, &dev, DICS_FLAG_GLOBAL, 0, DIREG_DEV, KEY_READ) };
        let mut port_name = None;
        if !key.is_null() && key as isize != -1 {
            let mut buf = [0u16; 64];
            let mut size = (buf.len() * 2) as u32;
            let mut ty = 0u32;
            let value = wide("PortName");
            // SAFETY: Name is terminated, outputs and buffer are writable.
            let r = unsafe {
                RegQueryValueExW(
                    key,
                    value.as_ptr(),
                    null(),
                    &mut ty,
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            // SAFETY: The opened registry key is owned here.
            unsafe { RegCloseKey(key) };
            if r == 0 && ty == REG_SZ {
                let name = utf16(&buf);
                if valid_port(&name) {
                    port_name = Some(name);
                }
            }
        }
        if port_name.is_none() {
            let mut buf = [0u16; 256];
            let mut ty = 0u32;
            // SAFETY: Output buffer is writable for its stated length.
            let ok = unsafe {
                SetupDiGetDeviceRegistryPropertyW(
                    set.0,
                    &dev,
                    SPDRP_FRIENDLYNAME,
                    &mut ty,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 2) as u32,
                    null_mut(),
                )
            };
            if ok != 0 {
                port_name = friendly_port(&utf16(&buf));
            }
        }
        if let Some(port_name) = port_name {
            out.push(PortDevice {
                instance_id: id,
                port_name,
                container: container_id(set.0, &dev),
            });
        } else {
            complete = false;
        }
    }
    // SAFETY: GetLastError has no pointer arguments.
    if crate::last_error() != ERROR_NO_MORE_ITEMS {
        complete = false;
    }
    (out, complete)
}

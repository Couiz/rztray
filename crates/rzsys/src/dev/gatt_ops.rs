//! Bluetooth GATT calls and callback lifetime management.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr::{addr_of, addr_of_mut, null_mut};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows_sys::core::HRESULT;
use windows_sys::Win32::Devices::Bluetooth::{
    BluetoothGATTGetCharacteristics, BluetoothGATTGetDescriptors, BluetoothGATTGetServices,
    BluetoothGATTRegisterEvent, BluetoothGATTSetCharacteristicValue,
    BluetoothGATTSetDescriptorValue, BluetoothGATTUnregisterEvent, CharacteristicValueChangedEvent,
    ClientCharacteristicConfiguration, BLUETOOTH_GATT_FLAG_NONE,
    BLUETOOTH_GATT_FLAG_WRITE_WITHOUT_RESPONSE, BLUETOOTH_GATT_VALUE_CHANGED_EVENT,
    BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION, BTH_LE_GATT_CHARACTERISTIC,
    BTH_LE_GATT_CHARACTERISTIC_VALUE, BTH_LE_GATT_DESCRIPTOR, BTH_LE_GATT_DESCRIPTOR_VALUE,
    BTH_LE_GATT_EVENT_TYPE, BTH_LE_GATT_SERVICE, BTH_LE_UUID,
};

use super::Handle;

/// A synchronous service handle and its optional notification registration.
/// The registration cannot be detached and is dropped before the handle.
pub struct GattFile {
    // Rust drops fields in declaration order. Keep the event first even when
    // callers drop the file without explicitly unregistering.
    event: Option<GattEvent>,
    handle: Handle,
}

impl GattFile {
    pub fn new(handle: Handle) -> io::Result<Self> {
        handle.require_synchronous()?;
        Ok(Self {
            event: None,
            handle,
        })
    }

    pub fn is_listening(&self) -> bool {
        self.event.is_some()
    }

    pub fn gatt_unregister(&mut self) {
        drop(self.event.take());
    }
}

/// `HRESULT_FROM_WIN32(ERROR_MORE_DATA)`: the size query's answer.
const MORE_DATA: HRESULT = 0x8007_00ea_u32 as HRESULT;

fn check(hr: HRESULT) -> io::Result<()> {
    if hr >= 0 {
        return Ok(());
    }
    let code = hr as u32;
    if code & 0xffff_0000 == 0x8007_0000 {
        return Err(io::Error::from_raw_os_error((code & 0xffff) as i32));
    }
    Err(io::Error::other(format!("Bluetooth LE error {code:#010x}")))
}

// Only OS-returned attribute structs reach this decoder. Safe callers cannot
// construct the opaque attribute types or hand us a windows-sys union.
fn uuid(u: &BTH_LE_UUID) -> u128 {
    if u.IsShortUuid {
        // SAFETY: Windows initialized ShortUuid for this OS-returned short UUID.
        let short = unsafe { u.Value.ShortUuid } as u128;
        0x0000_0000_0000_1000_8000_0080_5f9b_34fb | short << 96
    } else {
        // SAFETY: Windows initialized LongUuid for this OS-returned long UUID.
        let g = unsafe { &u.Value.LongUuid };
        ((g.data1 as u128) << 96)
            | ((g.data2 as u128) << 80)
            | ((g.data3 as u128) << 64)
            | u64::from_be_bytes(g.data4) as u128
    }
}

/// An OS-returned service; callers cannot forge its attribute data or UUID.
///
/// ```compile_fail
/// let _: rzsys::dev::GattServiceInfo = Default::default();
/// ```
#[derive(Clone, Copy)]
pub struct GattServiceInfo {
    raw: BTH_LE_GATT_SERVICE,
    uuid: u128,
}

impl GattServiceInfo {
    pub fn uuid(&self) -> u128 {
        self.uuid
    }
}

/// An OS-returned characteristic with a decoded UUID.
///
/// ```compile_fail
/// let _: rzsys::dev::GattCharacteristic =
///     windows_sys::Win32::Devices::Bluetooth::BTH_LE_GATT_CHARACTERISTIC::default();
/// ```
#[derive(Clone, Copy)]
pub struct GattCharacteristic {
    raw: BTH_LE_GATT_CHARACTERISTIC,
    uuid: u128,
}

impl GattCharacteristic {
    pub fn uuid(&self) -> u128 {
        self.uuid
    }
    pub fn is_notifiable(&self) -> bool {
        self.raw.IsNotifiable
    }
}

/// An OS-returned descriptor. Its raw union and attributes stay private.
///
/// ```compile_fail
/// fn forge(desc: &mut rzsys::dev::GattDescriptor) {
///     desc.raw.DescriptorUuid.IsShortUuid = false;
/// }
/// ```
#[derive(Clone, Copy)]
pub struct GattDescriptor {
    raw: BTH_LE_GATT_DESCRIPTOR,
    uuid: u128,
}

impl GattDescriptor {
    pub fn uuid(&self) -> u128 {
        self.uuid
    }
    pub fn is_client_configuration(&self) -> bool {
        self.raw.DescriptorType == ClientCharacteristicConfiguration
    }
}

fn listed<T: Default + Clone>(
    mut call: impl FnMut(u16, *mut T, &mut u16) -> HRESULT,
) -> io::Result<Vec<T>> {
    let mut n = 0u16;
    let hr = call(0, null_mut(), &mut n);
    if hr != MORE_DATA && hr < 0 {
        check(hr)?;
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut v = vec![T::default(); n as usize];
    let mut got = 0u16;
    check(call(n, v.as_mut_ptr(), &mut got))?;
    v.truncate(got as usize);
    Ok(v)
}

impl GattFile {
    pub fn gatt_services(&mut self) -> io::Result<Vec<GattServiceInfo>> {
        let raw: Vec<BTH_LE_GATT_SERVICE> = listed(|n, buf, got| {
            // SAFETY: The size query uses null; the fill uses a vector of n
            // initialized writable entries, and `got` is writable.
            unsafe {
                BluetoothGATTGetServices(self.handle.raw(), n, buf, got, BLUETOOTH_GATT_FLAG_NONE)
            }
        })?;
        Ok(raw
            .into_iter()
            .map(|raw| GattServiceInfo {
                uuid: uuid(&raw.ServiceUuid),
                raw,
            })
            .collect())
    }

    pub fn gatt_characteristics(
        &mut self,
        svc: &GattServiceInfo,
    ) -> io::Result<Vec<GattCharacteristic>> {
        let raw: Vec<BTH_LE_GATT_CHARACTERISTIC> = listed(|n, buf, got| {
            // SAFETY: Service and outputs are live; `listed` allocates n entries.
            unsafe {
                BluetoothGATTGetCharacteristics(
                    self.handle.raw(),
                    &svc.raw,
                    n,
                    buf,
                    got,
                    BLUETOOTH_GATT_FLAG_NONE,
                )
            }
        })?;
        Ok(raw
            .into_iter()
            .map(|raw| GattCharacteristic {
                uuid: uuid(&raw.CharacteristicUuid),
                raw,
            })
            .collect())
    }

    pub fn gatt_descriptors(&mut self, ch: &GattCharacteristic) -> io::Result<Vec<GattDescriptor>> {
        let raw: Vec<BTH_LE_GATT_DESCRIPTOR> = listed(|n, buf, got| {
            // SAFETY: Characteristic and outputs are live; `listed` allocates n entries.
            unsafe {
                BluetoothGATTGetDescriptors(
                    self.handle.raw(),
                    &ch.raw,
                    n,
                    buf,
                    got,
                    BLUETOOTH_GATT_FLAG_NONE,
                )
            }
        })?;
        Ok(raw
            .into_iter()
            .map(|raw| GattDescriptor {
                uuid: uuid(&raw.DescriptorUuid),
                raw,
            })
            .collect())
    }

    pub fn gatt_subscribe(&mut self, desc: &GattDescriptor, notify: bool) -> io::Result<()> {
        if !desc.is_client_configuration() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a client configuration descriptor",
            ));
        }
        let value = subscription_value(desc, notify);
        // SAFETY: The descriptor came from Windows. The value is initialized
        // here with DataSize zero and the CCCD union variant, so the API cannot
        // read any variable-length data past this fixed-size allocation.
        check(unsafe {
            BluetoothGATTSetDescriptorValue(
                self.handle.raw(),
                &desc.raw,
                &value,
                BLUETOOTH_GATT_FLAG_NONE,
            )
        })
    }

    pub fn gatt_write(&mut self, ch: &GattCharacteristic, bytes: &[u8]) -> io::Result<()> {
        let data_size = u32::try_from(bytes.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        // DataSize, then the bytes; u32 storage keeps it aligned.
        let size = size_of::<u32>()
            .checked_add(bytes.len().max(1))
            .ok_or(io::ErrorKind::InvalidInput)?;
        let mut buf = vec![0u32; size.div_ceil(4)];
        let value = buf.as_mut_ptr().cast::<BTH_LE_GATT_CHARACTERISTIC_VALUE>();
        // SAFETY: The allocation covers the header and every data byte.
        unsafe {
            (*value).DataSize = data_size;
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                addr_of_mut!((*value).Data).cast::<u8>(),
                bytes.len(),
            );
        }
        // Without response when the characteristic takes it, as Synapse.
        let flags = if ch.raw.IsWritableWithoutResponse {
            BLUETOOTH_GATT_FLAG_WRITE_WITHOUT_RESPONSE
        } else {
            BLUETOOTH_GATT_FLAG_NONE
        };
        // SAFETY: Characteristic and value allocation stay live through call.
        check(unsafe {
            BluetoothGATTSetCharacteristicValue(self.handle.raw(), &ch.raw, value, 0, flags)
        })
    }

    pub fn gatt_register(
        &mut self,
        ch: &GattCharacteristic,
        inbox: &GattNotifications,
    ) -> io::Result<()> {
        if self.event.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "GATT notifications are already registered",
            ));
        }
        let reg = BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION {
            NumCharacteristics: 1,
            Characteristics: [ch.raw],
        };
        let mut event: isize = 0;
        let keepalive = inbox.0.clone();
        // SAFETY: Registration data lives through the call. The event guard
        // holds the callback context and stays inside this owner, so unregister
        // runs before its service handle closes. As in the original code, this
        // relies on successful unregister waiting for all callbacks to finish.
        check(unsafe {
            BluetoothGATTRegisterEvent(
                self.handle.raw(),
                CharacteristicValueChangedEvent,
                addr_of!(reg).cast(),
                Some(on_change),
                Arc::as_ptr(&keepalive).cast(),
                &mut event,
                BLUETOOTH_GATT_FLAG_NONE,
            )
        })?;
        self.event = Some(GattEvent {
            raw: event,
            keepalive: Some(keepalive),
        });
        Ok(())
    }
}

fn subscription_value(desc: &GattDescriptor, notify: bool) -> BTH_LE_GATT_DESCRIPTOR_VALUE {
    let mut value = BTH_LE_GATT_DESCRIPTOR_VALUE {
        DescriptorType: ClientCharacteristicConfiguration,
        DescriptorUuid: desc.raw.DescriptorUuid,
        ..Default::default()
    };
    // Writing a union field is safe; the descriptor type says which.
    if notify {
        value
            .Anonymous
            .ClientCharacteristicConfiguration
            .IsSubscribeToNotification = true;
    } else {
        value
            .Anonymous
            .ClientCharacteristicConfiguration
            .IsSubscribeToIndication = true;
    }
    value
}

#[derive(Default)]
struct Inbox {
    queue: Mutex<VecDeque<Vec<u8>>>,
    ready: Condvar,
}

impl Inbox {
    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<Vec<u8>>> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Notifications from the Windows callback thread.
#[derive(Default)]
pub struct GattNotifications(Arc<Inbox>);

impl GattNotifications {
    pub fn clear(&self) {
        self.0.lock().clear();
    }

    pub fn next(&self, timeout: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut queue = self.0.lock();
        loop {
            if let Some(p) = queue.pop_front() {
                return Some(p);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            queue = self
                .0
                .ready
                .wait_timeout(queue, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

/// Registration ends before the callback context is released.
struct GattEvent {
    raw: isize,
    keepalive: Option<Arc<Inbox>>,
}

impl Drop for GattEvent {
    fn drop(&mut self) {
        // If unregister fails, keep the callback context alive rather than
        // risk a dangling pointer.
        // SAFETY: `raw` is owned by this guard. As in the original code, we
        // assume successful unregister waits for all callbacks to finish before
        // releasing the context; this synchronization is not documented by Microsoft.
        let hr = unsafe { BluetoothGATTUnregisterEvent(self.raw, BLUETOOTH_GATT_FLAG_NONE) };
        if hr < 0 {
            if let Some(context) = self.keepalive.take() {
                let _ = Arc::into_raw(context);
            }
        }
    }
}

unsafe extern "system" fn on_change(
    kind: BTH_LE_GATT_EVENT_TYPE,
    param: *const c_void,
    context: *const c_void,
) {
    if kind != CharacteristicValueChangedEvent || param.is_null() || context.is_null() {
        return;
    }
    // SAFETY: Windows supplies this event structure for this callback kind.
    let event = unsafe { &*param.cast::<BLUETOOTH_GATT_VALUE_CHANGED_EVENT>() };
    let value = event.CharacteristicValue;
    if value.is_null() {
        return;
    }
    // SAFETY: Windows owns this value and its in-line data through callback.
    let len = unsafe { (*value).DataSize } as usize;
    // SAFETY: The in-line data has DataSize bytes per the GATT callback API.
    let data = unsafe { std::slice::from_raw_parts(addr_of!((*value).Data).cast::<u8>(), len) };
    // SAFETY: This pointer comes from the guard's retained Arc<Inbox>. Its
    // lifetime relies on the inherited assumption that successful unregister
    // waits for all callbacks; failure retains the Arc indefinitely.
    let inbox = unsafe { &*context.cast::<Inbox>() };
    inbox.lock().push_back(data.to_vec());
    inbox.ready.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_has_no_variable_data_and_selects_exactly_one_cccd_flag() {
        let raw = BTH_LE_GATT_DESCRIPTOR {
            DescriptorType: ClientCharacteristicConfiguration,
            ..Default::default()
        };
        let desc = GattDescriptor {
            raw,
            uuid: uuid(&raw.DescriptorUuid),
        };
        for notify in [false, true] {
            let value = subscription_value(&desc, notify);
            assert_eq!(value.DataSize, 0);
            assert_eq!(value.DescriptorType, ClientCharacteristicConfiguration);
            // SAFETY: subscription_value constructs the CCCD union variant.
            let flags = unsafe { value.Anonymous.ClientCharacteristicConfiguration };
            assert_eq!(flags.IsSubscribeToNotification, notify);
            assert_eq!(flags.IsSubscribeToIndication, !notify);
        }
    }
}

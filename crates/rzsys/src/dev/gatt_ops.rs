//! Bluetooth GATT calls and callback lifetime management.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::mem::{align_of, offset_of, size_of};
use std::ptr::{addr_of, addr_of_mut, null_mut, without_provenance};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows_sys::core::HRESULT;
use windows_sys::Win32::Devices::Bluetooth::{
    BluetoothGATTGetCharacteristics, BluetoothGATTGetDescriptors, BluetoothGATTGetServices,
    BluetoothGATTRegisterEvent, BluetoothGATTSetCharacteristicValue,
    BluetoothGATTSetDescriptorValue, BluetoothGATTUnregisterEvent, CharacteristicValueChangedEvent,
    ClientCharacteristicConfiguration, BLUETOOTH_GATT_FLAG_NONE,
    BLUETOOTH_GATT_FLAG_WRITE_WITHOUT_RESPONSE, BLUETOOTH_GATT_VALUE_CHANGED_EVENT,
    BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION, BTH_LE_GATT_CHARACTERISTIC,
    BTH_LE_GATT_CHARACTERISTIC_VALUE, BTH_LE_GATT_DESCRIPTOR, BTH_LE_GATT_DESCRIPTOR_TYPE,
    BTH_LE_GATT_DESCRIPTOR_VALUE, BTH_LE_GATT_EVENT_TYPE, BTH_LE_GATT_SERVICE, BTH_LE_UUID,
    BTH_LE_UUID_0,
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

// The attribute structures Windows fills, with their BOOLEAN flags as the
// bytes they are. windows-sys 0.61 declares a BOOLEAN as a Rust `bool`, and a
// `bool` that holds any byte but 0 or 1 is undefined behaviour; nothing
// documents that the Bluetooth stack writes only those two into these flags.
// So Windows writes into these types, a flag is read as `!= 0`, and a pointer
// is cast to the windows-sys type only to hand it to Windows. The layouts are
// the windows-sys ones field for field (a `bool` and a `u8` have the same
// size and alignment), which the assertions below check.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawUuid {
    is_short: u8,
    value: BTH_LE_UUID_0,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawService {
    uuid: RawUuid,
    attribute_handle: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawCharacteristic {
    service_handle: u16,
    uuid: RawUuid,
    attribute_handle: u16,
    value_handle: u16,
    is_broadcastable: u8,
    is_readable: u8,
    is_writable: u8,
    is_writable_without_response: u8,
    is_signed_writable: u8,
    is_notifiable: u8,
    is_indicatable: u8,
    has_extended_properties: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawDescriptor {
    service_handle: u16,
    characteristic_handle: u16,
    descriptor_type: BTH_LE_GATT_DESCRIPTOR_TYPE,
    uuid: RawUuid,
    attribute_handle: u16,
}

/// `BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION` for one characteristic.
#[repr(C)]
struct RawRegistration {
    count: u16,
    characteristics: [RawCharacteristic; 1],
}

macro_rules! same_layout {
    ($ours:ty, $theirs:ty { $($field:ident = $their_field:ident),* $(,)? }) => {
        const _: () = {
            assert!(size_of::<$ours>() == size_of::<$theirs>());
            assert!(align_of::<$ours>() == align_of::<$theirs>());
            $(assert!(offset_of!($ours, $field) == offset_of!($theirs, $their_field));)*
        };
    };
}

same_layout!(RawUuid, BTH_LE_UUID { is_short = IsShortUuid, value = Value });
same_layout!(RawService, BTH_LE_GATT_SERVICE {
    uuid = ServiceUuid,
    attribute_handle = AttributeHandle,
});
same_layout!(RawCharacteristic, BTH_LE_GATT_CHARACTERISTIC {
    service_handle = ServiceHandle,
    uuid = CharacteristicUuid,
    attribute_handle = AttributeHandle,
    value_handle = CharacteristicValueHandle,
    is_broadcastable = IsBroadcastable,
    is_readable = IsReadable,
    is_writable = IsWritable,
    is_writable_without_response = IsWritableWithoutResponse,
    is_signed_writable = IsSignedWritable,
    is_notifiable = IsNotifiable,
    is_indicatable = IsIndicatable,
    has_extended_properties = HasExtendedProperties,
});
same_layout!(RawDescriptor, BTH_LE_GATT_DESCRIPTOR {
    service_handle = ServiceHandle,
    characteristic_handle = CharacteristicHandle,
    descriptor_type = DescriptorType,
    uuid = DescriptorUuid,
    attribute_handle = AttributeHandle,
});
same_layout!(RawRegistration, BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION {
    count = NumCharacteristics,
    characteristics = Characteristics,
});

// Only OS-returned attribute structs reach this decoder. Safe callers cannot
// construct the opaque attribute types or hand us a windows-sys union.
fn uuid(u: &RawUuid) -> u128 {
    if u.is_short != 0 {
        // SAFETY: Windows initialized ShortUuid for this OS-returned short UUID.
        let short = unsafe { u.value.ShortUuid } as u128;
        0x0000_0000_0000_1000_8000_0080_5f9b_34fb | short << 96
    } else {
        // SAFETY: Windows initialized LongUuid for this OS-returned long UUID.
        let g = unsafe { &u.value.LongUuid };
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
    raw: RawService,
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
    raw: RawCharacteristic,
    uuid: u128,
}

impl GattCharacteristic {
    pub fn uuid(&self) -> u128 {
        self.uuid
    }
    pub fn is_notifiable(&self) -> bool {
        self.raw.is_notifiable != 0
    }
}

/// An OS-returned descriptor. Its raw union and attributes stay private.
///
/// ```compile_fail
/// fn forge(desc: &mut rzsys::dev::GattDescriptor) {
///     desc.raw.uuid.is_short = 0;
/// }
/// ```
#[derive(Clone, Copy)]
pub struct GattDescriptor {
    raw: RawDescriptor,
    uuid: u128,
}

impl GattDescriptor {
    pub fn uuid(&self) -> u128 {
        self.uuid
    }
    pub fn is_client_configuration(&self) -> bool {
        self.raw.descriptor_type == ClientCharacteristicConfiguration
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
        let raw = listed(|n, buf: *mut RawService, got| {
            // SAFETY: The size query uses null; the fill uses a vector of n
            // initialized writable entries, and `got` is writable. The
            // entries have the layout of BTH_LE_GATT_SERVICE (`same_layout`).
            unsafe {
                BluetoothGATTGetServices(
                    self.handle.raw(),
                    n,
                    buf.cast(),
                    got,
                    BLUETOOTH_GATT_FLAG_NONE,
                )
            }
        })?;
        Ok(raw
            .into_iter()
            .map(|raw| GattServiceInfo {
                uuid: uuid(&raw.uuid),
                raw,
            })
            .collect())
    }

    pub fn gatt_characteristics(
        &mut self,
        svc: &GattServiceInfo,
    ) -> io::Result<Vec<GattCharacteristic>> {
        let raw = listed(|n, buf: *mut RawCharacteristic, got| {
            // SAFETY: Service and outputs are live; `listed` allocates n
            // entries. Both have their windows-sys layouts (`same_layout`).
            unsafe {
                BluetoothGATTGetCharacteristics(
                    self.handle.raw(),
                    addr_of!(svc.raw).cast(),
                    n,
                    buf.cast(),
                    got,
                    BLUETOOTH_GATT_FLAG_NONE,
                )
            }
        })?;
        Ok(raw
            .into_iter()
            .map(|raw| GattCharacteristic {
                uuid: uuid(&raw.uuid),
                raw,
            })
            .collect())
    }

    pub fn gatt_descriptors(&mut self, ch: &GattCharacteristic) -> io::Result<Vec<GattDescriptor>> {
        let raw = listed(|n, buf: *mut RawDescriptor, got| {
            // SAFETY: Characteristic and outputs are live; `listed` allocates
            // n entries. Both have their windows-sys layouts (`same_layout`).
            unsafe {
                BluetoothGATTGetDescriptors(
                    self.handle.raw(),
                    addr_of!(ch.raw).cast(),
                    n,
                    buf.cast(),
                    got,
                    BLUETOOTH_GATT_FLAG_NONE,
                )
            }
        })?;
        Ok(raw
            .into_iter()
            .map(|raw| GattDescriptor {
                uuid: uuid(&raw.uuid),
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
        // SAFETY: The descriptor came from Windows and has the layout of
        // BTH_LE_GATT_DESCRIPTOR (`same_layout`). The value is initialized
        // here with DataSize zero and the CCCD union variant, so the API cannot
        // read any variable-length data past this fixed-size allocation.
        check(unsafe {
            BluetoothGATTSetDescriptorValue(
                self.handle.raw(),
                addr_of!(desc.raw).cast(),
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
        let flags = if ch.raw.is_writable_without_response != 0 {
            BLUETOOTH_GATT_FLAG_WRITE_WITHOUT_RESPONSE
        } else {
            BLUETOOTH_GATT_FLAG_NONE
        };
        // SAFETY: Characteristic and value allocation stay live through call;
        // the characteristic has its windows-sys layout (`same_layout`).
        check(unsafe {
            BluetoothGATTSetCharacteristicValue(
                self.handle.raw(),
                addr_of!(ch.raw).cast(),
                value,
                0,
                flags,
            )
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
        let reg = RawRegistration {
            count: 1,
            characteristics: [ch.raw],
        };
        let mut event: isize = 0;
        // Listed before Windows can call back, and taken off the list again
        // by the guard, or here when nothing was registered.
        let id = listen(&inbox.0);
        // SAFETY: Registration data lives through the call and has the layout
        // of BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION (`same_layout`).
        // The callback is a plain function and its context a number it never
        // dereferences (`on_change`), so neither can dangle, whenever Windows
        // calls. The event guard stays inside this owner, so unregister runs
        // before its service handle closes.
        let registered = check(unsafe {
            BluetoothGATTRegisterEvent(
                self.handle.raw(),
                CharacteristicValueChangedEvent,
                addr_of!(reg).cast(),
                Some(on_change),
                without_provenance(id),
                &mut event,
                BLUETOOTH_GATT_FLAG_NONE,
            )
        });
        if let Err(e) = registered {
            unlisten(id);
            return Err(e);
        }
        self.event = Some(GattEvent { raw: event, id });
        Ok(())
    }
}

fn subscription_value(desc: &GattDescriptor, notify: bool) -> BTH_LE_GATT_DESCRIPTOR_VALUE {
    let mut value = BTH_LE_GATT_DESCRIPTOR_VALUE {
        DescriptorType: ClientCharacteristicConfiguration,
        DescriptorUuid: BTH_LE_UUID {
            IsShortUuid: desc.raw.uuid.is_short != 0,
            Value: desc.raw.uuid.value,
        },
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

/// The notifications a queue holds at most. A request's answer is a
/// handful of them and the reader takes them as they come, so only a device
/// that floods a queue nobody reads gets here: the oldest is dropped then,
/// the newest being the likeliest answer to what was just asked.
const QUEUE_MAX: usize = 256;

/// The longest value of a GATT attribute, in bytes (Bluetooth Core
/// Specification, Vol 3, Part F, 3.2.9).
const VALUE_MAX: usize = 512;

#[derive(Default)]
struct Inbox {
    queue: Mutex<VecDeque<Vec<u8>>>,
    ready: Condvar,
}

impl Inbox {
    fn lock(&self) -> MutexGuard<'_, VecDeque<Vec<u8>>> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, value: Vec<u8>) {
        let mut queue = self.lock();
        if queue.len() >= QUEUE_MAX {
            queue.pop_front();
        }
        queue.push_back(value);
        drop(queue);
        self.ready.notify_all();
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

// The inboxes of the live registrations, by the id each one's callback gets
// as its context. Microsoft's documentation of BluetoothGATTUnregisterEvent
// does not say whether it waits for a callback that is running, or whether
// one can still start after it returns, so the context is not a pointer the
// callback would have to trust: it is a number, looked up here. A callback
// of a registration that is gone finds nothing and returns. Ids are never
// used again, so a late callback cannot reach a later registration either.
static LISTENERS: Mutex<Vec<(usize, Arc<Inbox>)>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

fn listeners() -> MutexGuard<'static, Vec<(usize, Arc<Inbox>)>> {
    LISTENERS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lists `inbox` and returns the id its callback is registered with.
fn listen(inbox: &Arc<Inbox>) -> usize {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    listeners().push((id, inbox.clone()));
    id
}

/// Takes the registration `id` off the list. The callback queues under the
/// list's lock, so once this returns nothing of that registration is queued
/// any more.
fn unlisten(id: usize) {
    listeners().retain(|(listed, _)| *listed != id);
}

/// A registration: dropped, its callbacks do nothing, then it is unregistered.
struct GattEvent {
    raw: isize,
    id: usize,
}

impl Drop for GattEvent {
    fn drop(&mut self) {
        unlisten(self.id);
        // SAFETY: `raw` is this guard's own registration, unregistered once.
        // Nothing here depends on the result, or on whether Windows waits for
        // a running callback: the callback owns nothing of this guard.
        unsafe { BluetoothGATTUnregisterEvent(self.raw, BLUETOOTH_GATT_FLAG_NONE) };
    }
}

unsafe extern "system" fn on_change(
    kind: BTH_LE_GATT_EVENT_TYPE,
    param: *const c_void,
    context: *const c_void,
) {
    if kind != CharacteristicValueChangedEvent || param.is_null() {
        return;
    }
    // SAFETY: Windows supplies this event structure for this callback kind.
    let event = unsafe { &*param.cast::<BLUETOOTH_GATT_VALUE_CHANGED_EVENT>() };
    let value = event.CharacteristicValue;
    if value.is_null() {
        return;
    }
    // SAFETY: Windows owns this value through the callback; its header, the
    // DataSize field, is there whatever the data's length.
    let len = unsafe { (*value).DataSize } as usize;
    // The data must fit the buffer Windows says the value has, and a GATT
    // value's longest length. `CharacteristicValueDataSize` is documented as
    // "the size, in bytes, of CharacteristicValue" without saying whether
    // that counts the DataSize field, so the check is the one that holds
    // either way; a value that fails it is dropped, not cut.
    if len > VALUE_MAX || len > event.CharacteristicValueDataSize {
        return;
    }
    // SAFETY: The in-line data has DataSize bytes per the GATT callback API,
    // checked above against the buffer's size as the event gives it.
    let data = unsafe { std::slice::from_raw_parts(addr_of!((*value).Data).cast::<u8>(), len) };
    // The context is the registration's id, never dereferenced.
    let id = context.addr();
    let listeners = listeners();
    if let Some((_, inbox)) = listeners.iter().find(|(listed, _)| *listed == id) {
        inbox.push(data.to_vec());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_has_no_variable_data_and_selects_exactly_one_cccd_flag() {
        let raw = RawDescriptor {
            descriptor_type: ClientCharacteristicConfiguration,
            ..Default::default()
        };
        let desc = GattDescriptor {
            raw,
            uuid: uuid(&raw.uuid),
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

    #[test]
    fn flags_are_bytes_and_any_but_zero_is_set() {
        // A flag Windows wrote as another byte than 1 is still a flag set.
        let mut raw = RawCharacteristic {
            is_notifiable: 0x10,
            ..Default::default()
        };
        raw.uuid.is_short = 0xff;
        raw.uuid.value.ShortUuid = 0x2a19;
        let ch = GattCharacteristic {
            raw,
            uuid: uuid(&raw.uuid),
        };
        assert!(ch.is_notifiable());
        assert_eq!(ch.uuid(), 0x0000_2a19_0000_1000_8000_0080_5f9b_34fb);
        assert!(!GattCharacteristic {
            raw: RawCharacteristic::default(),
            uuid: 0
        }
        .is_notifiable());
        // A long UUID, as Windows lays a GUID out.
        let mut long = RawUuid::default();
        long.value.LongUuid =
            windows_sys::core::GUID::from_u128(0x52401523_f97c_7f90_0e7f_6c6f4e36db1c);
        assert_eq!(uuid(&long), 0x52401523_f97c_7f90_0e7f_6c6f4e36db1c);
    }

    /// Calls the callback as Windows does, for the registration `id`: a
    /// value of `data` whose DataSize says `claimed` bytes, in a buffer the
    /// event gives as `buffer` bytes.
    fn fire(id: usize, data: &[u8], claimed: usize, buffer: usize) {
        let mut store = vec![0u32; (size_of::<u32>() + data.len().max(1)).div_ceil(4)];
        let value = store
            .as_mut_ptr()
            .cast::<BTH_LE_GATT_CHARACTERISTIC_VALUE>();
        // SAFETY: The allocation covers the header and every data byte.
        unsafe {
            (*value).DataSize = claimed as u32;
            std::ptr::copy_nonoverlapping(
                data.as_ptr(),
                addr_of_mut!((*value).Data).cast::<u8>(),
                data.len(),
            );
        }
        let event = BLUETOOTH_GATT_VALUE_CHANGED_EVENT {
            ChangedAttributeHandle: 1,
            CharacteristicValueDataSize: buffer,
            CharacteristicValue: value,
        };
        // SAFETY: The event and its value live through the call, as when
        // Windows makes it. Every test passes a `claimed` that is refused
        // before the data is read, or no more than `data.len()`.
        unsafe {
            on_change(
                CharacteristicValueChangedEvent,
                addr_of!(event).cast(),
                without_provenance(id),
            )
        };
    }

    const NOW: Duration = Duration::ZERO;

    #[test]
    fn the_callback_queues_only_values_that_fit_their_buffer() {
        let inbox = GattNotifications::default();
        let id = listen(&inbox.0);
        // The buffer's size with the DataSize field counted, and without.
        fire(id, b"abc", 3, size_of::<u32>() + 3);
        fire(id, b"de", 2, 2);
        fire(id, b"", 0, size_of::<u32>());
        assert_eq!(inbox.next(NOW).as_deref(), Some(&b"abc"[..]));
        assert_eq!(inbox.next(NOW).as_deref(), Some(&b"de"[..]));
        assert_eq!(inbox.next(NOW).as_deref(), Some(&b""[..]));
        // A DataSize past the buffer, or past any GATT value: dropped.
        fire(id, b"abc", 4, 3);
        fire(id, b"abc", u32::MAX as usize, 3);
        let long = vec![7u8; VALUE_MAX + 1];
        fire(id, &long, long.len(), size_of::<u32>() + long.len());
        assert_eq!(inbox.next(NOW), None);
        fire(id, &long[1..], VALUE_MAX, size_of::<u32>() + VALUE_MAX);
        assert_eq!(inbox.next(NOW).map(|v| v.len()), Some(VALUE_MAX));
        // Not an event, or no value.
        let event = BLUETOOTH_GATT_VALUE_CHANGED_EVENT::default();
        // SAFETY: The callback reads no value from a null pointer.
        unsafe {
            on_change(
                CharacteristicValueChangedEvent,
                null_mut(),
                without_provenance(id),
            );
            on_change(
                CharacteristicValueChangedEvent,
                addr_of!(event).cast(),
                without_provenance(id),
            );
        }
        assert_eq!(inbox.next(NOW), None);
        unlisten(id);
    }

    #[test]
    fn a_callback_after_its_registration_ended_queues_nothing() {
        let inbox = GattNotifications::default();
        let id = listen(&inbox.0);
        let other = GattNotifications::default();
        let other_id = listen(&other.0);
        assert_ne!(id, other_id);
        fire(id, b"a", 1, 5);
        unlisten(id);
        // Windows calling late, or with a context nothing listens under.
        fire(id, b"late", 4, 8);
        fire(0, b"none", 4, 8);
        assert_eq!(inbox.next(NOW).as_deref(), Some(&b"a"[..]));
        assert_eq!(inbox.next(NOW), None);
        // The inbox itself outlives its registration: nothing dangles.
        assert_eq!(Arc::strong_count(&inbox.0), 1);
        // The other registration is untouched, and a new one of the same
        // inbox gets an id of its own.
        fire(other_id, b"b", 1, 5);
        assert_eq!(other.next(NOW).as_deref(), Some(&b"b"[..]));
        let again = listen(&inbox.0);
        assert!(again != id && again != other_id);
        unlisten(again);
        unlisten(other_id);
        assert_eq!(Arc::strong_count(&other.0), 1);
    }

    #[test]
    fn a_full_queue_drops_its_oldest_notification() {
        let inbox = GattNotifications::default();
        let id = listen(&inbox.0);
        for i in 0..QUEUE_MAX + 2 {
            fire(id, &(i as u16).to_le_bytes(), 2, 6);
        }
        unlisten(id);
        assert_eq!(inbox.0.lock().len(), QUEUE_MAX);
        assert_eq!(inbox.next(NOW), Some(2u16.to_le_bytes().to_vec()));
        inbox.clear();
        assert_eq!(inbox.next(NOW), None);
    }
}

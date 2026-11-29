//! These checks are type-checked by the Windows `clippy --all-targets` pass;
//! they do not depend on executing a Windows test binary or running rustdoc.

use super::{
    Event, GattCharacteristic, GattDescriptor, GattFile, GattNotifications, GattServiceInfo,
    Handle, NamedMutex, OverlappedFile, ReadPort,
};
use std::io;

// A forbidden implementation creates two candidates for the inferred marker
// type and makes compilation fail. Without it only the () candidate exists.
macro_rules! assert_not_impl {
    ($ty:ty: $bound:path) => {
        const _: fn() = || {
            trait AmbiguousIfImpl<Marker> {
                fn check() {}
            }
            impl<T: ?Sized> AmbiguousIfImpl<()> for T {}
            struct IfImpl;
            impl<T: ?Sized + $bound> AmbiguousIfImpl<IfImpl> for T {}
            let _ = <$ty as AmbiguousIfImpl<_>>::check;
        };
    };
}

assert_not_impl!(Handle: Sync);
assert_not_impl!(OverlappedFile: Sync);
assert_not_impl!(ReadPort: Send);
assert_not_impl!(ReadPort: Sync);
assert_not_impl!(NamedMutex: Send);
assert_not_impl!(NamedMutex: Sync);
assert_not_impl!(GattFile: Sync);

// Opaque OS attributes must not gain a constructor through Default or From.
assert_not_impl!(GattServiceInfo: Default);
assert_not_impl!(GattCharacteristic: Default);
assert_not_impl!(GattDescriptor: Default);
assert_not_impl!(GattServiceInfo: From<windows_sys::Win32::Devices::Bluetooth::BTH_LE_GATT_SERVICE>);
assert_not_impl!(GattCharacteristic: From<windows_sys::Win32::Devices::Bluetooth::BTH_LE_GATT_CHARACTERISTIC>);
assert_not_impl!(GattDescriptor: From<windows_sys::Win32::Devices::Bluetooth::BTH_LE_GATT_DESCRIPTOR>);

const _: fn() = || {
    fn send<T: Send>() {}
    fn send_sync<T: Send + Sync>() {}
    send::<Handle>();
    send::<OverlappedFile>();
    send_sync::<Event>();
};

// The public operation signatures require exclusive access and neither accept
// nor return a completion event. GATT registration remains inside its owner.
const _: fn(&mut OverlappedFile, u32, &mut [u8]) -> io::Result<Option<usize>> =
    OverlappedFile::read_overlapped;
const _: fn(&mut OverlappedFile, u32, &[u8]) -> io::Result<Option<usize>> =
    OverlappedFile::write_overlapped;
const _: fn(&mut OverlappedFile, &[u8], &mut [u8], u32) -> io::Result<usize> =
    OverlappedFile::ks_property;
const _: fn(&Event, &[ReadPort], u32) -> u32 = ReadPort::wait_any;
const _: fn(&mut GattFile, &GattCharacteristic, &GattNotifications) -> io::Result<()> =
    GattFile::gatt_register;

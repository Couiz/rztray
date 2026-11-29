//! What the window's number fields need to know of the sliders of
//! [`super::oled`], [`super::fans`], [`super::argb`], [`super::aio`] and
//! [`super::capture_card`] ([`AccValue`]): their text and what a typed
//! number out of range is called.

use crate::i18n::{self, Quantity};
use crate::model::accessory::AccValue;

/// A slider's value as its field shows it.
pub fn value_text(a: AccValue, n: i32) -> String {
    match a {
        AccValue::OledBrightness
        | AccValue::FanDuty(_)
        | AccValue::AioDuty(_)
        | AccValue::AioBrightness(_)
        | AccValue::Volume(_) => format!("{n} %"),
        AccValue::OledDim => i18n::oled_dim_text(n),
        AccValue::OledLowBattery => i18n::oled_low_battery_text(n),
        AccValue::FanRpm(_) => format!("{n} rpm"),
        AccValue::ArgbLeds(_) => n.to_string(),
    }
}

/// What the field takes, for the out-of-range message.
pub fn quantity(a: AccValue) -> Quantity {
    match a {
        AccValue::OledBrightness
        | AccValue::OledLowBattery
        | AccValue::FanDuty(_)
        | AccValue::AioDuty(_)
        | AccValue::AioBrightness(_)
        | AccValue::Volume(_) => Quantity::Percent,
        AccValue::OledDim => Quantity::Minutes,
        AccValue::FanRpm(_) => Quantity::Rpm,
        AccValue::ArgbLeds(_) => Quantity::Leds,
    }
}

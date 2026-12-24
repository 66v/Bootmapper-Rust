//! ps2avrGB 펌웨어와 주고받는 값의 뜻과 형식을 다룬다.
//!
//! 이 크레이트는 장치에 접근하지 않는다. 바이트 배열을 해석하고 만드는 일과, 어떤 요청을
//! 어떤 순서로 보낼지를 정하는 일만 한다. 그래서 키보드 없이 시험할 수 있다.
//! 실제 통신은 `bm-hid` 가 `transport::FeatureTransport` 를 구현해서 맡는다.

pub mod bootloader;
pub mod custom_layout;
pub mod device_info;
pub mod intel_hex;
pub mod keyboard;
pub mod keys;
pub mod layout;
pub mod macros;
pub mod options;
pub mod protocol;
pub mod quick;
pub mod quick_layout;
pub mod savefile;
pub mod transport;

#[cfg(test)]
mod bootloader_write_tests;
#[cfg(test)]
mod keyboard_write_tests;
#[cfg(test)]
mod sim;

pub use device_info::{DeviceInfo, FirmwareKind, LedChips, LinkStep, ParseError, Recovery, Rgb, SplitLink, RECOVERY_COUNT_MAX};
pub use keyboard::{Keyboard, ReadError, WriteError};
pub use options::{LockKey, Setting, SettingError};
pub use layout::BoardLayout;
pub use transport::FeatureTransport;

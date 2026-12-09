//! 키보드에서 값을 읽어 오는 동작.
//!
//! 여기 있는 함수는 모두 읽기만 한다. 요청 길이는 `protocol` 과 `layout` 의 상수에서만
//! 가져온다. 길이 101(부트매퍼 모드 켜기/끄기)처럼 읽기 요청인데 상태를 바꾸는 값이 있어서,
//! 길이를 직접 숫자로 적지 않는다.

use std::fmt;

use crate::device_info::{DeviceInfo, ParseError};
use crate::layout::{
    BoardLayout, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, DUAL_ACTION_REGION_SIZE, LAYERS,
    QUICK_MACRO_BASE_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_EXTRA_SIZE,
};
use crate::protocol::{get_length, REPORT_ID_OPTION};
use crate::transport::FeatureTransport;

/// 읽기에 실패한 이유.
#[derive(Debug)]
pub enum ReadError<E> {
    /// 통신 자체가 실패했다.
    Transport(E),
    /// 설정 정보를 해석하지 못했다.
    Info(ParseError),
    /// 이 프로그램이 모르는 펌웨어 종류다.
    UnknownFirmware,
    /// 번호가 범위를 벗어났다.
    IndexOutOfRange { index: usize, count: usize },
}

impl<E: fmt::Display> fmt::Display for ReadError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Transport(error) => write!(f, "{error}"),
            ReadError::Info(error) => write!(f, "{error}"),
            ReadError::UnknownFirmware => write!(f, "지원하지 않는 펌웨어 종류입니다"),
            ReadError::IndexOutOfRange { index, count } => {
                write!(f, "번호 {index} 가 범위(0~{}) 밖입니다", count - 1)
            }
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for ReadError<E> {}

/// 통로 하나를 통해 키보드와 이야기한다.
pub struct Keyboard<T: FeatureTransport> {
    transport: T,
}

impl<T: FeatureTransport> Keyboard<T> {
    pub fn new(transport: T) -> Self {
        Keyboard { transport }
    }

    /// 요청 길이 `length` 로 읽고 앞 `size` 바이트만 돌려준다.
    fn read(&self, length: usize, size: usize) -> Result<Vec<u8>, ReadError<T::Error>> {
        let mut data = self
            .transport
            .get_feature(REPORT_ID_OPTION, length)
            .map_err(ReadError::Transport)?;
        data.truncate(size);
        Ok(data)
    }

    /// 펌웨어 버전과 설정 정보.
    pub fn read_info(&self) -> Result<DeviceInfo, ReadError<T::Error>> {
        let data = self.read(get_length::INFO, get_length::INFO)?;
        DeviceInfo::parse(&data).map_err(ReadError::Info)
    }

    /// 설정 정보를 읽어 기판의 크기와 주소를 알아낸다.
    pub fn read_layout(&self) -> Result<BoardLayout, ReadError<T::Error>> {
        let info = self.read_info()?;
        BoardLayout::for_firmware(info.firmware).ok_or(ReadError::UnknownFirmware)
    }

    /// 키맵 전체. 레이어 순서대로 이어 붙인 바이트열이다. (레이어 → 행 → 열)
    pub fn read_keymap(&self, layout: &BoardLayout) -> Result<Vec<u8>, ReadError<T::Error>> {
        let mut keymap = Vec::with_capacity(layout.keymap_size());
        for layer in 0..LAYERS {
            keymap.extend(self.read(layout.keymap_get_length(layer), layout.layer_size())?);
        }
        Ok(keymap)
    }

    /// 듀얼 액션 표 128바이트.
    pub fn read_dual_action(&self) -> Result<Vec<u8>, ReadError<T::Error>> {
        self.read(get_length::DUAL_ACTION, DUAL_ACTION_REGION_SIZE)
    }

    /// 커스텀 매크로 한 칸 168바이트. `index` 는 0부터 센다.
    pub fn read_custom_macro(&self, index: usize) -> Result<Vec<u8>, ReadError<T::Error>> {
        if index >= CUSTOM_MACRO_COUNT {
            return Err(ReadError::IndexOutOfRange { index, count: CUSTOM_MACRO_COUNT });
        }
        self.read(get_length::CUSTOM_MACRO_1 + index, CUSTOM_MACRO_SIZE)
    }

    /// 퀵 매크로 한 칸. `index` 는 0부터 센다.
    ///
    /// `with_extra` 가 참이면 앞 48바이트 뒤에 뒤 28바이트를 이어 붙여 76바이트를 돌려준다.
    /// 뒤 28바이트 영역은 펌웨어 1.5.0 이상에만 있다.
    pub fn read_quick_macro(
        &self,
        index: usize,
        with_extra: bool,
    ) -> Result<Vec<u8>, ReadError<T::Error>> {
        if index >= QUICK_MACRO_COUNT {
            return Err(ReadError::IndexOutOfRange { index, count: QUICK_MACRO_COUNT });
        }
        let mut slot = self.read(get_length::QUICK_MACRO_1 + index, QUICK_MACRO_BASE_SIZE)?;
        if with_extra {
            slot.extend(self.read(get_length::QUICK_MACRO_EXTRA_1 + index, QUICK_MACRO_EXTRA_SIZE)?);
        }
        Ok(slot)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::convert::Infallible;

    use super::*;
    use crate::device_info::FirmwareKind;

    /// 받은 요청을 기록하고, 요청 길이를 첫 바이트에 담아 돌려주는 가짜 통로.
    #[derive(Default)]
    struct FakeTransport {
        requests: RefCell<Vec<(u8, usize)>>,
        writes: RefCell<usize>,
    }

    impl FeatureTransport for &FakeTransport {
        type Error = Infallible;

        fn get_feature(&self, report_id: u8, length: usize) -> Result<Vec<u8>, Infallible> {
            self.requests.borrow_mut().push((report_id, length));
            let mut data = vec![0xEE; length];
            data[0] = length as u8;
            Ok(data)
        }

        fn set_feature(&self, _data: &[u8]) -> Result<(), Infallible> {
            *self.writes.borrow_mut() += 1;
            Ok(())
        }
    }

    fn lengths(fake: &FakeTransport) -> Vec<usize> {
        fake.requests.borrow().iter().map(|&(_, length)| length).collect()
    }

    #[test]
    fn keymap_reads_four_layers_with_the_board_lengths() {
        let fake = FakeTransport::default();
        let layout = BoardLayout::for_firmware(FirmwareKind::GbSplit).unwrap();

        let keymap = Keyboard::new(&fake).read_keymap(&layout).unwrap();

        assert_eq!(lengths(&fake), [121, 122, 123, 124]);
        assert_eq!(keymap.len(), 480);
        // 레이어마다 앞 120바이트만 쓴다. 각 레이어의 첫 바이트가 그 레이어의 요청 길이다.
        assert_eq!([keymap[0], keymap[120], keymap[240], keymap[360]], [121, 122, 123, 124]);
    }

    #[test]
    fn quick_macro_joins_base_and_extra() {
        let fake = FakeTransport::default();

        let slot = Keyboard::new(&fake).read_quick_macro(11, true).unwrap();

        assert_eq!(lengths(&fake), [191, 203]);
        assert_eq!(slot.len(), 76);
        assert_eq!([slot[0], slot[48]], [191, 203]);
    }

    #[test]
    fn quick_macro_without_extra_reads_only_the_base() {
        let fake = FakeTransport::default();

        let slot = Keyboard::new(&fake).read_quick_macro(0, false).unwrap();

        assert_eq!(lengths(&fake), [180]);
        assert_eq!(slot.len(), 48);
    }

    #[test]
    fn custom_macro_and_dual_action_lengths() {
        let fake = FakeTransport::default();
        let keyboard = Keyboard::new(&fake);

        assert_eq!(keyboard.read_custom_macro(0).unwrap().len(), 168);
        assert_eq!(keyboard.read_custom_macro(11).unwrap().len(), 168);
        assert_eq!(keyboard.read_dual_action().unwrap().len(), 128);

        assert_eq!(lengths(&fake), [168, 179, 150]);
    }

    #[test]
    fn out_of_range_index_sends_nothing() {
        let fake = FakeTransport::default();
        let keyboard = Keyboard::new(&fake);

        assert!(matches!(
            keyboard.read_custom_macro(12),
            Err(ReadError::IndexOutOfRange { index: 12, count: 12 })
        ));
        assert!(matches!(
            keyboard.read_quick_macro(12, true),
            Err(ReadError::IndexOutOfRange { index: 12, count: 12 })
        ));
        assert!(fake.requests.borrow().is_empty());
    }

    #[test]
    fn reads_never_toggle_bootmapper_or_write() {
        let fake = FakeTransport::default();
        let keyboard = Keyboard::new(&fake);
        let layout = BoardLayout::for_firmware(FirmwareKind::Gb4uAikon).unwrap();

        keyboard.read_keymap(&layout).unwrap();
        keyboard.read_dual_action().unwrap();
        for index in 0..12 {
            keyboard.read_custom_macro(index).unwrap();
            keyboard.read_quick_macro(index, true).unwrap();
        }

        assert!(!lengths(&fake).contains(&get_length::TOGGLE_BOOTMAPPER));
        assert!(fake.requests.borrow().iter().all(|&(report_id, _)| report_id == REPORT_ID_OPTION));
        assert_eq!(*fake.writes.borrow(), 0);
    }
}

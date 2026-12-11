//! 키보드에서 값을 읽어 오고, 키보드에 값을 쓰는 동작.
//!
//! 요청 길이는 `protocol` 과 `layout` 의 상수에서만 가져온다. 길이 101(부트매퍼 모드
//! 켜기/끄기)처럼 읽기 요청인데 상태를 바꾸는 값이 있어서, 길이를 직접 숫자로 적지 않는다.
//!
//! 이름이 `read_` 로 시작하는 함수는 읽기만 한다. 설정을 쓰는 함수는 셋이고, 모두 쓴 뒤에
//! 다시 읽어서 값이 들어갔는지 확인한다.
//!
//! - `apply_setting`      : 옵션 하나. 8바이트 한 패킷이다.
//! - `write_rainbow`      : 무지개 색 7개.
//! - `write_quick_macros` : 퀵 매크로 12칸 전체.
//!
//! 키맵, 커스텀 매크로, 듀얼 액션은 플래시에 있어서 부트로더로만 쓸 수 있다. 여기서는
//! 키보드를 부트로더로 넘기는 것(`enter_bootloader`)까지만 하고, 쓰는 일은 `bootloader`
//! 모듈이 한다. `restart` 는 설정을 바꾸지 않고 키보드를 재시작한다.

use std::fmt;

use crate::device_info::{DeviceInfo, ParseError, Rgb};
use crate::layout::{
    BoardLayout, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, DUAL_ACTION_REGION_SIZE, LAYERS,
    QUICK_MACRO_BASE_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_EXTRA_SIZE, QUICK_MACRO_SIZE,
};
use crate::options::{Setting, SettingError};
use crate::bootloader::ENTER_AND_STAY;
use crate::protocol::{
    get_length, option_index, ready_length, BOOT_REPORT_HEADER_SIZE, BOOT_REPORT_SIZE,
    OPTION_PACKET_SIZE, REPORT_ID_BOOT, REPORT_ID_OPTION, WRITE_CHUNK_SIZE, WRITE_PADDING,
};
use crate::transport::FeatureTransport;

/// 무지개 색의 개수.
pub const RAINBOW_COLOR_COUNT: usize = 7;

/// `Keyboard::restart` 가 보내는 8바이트.
pub fn restart_packet() -> [u8; OPTION_PACKET_SIZE] {
    [REPORT_ID_OPTION, option_index::BOOTLOADER, 0, 0, 0, 0, 0, 0]
}

/// `Keyboard::enter_bootloader` 가 보내는 8바이트.
pub fn enter_bootloader_packet() -> [u8; OPTION_PACKET_SIZE] {
    [REPORT_ID_OPTION, option_index::BOOTLOADER, ENTER_AND_STAY, 0, 0, 0, 0, 0]
}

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

/// 쓰기에 실패한 이유.
#[derive(Debug)]
pub enum WriteError<E> {
    /// 쓰는 요청이 실패했다.
    Transport(E),
    /// 쓰기 전후에 읽는 요청이 실패했다.
    Read(ReadError<E>),
    /// 옵션 값이 범위를 벗어났다. 아무것도 보내지 않았다.
    Setting(SettingError),
    /// 데이터 길이가 맞지 않는다. 아무것도 보내지 않았다.
    WrongLength { expected: usize, found: usize },
    /// 퀵 매크로를 76바이트로 쓰지 않는 예전 펌웨어다. 아무것도 보내지 않았다.
    FirmwareTooOld { version: (u8, u8, u8) },
    /// 새 형식(2.0.0)의 퀵 매크로를 그 형식을 모르는 펌웨어에 올리려 했다. 아무것도 보내지 않았다.
    NewFormatNotSupported { version: (u8, u8, u8) },
    /// 옵션을 보냈지만 다시 읽은 설정 정보에 그 값이 없다.
    NotApplied,
    /// 무지개 색을 보냈지만 다시 읽은 색이 다르다.
    RainbowMismatch,
    /// 퀵 매크로를 보냈지만 다시 읽은 내용이 다르다. `slots` 는 다른 칸의 번호(0부터)다.
    QuickMacroMismatch { slots: Vec<usize> },
}

impl<E: fmt::Display> fmt::Display for WriteError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::Transport(error) => write!(f, "{error}"),
            WriteError::Read(error) => write!(f, "{error}"),
            WriteError::Setting(error) => write!(f, "{error}"),
            WriteError::WrongLength { expected, found } => {
                write!(f, "데이터가 {expected}바이트여야 하는데 {found}바이트입니다")
            }
            WriteError::FirmwareTooOld { version: (major, minor, patch) } => write!(
                f,
                "펌웨어 {major}.{minor}.{patch} 에는 퀵 매크로를 올릴 수 없습니다. 1.5.0 이상에서만 확인했습니다"
            ),
            WriteError::NewFormatNotSupported { version: (major, minor, patch) } => write!(
                f,
                "쉼이나 칸 이어 쓰기가 든 퀵 매크로는 펌웨어 2.0.0 이상에만 올릴 수 있습니다. 이 키보드는 {major}.{minor}.{patch} 입니다"
            ),
            WriteError::NotApplied => {
                write!(f, "값을 보냈지만 키보드에서 다시 읽은 설정에 반영돼 있지 않습니다")
            }
            WriteError::RainbowMismatch => {
                write!(f, "무지개 색을 보냈지만 키보드에서 다시 읽은 색이 다릅니다")
            }
            WriteError::QuickMacroMismatch { slots } => {
                let numbers: Vec<String> = slots.iter().map(|slot| (slot + 1).to_string()).collect();
                write!(
                    f,
                    "퀵 매크로를 보냈지만 키보드에서 다시 읽은 내용이 다릅니다. 다른 칸: {}",
                    numbers.join(", ")
                )
            }
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for WriteError<E> {}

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

    /// 옵션 하나를 바꾸고, 설정 정보를 다시 읽어 그 값이 들어갔는지 확인한다.
    ///
    /// 돌려주는 값은 바꾼 뒤의 설정 정보다. 값이 범위 밖이면 아무것도 보내지 않는다.
    pub fn apply_setting(&self, setting: &Setting) -> Result<DeviceInfo, WriteError<T::Error>> {
        let packet = setting.packet().map_err(WriteError::Setting)?;
        self.transport.set_feature(&packet).map_err(WriteError::Transport)?;

        let info = self.read_info().map_err(WriteError::Read)?;
        if !setting.is_reflected_in(&info) {
            return Err(WriteError::NotApplied);
        }
        Ok(info)
    }

    /// 키보드를 부트로더로 넘긴다. 이 요청 뒤에 키보드는 USB 에서 사라졌다가 부트로더로 다시 나타난다.
    ///
    /// 예전 클라이언트가 플래시에 쓰기 전에 보내던 것과 같은 8바이트다. 펌웨어는 EEPROM 1번
    /// 바이트에 "부트로더에 머물라"는 표시를 쓰고 재시작한다. 표시는 부트로더가 관리한다.
    ///
    /// 키보드가 응답하기 전에 재시작하면 이 요청은 실패로 돌아온다. 호출하는 쪽은 결과와
    /// 상관없이 부트로더가 나타나는지를 봐야 한다.
    pub fn enter_bootloader(&self) -> Result<(), T::Error> {
        self.transport.set_feature(&enter_bootloader_packet())
    }

    /// 키보드를 재시작한다. 부트로더에 머물지 않고 곧바로 펌웨어로 돌아온다.
    ///
    /// 부트로더로 넘길 때와 같은 명령인데 "머물라"는 표시를 쓰지 않는다. 예전 도구 `gbmgr` 의
    /// `-reset` 과 같다. 요청이 실패로 돌아올 수 있는 것도 같다.
    pub fn restart(&self) -> Result<(), T::Error> {
        self.transport.set_feature(&restart_packet())
    }

    /// 무지개 색 7개를 바꾸고, 설정 정보를 다시 읽어 확인한다.
    ///
    /// 준비 요청을 먼저 보내고, 리포트 ID 2 로 한 번에 쓴다. 펌웨어는 이 쓰기를 8바이트씩
    /// 나눠 받는다. 첫 패킷은 순서를 세는 데만 쓰고, 둘째~넷째 패킷에서 색을 두 개씩,
    /// 다섯째 패킷에서 마지막 색을 받는다. (`ledrender.c` 의 `OPTION_INDEX_COLOR_RAINBOW`)
    pub fn write_rainbow(
        &self,
        colors: &[Rgb; RAINBOW_COLOR_COUNT],
    ) -> Result<DeviceInfo, WriteError<T::Error>> {
        // 색이 든 패킷 뒤는 펌웨어가 모르는 옵션 번호로 채운다. 0 으로 두면 안 된다.
        let mut report = vec![WRITE_PADDING; BOOT_REPORT_SIZE];
        report[..WRITE_CHUNK_SIZE].fill(0);
        report[0] = REPORT_ID_BOOT;
        report[1] = option_index::COLOR_RAINBOW;
        for (number, pair) in colors.chunks(2).enumerate() {
            let start = (number + 1) * WRITE_CHUNK_SIZE;
            let packet = &mut report[start..start + WRITE_CHUNK_SIZE];
            packet.fill(0);
            packet[1] = option_index::COLOR_RAINBOW;
            for (position, color) in pair.iter().enumerate() {
                packet[2 + position * 3..5 + position * 3].copy_from_slice(&color.to_grb());
            }
        }

        self.transport
            .get_feature(REPORT_ID_BOOT, ready_length::RAINBOW)
            .map_err(WriteError::Transport)?;
        self.transport.set_feature(&report).map_err(WriteError::Transport)?;

        let info = self.read_info().map_err(WriteError::Read)?;
        if &info.rainbow != colors {
            return Err(WriteError::RainbowMismatch);
        }
        Ok(info)
    }

    /// 퀵 매크로 12칸을 모두 쓰고, 다시 읽어서 같은지 확인한다.
    ///
    /// `data` 는 칸마다 76바이트씩 12칸, 912바이트다. 항상 앞 48바이트 영역과 뒤 28바이트
    /// 영역을 둘 다 쓴다. 앞 영역만 쓰면 뒤 영역에 예전 내용이 남아 매크로 끝에 엉뚱한 키가
    /// 붙기 때문이다.
    pub fn write_quick_macros(&self, data: &[u8]) -> Result<(), WriteError<T::Error>> {
        let expected = QUICK_MACRO_COUNT * QUICK_MACRO_SIZE;
        if data.len() != expected {
            return Err(WriteError::WrongLength { expected, found: data.len() });
        }
        let info = self.read_info().map_err(WriteError::Read)?;
        if !info.has_quick_macro_extra() {
            return Err(WriteError::FirmwareTooOld { version: info.version });
        }
        // 예전 펌웨어는 머리표와 쉼을 키로 보고 재생한다.
        if crate::quick::uses_new_format(data) && !info.has_quick_macro_v2() {
            return Err(WriteError::NewFormatNotSupported { version: info.version });
        }

        let mut base = Vec::with_capacity(QUICK_MACRO_COUNT * QUICK_MACRO_BASE_SIZE);
        let mut extra = Vec::with_capacity(QUICK_MACRO_COUNT * QUICK_MACRO_EXTRA_SIZE);
        for slot in data.chunks(QUICK_MACRO_SIZE) {
            base.extend_from_slice(&slot[..QUICK_MACRO_BASE_SIZE]);
            extra.extend_from_slice(&slot[QUICK_MACRO_BASE_SIZE..]);
        }
        self.write_quick_region(get_length::QUICK_MACRO_1, QUICK_MACRO_BASE_SIZE, &base)?;
        self.write_quick_region(get_length::QUICK_MACRO_EXTRA_1, QUICK_MACRO_EXTRA_SIZE, &extra)?;

        let mut different = Vec::new();
        for (index, wanted) in data.chunks(QUICK_MACRO_SIZE).enumerate() {
            if self.read_quick_macro(index, true).map_err(WriteError::Read)? != wanted {
                different.push(index);
            }
        }
        if !different.is_empty() {
            return Err(WriteError::QuickMacroMismatch { slots: different });
        }
        Ok(())
    }

    /// 퀵 매크로 영역 하나(앞 영역 또는 뒤 영역)를 처음부터 끝까지 쓴다.
    ///
    /// 한 번의 쓰기는 132바이트로 고정이고, 그중 앞 2바이트를 뺀 130바이트가 준비 요청으로
    /// 고른 칸의 처음부터 **칸 경계를 넘어 이어서** 저장된다. 130 은 칸 크기의 배수가 아니라서
    /// 다음 칸의 앞부분까지 덮는다. 그래서 그 자리에는 0 이 아니라 **다음 칸에 실제로 들어갈
    /// 내용**을 넣는다. 다음 쓰기가 같은 내용을 한 번 더 쓰게 되지만, 펌웨어가 값이 같은
    /// 바이트는 다시 쓰지 않으므로 EEPROM 수명에는 영향이 없다.
    ///
    /// 마지막 쓰기는 영역 끝을 넘는다. 넘는 부분은 펌웨어가 버린다. (`updateQuickMacro`)
    fn write_quick_region(
        &self,
        first_ready_length: usize,
        slot_size: usize,
        image: &[u8],
    ) -> Result<(), WriteError<T::Error>> {
        let payload_size = BOOT_REPORT_SIZE - BOOT_REPORT_HEADER_SIZE;
        // 앞 영역(48바이트)은 2칸, 뒤 영역(28바이트)은 4칸씩 나아간다.
        let slots_per_write = payload_size / slot_size;

        for first_slot in (0..QUICK_MACRO_COUNT).step_by(slots_per_write) {
            let start = first_slot * slot_size;
            let end = (start + payload_size).min(image.len());

            let mut report = vec![0u8; BOOT_REPORT_SIZE];
            report[0] = REPORT_ID_BOOT;
            report[BOOT_REPORT_HEADER_SIZE..BOOT_REPORT_HEADER_SIZE + (end - start)]
                .copy_from_slice(&image[start..end]);

            self.transport
                .get_feature(REPORT_ID_BOOT, first_ready_length + first_slot)
                .map_err(WriteError::Transport)?;
            self.transport.set_feature(&report).map_err(WriteError::Transport)?;
        }
        Ok(())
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

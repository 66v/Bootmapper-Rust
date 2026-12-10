//! 기판마다 다른 크기와 주소.
//!
//! 출처는 ps2avrU 저장소의 `firmware/ps2avrGB/hardwareinfo.h`, `firmware/ps2avrGB4U/hardwareinfo.h` 이다.

use crate::device_info::FirmwareKind;

/// 키맵 레이어 수. 모든 기판이 같다. (Normal, FN, FN2, FN3)
pub const LAYERS: usize = 4;
/// 매트릭스 열 수. 모든 기판이 같다.
pub const COLUMNS: usize = 8;

/// 커스텀 매크로 개수와 한 칸의 크기. 한 칸은 (키 번호, 딜레이) 2바이트씩 84쌍이다.
pub const CUSTOM_MACRO_COUNT: usize = 12;
pub const CUSTOM_MACRO_SIZE: usize = 168;

/// 퀵 매크로 개수와 한 칸의 크기. 한 칸은 앞 48바이트와 뒤 28바이트로 나뉘어 저장된다.
pub const QUICK_MACRO_COUNT: usize = 12;
pub const QUICK_MACRO_BASE_SIZE: usize = 48;
pub const QUICK_MACRO_EXTRA_SIZE: usize = 28;
pub const QUICK_MACRO_SIZE: usize = QUICK_MACRO_BASE_SIZE + QUICK_MACRO_EXTRA_SIZE;

/// 듀얼 액션 표. 펌웨어는 128바이트를 돌려주고, 그중 (조합 키, 단독 키) 24쌍을 쓴다.
pub const DUAL_ACTION_REGION_SIZE: usize = 128;
pub const DUAL_ACTION_COUNT: usize = 24;

/// 이 주소부터는 부트로더다. 여기에 쓰면 안 된다.
pub const BOOTLOADER_ADDRESS: u32 = 0x7000;

/// 기판 하나의 크기와 플래시 주소.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardLayout {
    pub rows: usize,
    pub keymap_address: u32,
    pub dual_action_address: u32,
    pub custom_macro_address: u32,
}

impl BoardLayout {
    /// 펌웨어 종류에 맞는 값을 준다. 모르는 펌웨어면 `None`.
    pub fn for_firmware(kind: FirmwareKind) -> Option<Self> {
        let rows = kind.rows()?;
        let (keymap_address, dual_action_address) = match kind {
            FirmwareKind::Gb | FirmwareKind::GbSplit => (0x6600, 0x6580),
            FirmwareKind::Gb4u | FirmwareKind::Gb4uSplit | FirmwareKind::Gb4uAikon => {
                (0x6500, 0x6480)
            }
            FirmwareKind::Unknown(_) => return None,
        };
        Some(BoardLayout { rows, keymap_address, dual_action_address, custom_macro_address: 0x6800 })
    }

    /// 레이어 하나의 바이트 수.
    pub fn layer_size(&self) -> usize {
        self.rows * COLUMNS
    }

    /// 키맵 전체의 바이트 수.
    pub fn keymap_size(&self) -> usize {
        self.layer_size() * LAYERS
    }

    /// 설정이 저장되는 플래시 영역의 시작. 이 아래는 펌웨어 코드다.
    ///
    /// 듀얼 액션, 키맵, 커스텀 매크로 순으로 놓여 있고 부트로더 바로 앞에서 끝난다.
    pub fn data_area_start(&self) -> u32 {
        self.dual_action_address.min(self.keymap_address).min(self.custom_macro_address)
    }

    /// 키맵 레이어를 읽을 때 쓰는 요청 길이.
    ///
    /// 펌웨어는 "레이어 크기 + 1" 을 1번 레이어의 명령 번호로 쓴다.
    /// (`options.h` 의 `OPTION_GET_REPORT_LENGTH_KEYMAP_LAYER1`: 15행은 121, 17행은 137, 18행은 145)
    pub fn keymap_get_length(&self, layer: usize) -> usize {
        self.layer_size() + 1 + layer
    }

    /// 레이어 안에서 (행, 열) 키의 위치. (`keyindex.c`: `row * COLUMNS + col`)
    pub fn key_offset(&self, row: usize, column: usize) -> usize {
        row * COLUMNS + column
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gb_layout_matches_firmware_header() {
        let layout = BoardLayout::for_firmware(FirmwareKind::GbSplit).unwrap();

        assert_eq!(layout.rows, 15);
        assert_eq!(layout.layer_size(), 120);
        assert_eq!(layout.keymap_size(), 480);
        assert_eq!(layout.keymap_address, 0x6600);
        assert_eq!(layout.dual_action_address, 0x6580);
        assert_eq!(layout.custom_macro_address, 0x6800);
    }

    #[test]
    fn keymap_get_length_matches_options_header() {
        let gb = BoardLayout::for_firmware(FirmwareKind::Gb).unwrap();
        assert_eq!((0..4).map(|l| gb.keymap_get_length(l)).collect::<Vec<_>>(), [121, 122, 123, 124]);

        let gb4u = BoardLayout::for_firmware(FirmwareKind::Gb4u).unwrap();
        assert_eq!((0..4).map(|l| gb4u.keymap_get_length(l)).collect::<Vec<_>>(), [137, 138, 139, 140]);

        let aikon = BoardLayout::for_firmware(FirmwareKind::Gb4uAikon).unwrap();
        assert_eq!((0..4).map(|l| aikon.keymap_get_length(l)).collect::<Vec<_>>(), [145, 146, 147, 148]);
    }

    #[test]
    fn regions_do_not_overlap_and_stay_below_bootloader() {
        for kind in [FirmwareKind::Gb, FirmwareKind::Gb4u, FirmwareKind::Gb4uAikon] {
            let layout = BoardLayout::for_firmware(kind).unwrap();
            let dual_end = layout.dual_action_address + DUAL_ACTION_REGION_SIZE as u32;
            let keymap_end = layout.keymap_address + layout.keymap_size() as u32;
            let macro_end = layout.custom_macro_address + (CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE) as u32;

            assert!(dual_end <= layout.keymap_address, "{kind}");
            assert!(keymap_end <= layout.custom_macro_address, "{kind}");
            assert!(macro_end <= BOOTLOADER_ADDRESS, "{kind}");
        }
    }

    #[test]
    fn unknown_firmware_has_no_layout() {
        assert_eq!(BoardLayout::for_firmware(FirmwareKind::Unknown(9)), None);
    }
}

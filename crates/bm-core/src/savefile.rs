//! 예전 클라이언트가 쓰던 저장 파일을 읽고 쓴다.
//!
//! | 내용 | 파일 | 형식 |
//! |---|---|---|
//! | 키맵 | `keymap_gb_*.hex` | Intel HEX. 플래시의 키맵 주소부터 4개 레이어 |
//! | 키맵 | `bootmapper_*.json` | `[레이어][행][열]` 배열. 칸은 `{"index":번호,"label":"이름"}` |
//! | 커스텀 매크로 | `macro_gb_*.hex` | Intel HEX. 12칸 × 168바이트 |
//! | 듀얼 액션 | `dualaction_gb_*.hex` | Intel HEX. 24쌍 × 2바이트 |
//! | 퀵 매크로 | `quick_macro_gb_*.json` | `{"delays":[],"hexData":"16진수 글"}` |
//!
//! 읽을 때는 주소와 길이가 기판과 맞는지 먼저 본다. 맞지 않으면 받지 않는다.
//! 예전 클라이언트는 길이를 보지 않아, 기판을 잘못 고르면 밀린 내용을 그대로 보여 줬다. (버그 목록 C-19)

use std::fmt;

use serde_json::{json, Value};

use crate::intel_hex::{self, HexError};
use crate::keys;
use crate::layout::{
    BoardLayout, COLUMNS, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, DUAL_ACTION_COUNT,
    DUAL_ACTION_REGION_SIZE, LAYERS, QUICK_MACRO_BASE_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_SIZE,
};

/// HEX 파일에 담기는 플래시 영역.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Keymap,
    CustomMacro,
    DualAction,
}

/// 듀얼 액션 파일에 담기는 바이트 수. 예전 클라이언트는 24쌍만 저장한다.
pub const DUAL_ACTION_FILE_SIZE: usize = DUAL_ACTION_COUNT * 2;

impl Region {
    pub const ALL: [Region; 3] = [Region::Keymap, Region::CustomMacro, Region::DualAction];

    /// 플래시에서 이 영역이 시작하는 주소.
    pub fn address(self, layout: &BoardLayout) -> u32 {
        match self {
            Region::Keymap => layout.keymap_address,
            Region::CustomMacro => layout.custom_macro_address,
            Region::DualAction => layout.dual_action_address,
        }
    }

    /// 파일에 담기는 바이트 수.
    pub fn file_size(self, layout: &BoardLayout) -> usize {
        match self {
            Region::Keymap => layout.keymap_size(),
            Region::CustomMacro => CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE,
            Region::DualAction => DUAL_ACTION_FILE_SIZE,
        }
    }
}

impl fmt::Display for Region {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Region::Keymap => "키맵",
            Region::CustomMacro => "커스텀 매크로",
            Region::DualAction => "듀얼 액션",
        })
    }
}

/// 저장 파일을 받지 못하는 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveFileError {
    Hex(HexError),
    /// 파일에 떨어진 데이터 덩어리가 여러 개이거나 하나도 없다.
    SegmentCount(usize),
    /// 시작 주소가 이 영역의 주소가 아니다. 다른 종류의 파일이거나 다른 기판의 파일이다.
    WrongAddress { region: Region, expected: u32, found: u32 },
    /// 길이가 이 기판의 크기와 다르다.
    WrongLength { expected: usize, found: usize },
    /// JSON 문법이 틀렸다.
    Json(String),
    /// HEX 파일의 시작 주소가 이 기판의 어느 영역도 아니다.
    UnknownAddress { found: u32 },
    /// JSON 의 모양이 다르다. `location` 은 틀린 곳, `expected` 는 있어야 할 모양이다.
    Shape { location: String, expected: &'static str },
    /// 키 번호가 0–255 가 아니다.
    KeyOutOfRange { layer: usize, row: usize, column: usize },
    /// `hexData` 가 16진수 글이 아니다.
    NotHexDigits,
    /// 퀵 매크로 한 칸의 크기가 48 도 76 도 아니다.
    UnknownSlotSize { total: usize },
}

impl fmt::Display for SaveFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveFileError::Hex(error) => write!(f, "{error}"),
            SaveFileError::SegmentCount(count) => {
                write!(f, "파일에 데이터 덩어리가 {count}개 있습니다. 1개여야 합니다")
            }
            SaveFileError::WrongAddress { region, expected, found } => write!(
                f,
                "{region} 파일이 아닙니다. 시작 주소가 0x{expected:04X} 이어야 하는데 0x{found:04X} 입니다"
            ),
            SaveFileError::WrongLength { expected, found } => {
                write!(f, "길이가 {expected}바이트여야 하는데 {found}바이트입니다")
            }
            SaveFileError::Json(message) => write!(f, "JSON 을 읽지 못했습니다: {message}"),
            SaveFileError::UnknownAddress { found } => write!(
                f,
                "시작 주소 0x{found:04X} 는 이 기판의 키맵·매크로·듀얼 액션 주소가 아닙니다"
            ),
            SaveFileError::Shape { location, expected } => write!(f, "{location}: {expected}"),
            SaveFileError::KeyOutOfRange { layer, row, column } => write!(
                f,
                "레이어 {layer}, 행 {row}, 열 {column} 의 키 번호가 0–255 가 아닙니다"
            ),
            SaveFileError::NotHexDigits => write!(f, "hexData 가 16진수 글이 아닙니다"),
            SaveFileError::UnknownSlotSize { total } => write!(
                f,
                "퀵 매크로 데이터가 {total}바이트입니다. 12칸 × 48 또는 12칸 × 76 이어야 합니다"
            ),
        }
    }
}

impl std::error::Error for SaveFileError {}

impl From<HexError> for SaveFileError {
    fn from(error: HexError) -> Self {
        SaveFileError::Hex(error)
    }
}

/// HEX 파일의 시작 주소로 어느 영역의 파일인지 알아낸다.
pub fn identify_hex(text: &str, layout: &BoardLayout) -> Result<Region, SaveFileError> {
    let segments = intel_hex::parse(text)?;
    let [segment] = segments.as_slice() else {
        return Err(SaveFileError::SegmentCount(segments.len()));
    };
    Region::ALL
        .into_iter()
        .find(|region| region.address(layout) == segment.address)
        .ok_or(SaveFileError::UnknownAddress { found: segment.address })
}

/// HEX 파일에서 한 영역의 데이터를 꺼낸다. 주소와 길이가 맞아야 한다.
pub fn region_from_hex(
    text: &str,
    layout: &BoardLayout,
    region: Region,
) -> Result<Vec<u8>, SaveFileError> {
    let mut segments = intel_hex::parse(text)?;
    if segments.len() != 1 {
        return Err(SaveFileError::SegmentCount(segments.len()));
    }
    let segment = segments.remove(0);

    let expected = region.address(layout);
    if segment.address != expected {
        return Err(SaveFileError::WrongAddress { region, expected, found: segment.address });
    }

    let expected = region.file_size(layout);
    let mut data = segment.data;
    // 듀얼 액션은 영역 전체(128바이트)를 담은 파일도 받는다. 쓰는 것은 앞 24쌍뿐이다.
    if region == Region::DualAction && data.len() == DUAL_ACTION_REGION_SIZE {
        data.truncate(expected);
    }
    if data.len() != expected {
        return Err(SaveFileError::WrongLength { expected, found: data.len() });
    }
    Ok(data)
}

/// 한 영역의 데이터를 HEX 파일 글로 만든다. 끝 레코드를 붙인다. (버그 목록 C-20)
///
/// 예전 클라이언트는 데이터 레코드가 아닌 줄을 건너뛰므로 이 파일도 읽을 수 있다.
pub fn region_to_hex(
    layout: &BoardLayout,
    region: Region,
    data: &[u8],
) -> Result<String, SaveFileError> {
    let expected = region.file_size(layout);
    let data = if region == Region::DualAction && data.len() == DUAL_ACTION_REGION_SIZE {
        &data[..expected]
    } else {
        data
    };
    if data.len() != expected {
        return Err(SaveFileError::WrongLength { expected, found: data.len() });
    }
    Ok(intel_hex::serialize(region.address(layout), data, true))
}

fn shape(location: String, expected: &'static str) -> SaveFileError {
    SaveFileError::Shape { location, expected }
}

/// 행 하나에서 열 번호에 맞는 칸을 꺼낸다.
///
/// 예전 클라이언트의 초기 판은 행을 배열이 아니라 `{"0":…,"1":…}` 객체로 저장했다. 둘 다 받는다.
fn cell_at(row: &Value, column: usize) -> Option<&Value> {
    match row {
        Value::Array(cells) => cells.get(column),
        Value::Object(cells) => cells.get(&column.to_string()),
        _ => None,
    }
}

fn cell_count(row: &Value) -> Option<usize> {
    match row {
        Value::Array(cells) => Some(cells.len()),
        Value::Object(cells) => Some(cells.len()),
        _ => None,
    }
}

/// 키맵 JSON 파일을 키맵 바이트로 바꾼다.
///
/// 레이어·행·열의 수가 기판과 같아야 한다. 키 번호는 0–255 의 정수여야 한다. (버그 목록 C-27)
/// `label` 은 읽지 않는다. 이름은 번호에서 다시 만든다.
pub fn keymap_from_json(text: &str, layout: &BoardLayout) -> Result<Vec<u8>, SaveFileError> {
    let root: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| SaveFileError::Json(e.to_string()))?;
    let layers = root.as_array().ok_or_else(|| shape("맨 바깥".into(), "배열이어야 합니다"))?;
    if layers.len() != LAYERS {
        return Err(shape(format!("맨 바깥(레이어 {}개)", layers.len()), "레이어가 4개여야 합니다"));
    }

    let mut keymap = Vec::with_capacity(layout.keymap_size());
    for (layer_index, layer) in layers.iter().enumerate() {
        let rows = layer
            .as_array()
            .ok_or_else(|| shape(format!("레이어 {layer_index}"), "행의 배열이어야 합니다"))?;
        if rows.len() != layout.rows {
            return Err(SaveFileError::WrongLength {
                expected: layout.keymap_size(),
                found: rows.len() * COLUMNS * LAYERS,
            });
        }
        for (row_index, row) in rows.iter().enumerate() {
            let location = || format!("레이어 {layer_index}, 행 {row_index}");
            let count = cell_count(row).ok_or_else(|| shape(location(), "칸이 8개여야 합니다"))?;
            if count != COLUMNS {
                return Err(shape(format!("{} (칸 {count}개)", location()), "칸이 8개여야 합니다"));
            }
            for column in 0..COLUMNS {
                let cell = cell_at(row, column).ok_or_else(|| shape(location(), "칸이 8개여야 합니다"))?;
                let index = match cell {
                    Value::Null => 0,
                    _ => cell
                        .get("index")
                        .and_then(Value::as_u64)
                        .filter(|&index| index <= 255)
                        .ok_or(SaveFileError::KeyOutOfRange {
                            layer: layer_index,
                            row: row_index,
                            column,
                        })?,
                };
                keymap.push(index as u8);
            }
        }
    }
    Ok(keymap)
}

/// 키맵 바이트를 예전 클라이언트가 읽을 수 있는 JSON 으로 만든다.
pub fn keymap_to_json(layout: &BoardLayout, keymap: &[u8]) -> Result<String, SaveFileError> {
    if keymap.len() != layout.keymap_size() {
        return Err(SaveFileError::WrongLength {
            expected: layout.keymap_size(),
            found: keymap.len(),
        });
    }
    let layers: Vec<Value> = keymap
        .chunks(layout.layer_size())
        .map(|layer| {
            Value::Array(
                layer
                    .chunks(COLUMNS)
                    .map(|row| {
                        Value::Array(
                            row.iter()
                                .map(|&index| json!({ "index": index, "label": keys::label(index) }))
                                .collect(),
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    Ok(Value::Array(layers).to_string())
}

/// 퀵 매크로 파일의 내용.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickMacroFile {
    /// 파일에 적힌 한 칸의 크기. 48(1.5.0 이전) 또는 76.
    pub slot_size: usize,
    /// 12칸을 이어 붙인 데이터. 길이는 `slot_size × 12`.
    pub data: Vec<u8>,
}

impl QuickMacroFile {
    /// 파일의 한 칸.
    pub fn slot(&self, index: usize) -> &[u8] {
        &self.data[index * self.slot_size..(index + 1) * self.slot_size]
    }

    /// 한 칸을 76바이트로 맞춘 데이터. 48바이트 파일이면 뒤 28바이트를 0 으로 채운다.
    ///
    /// 올릴 때는 항상 이 76바이트를 써야 한다. 48바이트만 올리면 뒤 28바이트에 예전 내용이 남아
    /// 이어서 재생된다. (버그 목록 C-07)
    pub fn full_slot(&self, index: usize) -> Vec<u8> {
        let mut slot = self.slot(index).to_vec();
        slot.resize(QUICK_MACRO_SIZE, 0);
        slot
    }
}

/// 퀵 매크로 JSON 파일을 읽는다.
///
/// 예전 파일에는 한 칸의 크기가 적혀 있지 않다. 전체 길이로 48바이트 파일인지 76바이트 파일인지
/// 가린다. 예전 클라이언트는 가리지 않아 2번 이후 매크로가 밀린 채 올라갔다. (버그 목록 C-02)
pub fn quick_macros_from_json(text: &str) -> Result<QuickMacroFile, SaveFileError> {
    let root: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| SaveFileError::Json(e.to_string()))?;
    let digits = root
        .get("hexData")
        .and_then(Value::as_str)
        .ok_or_else(|| shape("hexData".into(), "16진수 글이 있어야 합니다"))?;

    // 구분 문자 '+' 같은 것이 섞였으면 받지 않는다. (버그 목록 C-29)
    if digits.len() % 2 != 0 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return Err(SaveFileError::NotHexDigits);
    }
    let data: Vec<u8> = (0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).expect("위에서 검사한 16진수"))
        .collect();

    let slot_size = match data.len() {
        total if total == QUICK_MACRO_COUNT * QUICK_MACRO_BASE_SIZE => QUICK_MACRO_BASE_SIZE,
        total if total == QUICK_MACRO_COUNT * QUICK_MACRO_SIZE => QUICK_MACRO_SIZE,
        total => return Err(SaveFileError::UnknownSlotSize { total }),
    };
    // 새 파일에는 크기가 적혀 있다. 적힌 값과 실제 길이가 다르면 손상된 파일이다.
    if let Some(written) = root.get("slotSize").and_then(Value::as_u64) {
        if written as usize != slot_size {
            return Err(SaveFileError::WrongLength {
                expected: written as usize * QUICK_MACRO_COUNT,
                found: data.len(),
            });
        }
    }
    Ok(QuickMacroFile { slot_size, data })
}

/// 퀵 매크로 12칸(칸마다 76바이트)을 JSON 파일 글로 만든다.
///
/// 예전 형식에 `slotSize` 와 `slotCount` 를 더 적는다. 예전 클라이언트는 `hexData` 만 읽으므로
/// 이 파일도 읽을 수 있다.
pub fn quick_macros_to_json(data: &[u8]) -> Result<String, SaveFileError> {
    let expected = QUICK_MACRO_COUNT * QUICK_MACRO_SIZE;
    if data.len() != expected {
        return Err(SaveFileError::WrongLength { expected, found: data.len() });
    }
    let digits: String = data.iter().map(|byte| format!("{byte:02X}")).collect();
    Ok(json!({
        "delays": [],
        "hexData": digits,
        "slotSize": QUICK_MACRO_SIZE,
        "slotCount": QUICK_MACRO_COUNT,
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_info::FirmwareKind;

    fn gb() -> BoardLayout {
        BoardLayout::for_firmware(FirmwareKind::Gb).unwrap()
    }

    fn gb4u() -> BoardLayout {
        BoardLayout::for_firmware(FirmwareKind::Gb4u).unwrap()
    }

    fn sample_keymap(layout: &BoardLayout) -> Vec<u8> {
        (0..layout.keymap_size()).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn hex_round_trip_for_every_region() {
        let layout = gb();
        for region in Region::ALL {
            let data: Vec<u8> = (0..region.file_size(&layout)).map(|i| (i * 7) as u8).collect();
            let text = region_to_hex(&layout, region, &data).unwrap();
            assert!(text.ends_with(":00000001FF\r\n"), "{region}");
            assert_eq!(region_from_hex(&text, &layout, region).unwrap(), data);
            assert_eq!(identify_hex(&text, &layout).unwrap(), region);
        }
    }

    #[test]
    fn file_written_by_the_old_client_is_read() {
        // 예전 클라이언트는 끝 레코드도, 마지막 줄바꿈도 쓰지 않는다.
        let layout = gb();
        let data = vec![0xFFu8; DUAL_ACTION_FILE_SIZE];
        let old_style = intel_hex::serialize(layout.dual_action_address, &data, false);
        let old_style = old_style.trim_end();
        assert_eq!(region_from_hex(old_style, &layout, Region::DualAction).unwrap(), data);
    }

    #[test]
    fn a_hex_file_at_an_unknown_address_is_not_identified() {
        let text = intel_hex::serialize(0x1000, &[0u8; 16], true);
        assert_eq!(identify_hex(&text, &gb()), Err(SaveFileError::UnknownAddress { found: 0x1000 }));
    }

    #[test]
    fn a_file_of_another_kind_is_refused() {
        let layout = gb();
        let macros = vec![0u8; CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE];
        let text = region_to_hex(&layout, Region::CustomMacro, &macros).unwrap();
        assert_eq!(
            region_from_hex(&text, &layout, Region::Keymap),
            Err(SaveFileError::WrongAddress { region: Region::Keymap, expected: 0x6600, found: 0x6800 })
        );
    }

    #[test]
    fn a_keymap_of_another_board_is_refused() {
        // 버그 목록 C-19: 15행 기판의 파일을 17행 기판에 올리면 안 된다.
        let text = region_to_hex(&gb(), Region::Keymap, &sample_keymap(&gb())).unwrap();
        assert_eq!(
            region_from_hex(&text, &gb4u(), Region::Keymap),
            Err(SaveFileError::WrongAddress { region: Region::Keymap, expected: 0x6500, found: 0x6600 })
        );

        // 주소는 같고 길이만 다른 경우.
        let short = intel_hex::serialize(0x6600, &[0u8; 100], true);
        assert_eq!(
            region_from_hex(&short, &gb(), Region::Keymap),
            Err(SaveFileError::WrongLength { expected: 480, found: 100 })
        );
    }

    #[test]
    fn dual_action_accepts_the_whole_region_but_writes_24_pairs() {
        let layout = gb();
        let whole: Vec<u8> = (0..DUAL_ACTION_REGION_SIZE as u8).collect();
        let text = region_to_hex(&layout, Region::DualAction, &whole).unwrap();
        assert_eq!(region_from_hex(&text, &layout, Region::DualAction).unwrap(), &whole[..48]);

        let whole_file = intel_hex::serialize(layout.dual_action_address, &whole, true);
        assert_eq!(region_from_hex(&whole_file, &layout, Region::DualAction).unwrap(), &whole[..48]);
    }

    #[test]
    fn keymap_json_round_trip() {
        let layout = gb();
        let keymap = sample_keymap(&layout);
        let text = keymap_to_json(&layout, &keymap).unwrap();
        assert!(text.starts_with("[[[{\"index\":0,\"label\":\"\"},{\"index\":1,"));
        assert_eq!(keymap_from_json(&text, &layout).unwrap(), keymap);
    }

    #[test]
    fn keymap_json_names_come_from_the_number() {
        let layout = gb();
        let mut keymap = vec![0u8; layout.keymap_size()];
        keymap[0] = 41;
        keymap[1] = 160;
        let text = keymap_to_json(&layout, &keymap).unwrap();
        assert!(text.contains("{\"index\":41,\"label\":\"ESC\"}"));
        assert!(text.contains("{\"index\":160,\"label\":\"#160\"}"));
    }

    fn json_keymap(layout: &BoardLayout, cell: &str) -> String {
        let row = format!("[{}]", vec![cell; COLUMNS].join(","));
        let layer = format!("[{}]", vec![row; layout.rows].join(","));
        format!("[{}]", vec![layer; LAYERS].join(","))
    }

    #[test]
    fn keymap_json_ignores_the_label_in_the_file() {
        let layout = gb();
        let text = json_keymap(&layout, "{\"index\":4,\"label\":\"wrong name\"}");
        assert_eq!(keymap_from_json(&text, &layout).unwrap(), vec![4u8; 480]);
    }

    #[test]
    fn keymap_json_with_a_number_over_255_is_refused() {
        // 버그 목록 C-27
        let layout = gb();
        for cell in ["{\"index\":256}", "{\"index\":-1}", "{\"index\":\"4\"}", "{\"index\":1.5}", "{}"] {
            assert_eq!(
                keymap_from_json(&json_keymap(&layout, cell), &layout),
                Err(SaveFileError::KeyOutOfRange { layer: 0, row: 0, column: 0 }),
                "{cell}"
            );
        }
    }

    #[test]
    fn keymap_json_of_another_board_is_refused() {
        let text = keymap_to_json(&gb(), &sample_keymap(&gb())).unwrap();
        assert_eq!(
            keymap_from_json(&text, &gb4u()),
            Err(SaveFileError::WrongLength { expected: 544, found: 480 })
        );
    }

    #[test]
    fn keymap_json_with_rows_saved_as_objects_is_read() {
        let layout = gb();
        let cells: Vec<String> =
            (0..COLUMNS).map(|column| format!("\"{column}\":{{\"index\":{column},\"label\":\"x\"}}")).collect();
        let row = format!("{{{}}}", cells.join(","));
        let layer = format!("[{}]", vec![row; layout.rows].join(","));
        let text = format!("[{}]", vec![layer; LAYERS].join(","));

        let keymap = keymap_from_json(&text, &layout).unwrap();
        assert_eq!(&keymap[..8], &[0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn keymap_json_with_wrong_shape_is_refused() {
        let layout = gb();
        assert!(matches!(keymap_from_json("{", &layout), Err(SaveFileError::Json(_))));
        assert!(matches!(keymap_from_json("{}", &layout), Err(SaveFileError::Shape { .. })));
        assert!(matches!(keymap_from_json("[[],[],[]]", &layout), Err(SaveFileError::Shape { .. })));
        let seven_columns = json_keymap(&layout, "{\"index\":4}").replacen(",{\"index\":4}]", "]", 1);
        assert!(matches!(keymap_from_json(&seven_columns, &layout), Err(SaveFileError::Shape { .. })));
    }

    fn quick_json(bytes: usize) -> String {
        format!("{{\"delays\":[],\"hexData\":\"{}\"}}", "04".repeat(bytes))
    }

    #[test]
    fn quick_macro_file_tells_48_from_76_by_length() {
        // 버그 목록 C-02
        let old = quick_macros_from_json(&quick_json(12 * 48)).unwrap();
        assert_eq!(old.slot_size, 48);
        let new = quick_macros_from_json(&quick_json(12 * 76)).unwrap();
        assert_eq!(new.slot_size, 76);
        assert_eq!(
            quick_macros_from_json(&quick_json(12 * 50)),
            Err(SaveFileError::UnknownSlotSize { total: 600 })
        );
    }

    #[test]
    fn slots_of_a_48_byte_file_are_padded_to_76() {
        // 버그 목록 C-07: 뒤 28바이트에 예전 내용이 남지 않게 0 으로 채운 76바이트를 쓴다.
        let digits: String = (0..12 * 48).map(|i| format!("{:02X}", (i / 48) as u8 + 4)).collect();
        let file = quick_macros_from_json(&format!("{{\"hexData\":\"{digits}\",\"delays\":[]}}")).unwrap();

        let second = file.full_slot(1);
        assert_eq!(second.len(), 76);
        assert!(second[..48].iter().all(|&byte| byte == 5));
        assert!(second[48..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn quick_macro_file_with_a_separator_in_the_data_is_refused() {
        // 버그 목록 C-29
        let text = format!("{{\"delays\":[],\"hexData\":\"{}+\"}}", "04".repeat(12 * 48));
        assert_eq!(quick_macros_from_json(&text), Err(SaveFileError::NotHexDigits));
        assert!(matches!(quick_macros_from_json("{\"delays\":[]}"), Err(SaveFileError::Shape { .. })));
    }

    #[test]
    fn quick_macro_json_round_trip_records_the_slot_size() {
        let data: Vec<u8> = (0..12 * 76).map(|i| (i % 200) as u8).collect();
        let text = quick_macros_to_json(&data).unwrap();
        assert!(text.contains("\"slotSize\":76"));
        assert!(text.contains("\"delays\":[]"));

        let file = quick_macros_from_json(&text).unwrap();
        assert_eq!(file.slot_size, 76);
        assert_eq!(file.data, data);

        assert_eq!(
            quick_macros_to_json(&data[..12 * 48]),
            Err(SaveFileError::WrongLength { expected: 912, found: 576 })
        );
    }

    #[test]
    fn quick_macro_file_whose_recorded_size_disagrees_is_refused() {
        let text = format!(
            "{{\"delays\":[],\"hexData\":\"{}\",\"slotSize\":76}}",
            "04".repeat(12 * 48)
        );
        assert_eq!(
            quick_macros_from_json(&text),
            Err(SaveFileError::WrongLength { expected: 912, found: 576 })
        );
    }
}

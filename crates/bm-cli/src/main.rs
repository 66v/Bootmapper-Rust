//! ps2avrGB 키보드용 명령줄 도구.
//!
//! 지금 있는 명령은 모두 읽기만 하고 키보드의 설정을 바꾸지 않는다.
//!
//! - `bm list`                      : 연결된 키보드의 HID 컬렉션을 보여 준다.
//! - `bm info`                      : 펌웨어 버전과 설정 정보를 보여 준다.
//! - `bm read keymap`               : 키맵 4개 레이어를 보여 준다.
//! - `bm read macro`                : 커스텀 매크로 12칸을 보여 준다.
//! - `bm read qmacro`               : 퀵 매크로 12칸을 보여 준다.
//! - `bm read dualaction`           : 듀얼 액션 표를 보여 준다.
//! - `bm compare <종류> <파일.hex>` : 키보드에서 읽은 값과 저장해 둔 HEX 파일을 비교한다.
//!   종류는 keymap, macro, dualaction 중 하나다.

use std::error::Error;
use std::process::ExitCode;

use bm_core::intel_hex;
use bm_core::layout::{
    COLUMNS, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, DUAL_ACTION_COUNT, LAYERS,
    QUICK_MACRO_BASE_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_SIZE,
};
use bm_core::protocol::{PRODUCT_ID, VENDOR_ID, VENDOR_USAGE_PAGE};
use bm_core::{BoardLayout, Keyboard};
use bm_hid::{DeviceEntry, HidDevice};

type AnyResult<T> = Result<T, Box<dyn Error>>;

const USAGE: &str = "\
사용법:
  bm list
  bm [-d <번호>] info
  bm [-d <번호>] read <keymap | macro | qmacro | dualaction>
  bm [-d <번호>] compare <keymap | macro | dualaction> <파일.hex>
  bm [-d <번호>] compare qmacro <파일.json>

키보드가 여러 대 연결돼 있으면 bm list 가 보여 주는 번호를 -d 로 고릅니다.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();

    // 맨 앞의 "-d <번호>" 는 여러 대가 연결됐을 때 대상을 고른다.
    let mut selection = None;
    if let ["-d", number, ..] = args.as_slice() {
        match number.parse::<usize>() {
            Ok(index) => selection = Some(index),
            Err(_) => {
                eprintln!("-d 뒤에는 bm list 가 보여 주는 번호를 적습니다.\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        args.drain(..2);
    }

    let result = match args.as_slice() {
        ["list"] => list(),
        ["info"] => info(selection),
        ["read", what] => read(selection, what),
        ["compare", what, path] => compare(selection, what, path),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("오류: {error}");
            ExitCode::FAILURE
        }
    }
}

/// 연결된 키보드들의 설정용 컬렉션. 순서가 `bm list` 의 번호다.
fn keyboards() -> AnyResult<Vec<DeviceEntry>> {
    Ok(bm_hid::list_devices(VENDOR_ID, PRODUCT_ID)?
        .into_iter()
        .filter(|entry| entry.usage_page == VENDOR_USAGE_PAGE)
        .collect())
}

/// 대상 키보드를 연다.
///
/// 여러 대가 연결돼 있는데 번호를 주지 않으면 열지 않는다. 엉뚱한 키보드를 건드리지 않기 위해서다.
fn open_keyboard(selection: Option<usize>) -> AnyResult<Keyboard<HidDevice>> {
    let entries = keyboards()?;
    let entry = match (selection, entries.len()) {
        (_, 0) => return Err("연결된 ps2avrGB 키보드가 없습니다.".into()),
        (None, 1) => &entries[0],
        (None, count) => {
            return Err(format!(
                "키보드가 {count}대 연결돼 있습니다. bm list 로 번호를 확인한 뒤 bm -d <번호> ... 로 고르세요."
            )
            .into())
        }
        (Some(index), count) if index >= count => {
            return Err(format!("번호 {index} 인 키보드가 없습니다. 연결된 키보드는 {count}대입니다.").into())
        }
        (Some(index), _) => &entries[index],
    };
    Ok(Keyboard::new(bm_hid::open(entry)?))
}

fn list() -> AnyResult<()> {
    let entries = keyboards()?;
    if entries.is_empty() {
        println!("연결된 ps2avrGB 키보드가 없습니다.");
        return Ok(());
    }
    for (index, entry) in entries.iter().enumerate() {
        let description = match bm_hid::open(entry).map(Keyboard::new) {
            Ok(keyboard) => match keyboard.read_info() {
                Ok(info) => {
                    let (major, minor, patch) = info.version;
                    format!("{} {major}.{minor}.{patch}", info.firmware)
                }
                Err(error) => format!("정보를 읽지 못했습니다 ({error})"),
            },
            Err(error) => format!("열지 못했습니다 ({error})"),
        };
        println!("{index}: {description}");
    }
    Ok(())
}

fn info(selection: Option<usize>) -> AnyResult<()> {
    let info = open_keyboard(selection)?.read_info()?;

    let (major, minor, patch) = info.version;
    println!("펌웨어        : {} {major}.{minor}.{patch}", info.firmware);
    println!("RGB LED       : {}개, 모드 {}, 밝기 {}", info.led_count, info.rgb_mode, info.rgb_brightness);
    println!("풀 LED        : 모드 {}, 밝기 {}", info.full_led_mode, info.full_led_brightness);
    println!("Shift+Esc = ~ : {}", on_off(info.esc_to_tilde));
    println!("전원 켤 때 LED 끔 : {}", on_off(info.led_off_at_power_on));
    println!("NumLock 레이어 : {}", info.numlock_layer);
    println!("디바운스      : {}", info.debounce);
    println!(
        "잠금 LED 모드 : Num {}, Caps {}, Scroll {}",
        info.lock_led_modes[0], info.lock_led_modes[1], info.lock_led_modes[2]
    );
    println!("퀵 매크로 76바이트 : {}", on_off(info.has_quick_macro_extra()));
    Ok(())
}

fn on_off(value: bool) -> &'static str {
    if value {
        "켜짐"
    } else {
        "꺼짐"
    }
}

fn hex_line(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
}

/// 매크로 칸에서 내용이 있는 앞부분만 잘라 낸다. 펌웨어는 0 이나 0xFF 를 만나면 재생을 멈춘다.
fn used_part(slot: &[u8], step: usize) -> &[u8] {
    let end = slot
        .chunks(step)
        .position(|entry| entry[0] == 0 || entry[0] == 0xFF)
        .map_or(slot.len(), |index| index * step);
    &slot[..end]
}

fn read(selection: Option<usize>, what: &str) -> AnyResult<()> {
    let keyboard = open_keyboard(selection)?;
    match what {
        "keymap" => {
            let layout = keyboard.read_layout()?;
            let keymap = keyboard.read_keymap(&layout)?;
            const LAYER_NAMES: [&str; LAYERS] = ["Normal", "FN", "FN2", "FN3"];
            for (layer, name) in LAYER_NAMES.iter().enumerate() {
                println!("[{name}]");
                let start = layer * layout.layer_size();
                for row in 0..layout.rows {
                    let offset = start + layout.key_offset(row, 0);
                    println!("  행 {row:2}: {}", hex_line(&keymap[offset..offset + COLUMNS]));
                }
            }
        }
        "macro" => {
            for index in 0..CUSTOM_MACRO_COUNT {
                let slot = keyboard.read_custom_macro(index)?;
                let used = used_part(&slot, 2);
                println!("CstMac{:<2} ({:2}/84): {}", index + 1, used.len() / 2, hex_line(used));
            }
        }
        "qmacro" => {
            let with_extra = keyboard.read_info()?.has_quick_macro_extra();
            for index in 0..QUICK_MACRO_COUNT {
                let slot = keyboard.read_quick_macro(index, with_extra)?;
                let used = used_part(&slot, 1);
                println!("QckMac{:<2} ({:2}/{}): {}", index + 1, used.len(), slot.len(), hex_line(used));
            }
        }
        "dualaction" => {
            let table = keyboard.read_dual_action()?;
            for (index, pair) in table.chunks(2).take(DUAL_ACTION_COUNT).enumerate() {
                println!("Dual Act{:<2}: 조합 {:3}, 단독 {:3}", index + 1, pair[0], pair[1]);
            }
        }
        _ => return Err(format!("알 수 없는 종류입니다: {what}\n{USAGE}").into()),
    }
    Ok(())
}

/// 예전 클라이언트가 저장한 퀵 매크로 파일(`{"delays":[],"hexData":"..."}`)에서 데이터를 꺼낸다.
///
/// `hexData` 는 12칸을 차례로 이어 붙인 16진수 글이다. 한 칸은 48바이트 또는 76바이트다.
fn quick_macro_file_data(text: &str) -> AnyResult<Vec<u8>> {
    let marker = "\"hexData\":\"";
    let start = text.find(marker).ok_or("파일에 hexData 항목이 없습니다.")? + marker.len();
    let length = text[start..].find('"').ok_or("hexData 값이 끝나지 않았습니다.")?;
    let digits = &text[start..start + length];
    if digits.len() % 2 != 0 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return Err("hexData 가 16진수 글이 아닙니다.".into());
    }
    Ok((0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).expect("위에서 검사한 16진수"))
        .collect())
}

fn compare_quick_macro(keyboard: &Keyboard<HidDevice>, path: &str) -> AnyResult<()> {
    let file_data = quick_macro_file_data(&std::fs::read_to_string(path)?)?;
    let slot_size = file_data.len() / QUICK_MACRO_COUNT;
    println!("파일  : {}바이트, 한 칸 {slot_size}바이트", file_data.len());

    let with_extra = match slot_size {
        QUICK_MACRO_BASE_SIZE => false,
        QUICK_MACRO_SIZE => true,
        _ => {
            println!("결과  : 한 칸의 크기가 48 도 76 도 아니어서 비교할 수 없습니다.");
            return Ok(());
        }
    };

    let mut different_slots = Vec::new();
    for index in 0..QUICK_MACRO_COUNT {
        let slot = keyboard.read_quick_macro(index, with_extra)?;
        if slot != file_data[index * slot_size..(index + 1) * slot_size] {
            different_slots.push(index + 1);
        }
    }
    if different_slots.is_empty() {
        println!("결과  : 12칸이 모두 같습니다.");
    } else {
        println!("결과  : 다른 칸 {different_slots:?}");
    }
    Ok(())
}

/// 키보드에서 읽은 값과 저장해 둔 파일의 값을 비교한다.
fn compare(selection: Option<usize>, what: &str, path: &str) -> AnyResult<()> {
    let keyboard = open_keyboard(selection)?;
    if what == "qmacro" {
        return compare_quick_macro(&keyboard, path);
    }
    let layout: BoardLayout = keyboard.read_layout()?;

    let (address, device_data) = match what {
        "keymap" => (layout.keymap_address, keyboard.read_keymap(&layout)?),
        "macro" => {
            let mut all = Vec::with_capacity(CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE);
            for index in 0..CUSTOM_MACRO_COUNT {
                all.extend(keyboard.read_custom_macro(index)?);
            }
            (layout.custom_macro_address, all)
        }
        // 예전 클라이언트는 24쌍(48바이트)만 파일에 저장한다.
        "dualaction" => {
            let mut table = keyboard.read_dual_action()?;
            table.truncate(DUAL_ACTION_COUNT * 2);
            (layout.dual_action_address, table)
        }
        _ => return Err(format!("알 수 없는 종류입니다: {what}\n{USAGE}").into()),
    };

    let text = std::fs::read_to_string(path)?;
    let segments = intel_hex::parse(&text)?;
    let [segment] = segments.as_slice() else {
        return Err(format!("파일에 데이터 덩어리가 {}개 있습니다. 1개여야 합니다.", segments.len()).into());
    };

    println!("키보드: 주소 0x{address:04X}, {}바이트", device_data.len());
    println!("파일  : 주소 0x{:04X}, {}바이트", segment.address, segment.data.len());

    if segment.address != address || segment.data.len() != device_data.len() {
        println!("결과  : 주소나 길이가 달라 비교할 수 없습니다.");
        return Ok(());
    }

    let differences: Vec<usize> =
        (0..device_data.len()).filter(|&i| device_data[i] != segment.data[i]).collect();
    if differences.is_empty() {
        println!("결과  : 같습니다.");
    } else {
        println!("결과  : {}바이트가 다릅니다.", differences.len());
        for &offset in differences.iter().take(16) {
            println!(
                "  위치 {offset:4}: 키보드 {:02X}, 파일 {:02X}",
                device_data[offset], segment.data[offset]
            );
        }
    }
    Ok(())
}

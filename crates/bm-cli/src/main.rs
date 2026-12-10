//! ps2avrGB 키보드용 명령줄 도구.
//!
//! 키보드의 설정을 바꾸는 명령은 `set` 과 `upload` 둘뿐이다. `bootloader enter` 와 `leave` 는
//! 키보드를 재시작시키지만 설정은 바꾸지 않는다. 나머지는 키보드에서 읽거나, 파일을 읽고 쓴다.
//!
//! - `bm list`                    : 연결된 키보드와 펌웨어 버전을 보여 준다.
//! - `bm keys`                    : 키 번호 표를 보여 준다.
//! - `bm info`                    : 펌웨어 버전과 설정 정보를 보여 준다.
//! - `bm read <종류>`             : 키보드에서 읽은 바이트를 16진수로 보여 준다.
//! - `bm show <종류> [파일]`      : 키 이름으로 풀어서 보여 준다. 파일을 주면 키보드 대신 파일을 읽는다.
//! - `bm save <종류> <파일>`      : 키보드에서 읽어 예전 클라이언트와 같은 형식의 파일로 저장한다.
//! - `bm compare <종류> <파일>`   : 키보드에서 읽은 값과 저장해 둔 파일을 비교한다.
//! - `bm check <파일>`            : 저장 파일의 종류를 알아내고 검사한다.
//! - `bm convert <입력> <출력>`   : 키맵 파일을 `.hex` 와 `.json` 사이에서 바꾼다.
//! - `bm set <옵션> <값>`         : 옵션 하나를 바꾼다.
//! - `bm upload <종류> <파일>`    : 저장해 둔 파일을 키보드에 올린다. 퀵 매크로가 아니면 부트로더를 거친다.
//! - `bm bootloader <동작>`       : 부트로더 상태를 보거나(status), 넘기거나(enter), 되돌린다(leave).
//! - `bm restart`                 : 키보드를 재시작한다.
//!
//! 종류는 keymap, macro, qmacro, dualaction 중 하나다.

use std::error::Error;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use bm_core::bootloader::{self, Bootloader, FlashPlan};
use bm_core::device_info::{DeviceInfo, FirmwareKind, Rgb};
use bm_core::keys;
use bm_core::layout::{
    COLUMNS, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, DUAL_ACTION_COUNT, LAYERS, QUICK_MACRO_BASE_SIZE,
    QUICK_MACRO_COUNT, QUICK_MACRO_SIZE,
};
use bm_core::macros::{self, MacroKind};
use bm_core::options::{LockKey, Setting, FN_LOCK_LED_NONE};
use bm_core::protocol::{PRODUCT_ID, VENDOR_ID, VENDOR_USAGE_PAGE};
use bm_core::savefile::{self, Region};
use bm_core::keyboard::RAINBOW_COLOR_COUNT;
use bm_core::{BoardLayout, Keyboard};
use bm_hid::{DeviceEntry, HidDevice};

type AnyResult<T> = Result<T, Box<dyn Error>>;

const USAGE: &str = "\
사용법:
  bm list
  bm keys
  bm [-d <번호>] info
  bm [-d <번호>] read <종류>
  bm [-d <번호>] show <종류> [파일] [--keys] [--board <기판>]
  bm [-d <번호>] save <종류> <파일> [--force]
  bm [-d <번호>] compare <종류> <파일>
  bm check <파일> [--board <기판>]
  bm convert <입력 키맵 파일> <출력 키맵 파일> [--board <기판>] [--force]
  bm [-d <번호>] set <옵션> <값>
  bm [-d <번호>] upload <종류> <파일> [--yes] [--all-pages]
  bm [-d <번호>] bootloader status|enter|leave
  bm [-d <번호>] restart

종류   : keymap | macro | qmacro | dualaction
파일   : 키맵은 .hex 또는 .json, 매크로와 듀얼 액션은 .hex, 퀵 매크로는 .json
--keys : 매크로의 내용(입력되는 키)까지 보여 줍니다. 주지 않으면 길이만 보여 줍니다.
--board: 키보드 없이 파일만 다룰 때의 기판. gb(기본값) | gb4u | gb4u-aikon
--force: 이미 있는 파일을 덮어씁니다.
--yes  : upload 가 실제로 키보드에 씁니다. 주지 않으면 무엇이 바뀌는지만 알려 줍니다.
--all-pages: 키맵, 매크로, 듀얼 액션을 올릴 때 바뀌지 않은 페이지도 다시 씁니다.

키보드가 여러 대 연결돼 있으면 bm list 가 보여 주는 번호를 -d 로 고릅니다.
bm set 만 입력하면 바꿀 수 있는 옵션을 보여 줍니다.";

const SET_USAGE: &str = "\
바꿀 수 있는 옵션:
  bm set rgb-mode <0~4>               RGB LED 모드. 0 끔, 1 무지개, 2~4 색 1~3
  bm set rgb-brightness <1~255>       RGB LED 밝기. 한도를 넘으면 키보드가 낮춥니다
  bm set rgb-color <1~3> <RRGGBB>     RGB 색 1~3
  bm set rainbow <RRGGBB> x 7         무지개 색 7개
  bm set fade <0~4>                   무지개 전환 방식. 0 서서히, 1 바로, 2 차례로, 3 고정, 4 흐름
  bm set rgb-speed <1~250>            RGB 전환 속도
  bm set key-mode <0~2>               키를 누를 때의 RGB 효과. 0 끔, 1 색, 2 보색
  bm set key-color <RRGGBB>           키를 누를 때 쓰는 색
  bm set led-mode <0~4>               풀 LED 모드. 0 끔, 1 숨쉬기, 2 켬, 3 누르면 밝게, 4 누르면 어둡게
  bm set led-brightness <1~255>       풀 LED 밝기
  bm set led-off-at-power-on <on|off> 전원을 켤 때 LED 를 끈 상태로 시작
  bm set esc-tilde <on|off>           Shift+Esc 를 ~ 로
  bm set fn-lock-led <FN2> <FN3>      FN2, FN3 잠금을 표시할 색. 1~3 또는 none
  bm set lock-led <num|caps|scroll> <0~6>
                                      잠금 LED 동작. 0 잠금 표시, 1 항상 켬, 2 항상 끔, 3 반대로,
                                      4 FN2 잠금, 5 FN3 잠금, 6 FN2/FN3 잠금
  bm set numlock-layer <0~3>          NumLock 이 켜졌을 때 쓸 레이어. 0 쓰지 않음, 1 FN, 2 FN2, 3 FN3
  bm set debounce <0~100>             디바운스 값. 예전 클라이언트는 1~10 을 썼습니다

지금 값은 bm info 로 봅니다. RGB LED 개수는 아직 바꿀 수 없습니다.";

/// 다루는 설정의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Keymap,
    Macro,
    QuickMacro,
    DualAction,
}

impl Kind {
    fn parse(word: &str) -> AnyResult<Self> {
        Ok(match word {
            "keymap" => Kind::Keymap,
            "macro" => Kind::Macro,
            "qmacro" => Kind::QuickMacro,
            "dualaction" => Kind::DualAction,
            _ => return Err(format!("알 수 없는 종류입니다: {word}\n{USAGE}").into()),
        })
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Keymap => "키맵",
            Kind::Macro => "커스텀 매크로",
            Kind::QuickMacro => "퀵 매크로",
            Kind::DualAction => "듀얼 액션",
        }
    }

    fn region(self) -> Option<Region> {
        match self {
            Kind::Keymap => Some(Region::Keymap),
            Kind::Macro => Some(Region::CustomMacro),
            Kind::DualAction => Some(Region::DualAction),
            Kind::QuickMacro => None,
        }
    }
}

/// 명령 뒤에 붙는 선택 항목.
#[derive(Debug, Default)]
struct Options {
    selection: Option<usize>,
    show_keys: bool,
    force: bool,
    yes: bool,
    all_pages: bool,
    board: Option<FirmwareKind>,
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let (options, words) = match parse_options(&raw) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let words: Vec<&str> = words.iter().map(String::as_str).collect();

    let result = match words.as_slice() {
        ["list"] => list(),
        ["keys"] => print_keys(),
        ["info"] => info(&options),
        ["read", kind] => Kind::parse(kind).and_then(|kind| read(&options, kind)),
        ["show", kind] => Kind::parse(kind).and_then(|kind| show(&options, kind, None)),
        ["show", kind, path] => Kind::parse(kind).and_then(|kind| show(&options, kind, Some(path))),
        ["save", kind, path] => Kind::parse(kind).and_then(|kind| save(&options, kind, path)),
        ["compare", kind, path] => Kind::parse(kind).and_then(|kind| compare(&options, kind, path)),
        ["check", path] => check(&options, path),
        ["convert", input, output] => convert(&options, input, output),
        ["set", request @ ..] => set(&options, request),
        ["bootloader", action] => bootloader_command(&options, action),
        ["restart"] => restart(&options),
        ["upload", kind, path] => {
            Kind::parse(kind).and_then(|kind| upload(&options, kind, path))
        }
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

/// 선택 항목과 나머지 낱말을 가른다.
fn parse_options(raw: &[String]) -> Result<(Options, Vec<String>), String> {
    let mut options = Options::default();
    let mut words = Vec::new();
    let mut iter = raw.iter();
    while let Some(word) = iter.next() {
        match word.as_str() {
            "-d" => {
                let number = iter.next().and_then(|number| number.parse().ok());
                options.selection =
                    Some(number.ok_or("-d 뒤에는 bm list 가 보여 주는 번호를 적습니다.")?);
            }
            "--keys" => options.show_keys = true,
            "--force" => options.force = true,
            "--yes" => options.yes = true,
            "--all-pages" => options.all_pages = true,
            "--board" => {
                options.board = Some(match iter.next().map(String::as_str) {
                    Some("gb") => FirmwareKind::Gb,
                    Some("gb4u") => FirmwareKind::Gb4u,
                    Some("gb4u-aikon") => FirmwareKind::Gb4uAikon,
                    _ => return Err("--board 뒤에는 gb, gb4u, gb4u-aikon 중 하나를 적습니다.".into()),
                });
            }
            other if other.starts_with("--") => return Err(format!("알 수 없는 항목입니다: {other}")),
            _ => words.push(word.clone()),
        }
    }
    Ok((options, words))
}

/// 키보드 없이 파일만 다룰 때 쓰는 기판 정보.
fn offline_layout(options: &Options) -> BoardLayout {
    BoardLayout::for_firmware(options.board.unwrap_or(FirmwareKind::Gb))
        .expect("--board 로 고를 수 있는 기판은 모두 정보가 있다")
}

/// 연결된 키보드들의 설정용 컬렉션. 순서가 `bm list` 의 번호다.
fn keyboards() -> AnyResult<Vec<DeviceEntry>> {
    Ok(bm_hid::list_devices(VENDOR_ID, PRODUCT_ID)?
        .into_iter()
        .filter(|entry| entry.usage_page == VENDOR_USAGE_PAGE)
        .collect())
}

/// 대상 키보드를 고른다.
///
/// 여러 대가 연결돼 있는데 번호를 주지 않으면 고르지 않는다. 엉뚱한 키보드를 건드리지 않기 위해서다.
fn select_keyboard(selection: Option<usize>) -> AnyResult<DeviceEntry> {
    let mut entries = keyboards()?;
    let index = match (selection, entries.len()) {
        (_, 0) => return Err("연결된 ps2avrGB 키보드가 없습니다.".into()),
        (None, 1) => 0,
        (None, count) => {
            return Err(format!(
                "키보드가 {count}대 연결돼 있습니다. bm list 로 번호를 확인한 뒤 bm -d <번호> ... 로 고르세요."
            )
            .into())
        }
        (Some(index), count) if index >= count => {
            return Err(format!("번호 {index} 인 키보드가 없습니다. 연결된 키보드는 {count}대입니다.").into())
        }
        (Some(index), _) => index,
    };
    Ok(entries.swap_remove(index))
}

/// 대상 키보드를 연다.
fn open_keyboard(selection: Option<usize>) -> AnyResult<Keyboard<HidDevice>> {
    Ok(Keyboard::new(bm_hid::open(&select_keyboard(selection)?)?))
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

fn print_keys() -> AnyResult<()> {
    for (index, name) in keys::all() {
        println!("{index:3}  {name}");
    }
    Ok(())
}

fn info(options: &Options) -> AnyResult<()> {
    let info = open_keyboard(options.selection)?.read_info()?;

    let (major, minor, patch) = info.version;
    println!("펌웨어          : {} {major}.{minor}.{patch}", info.firmware);
    println!("RGB LED 개수    : {}", info.led_count);
    println!(
        "퀵 매크로 한 칸 : {}바이트",
        if info.has_quick_macro_extra() { QUICK_MACRO_SIZE } else { QUICK_MACRO_BASE_SIZE }
    );
    println!();
    println!("옵션 (왼쪽 이름을 bm set 에 씁니다)");
    for (name, value) in setting_lines(&info) {
        println!("  {name:<20}: {value}");
    }
    Ok(())
}

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

/// FN 잠금 표시 값을 화면에 쓰는 글로 바꾼다. 색 번호는 1부터 센다.
fn fn_lock_text(value: u8) -> String {
    if value == FN_LOCK_LED_NONE {
        "none".to_string()
    } else {
        (u16::from(value) + 1).to_string()
    }
}

/// 바꿀 수 있는 옵션의 이름과 지금 값. 이름은 `bm set` 에 쓰는 것과 같다.
fn setting_lines(info: &DeviceInfo) -> Vec<(&'static str, String)> {
    let join = |colors: &[Rgb]| colors.iter().map(Rgb::to_string).collect::<Vec<_>>().join(" ");
    vec![
        ("rgb-mode", info.rgb_mode.to_string()),
        ("rgb-brightness", info.rgb_brightness.to_string()),
        ("rgb-color", join(&info.colors)),
        ("rainbow", join(&info.rainbow)),
        ("fade", info.fade_type.to_string()),
        ("rgb-speed", info.transition_delay.to_string()),
        ("key-mode", info.key_event_mode.to_string()),
        ("key-color", info.key_color.to_string()),
        ("led-mode", info.full_led_mode.to_string()),
        ("led-brightness", info.full_led_brightness.to_string()),
        ("led-off-at-power-on", on_off(info.led_off_at_power_on).to_string()),
        ("esc-tilde", on_off(info.esc_to_tilde).to_string()),
        (
            "fn-lock-led",
            format!("{} {}", fn_lock_text(info.fn2_lock_led), fn_lock_text(info.fn3_lock_led)),
        ),
        (
            "lock-led",
            format!(
                "num {}, caps {}, scroll {}",
                info.lock_led_modes[0], info.lock_led_modes[1], info.lock_led_modes[2]
            ),
        ),
        ("numlock-layer", info.numlock_layer.to_string()),
        ("debounce", info.debounce.to_string()),
    ]
}

fn hex_line(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
}

/// 한 종류의 설정 전체. 퀵 매크로는 항상 칸마다 76바이트로 맞춘다.
struct Loaded {
    layout: BoardLayout,
    data: Vec<u8>,
    /// 퀵 매크로에서, 원본에 실제로 있던 한 칸의 크기(48 또는 76).
    quick_slot_size: usize,
}

fn load_from_device(options: &Options, kind: Kind) -> AnyResult<Loaded> {
    let keyboard = open_keyboard(options.selection)?;
    let layout = keyboard.read_layout()?;
    let mut quick_slot_size = QUICK_MACRO_SIZE;

    let data = match kind {
        Kind::Keymap => keyboard.read_keymap(&layout)?,
        Kind::Macro => {
            let mut all = Vec::with_capacity(CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE);
            for index in 0..CUSTOM_MACRO_COUNT {
                all.extend(keyboard.read_custom_macro(index)?);
            }
            all
        }
        Kind::QuickMacro => {
            let (all, slot_size) = read_quick_macros(&keyboard)?;
            quick_slot_size = slot_size;
            all
        }
        Kind::DualAction => {
            let mut table = keyboard.read_dual_action()?;
            table.truncate(savefile::DUAL_ACTION_FILE_SIZE);
            table
        }
    };
    Ok(Loaded { layout, data, quick_slot_size })
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn wrong_extension(kind: Kind, extension: &str) -> Box<dyn Error> {
    format!("{} 파일의 확장자로 .{extension} 는 쓸 수 없습니다.", kind.name()).into()
}

fn load_from_file(path: &str, kind: Kind, layout: BoardLayout) -> AnyResult<Loaded> {
    let text = std::fs::read_to_string(path)?;
    let mut quick_slot_size = QUICK_MACRO_SIZE;

    let data = match (kind, extension(path).as_str()) {
        (Kind::Keymap, "json") => savefile::keymap_from_json(&text, &layout)?,
        (Kind::QuickMacro, "json") => {
            let file = savefile::quick_macros_from_json(&text)?;
            quick_slot_size = file.slot_size;
            (0..QUICK_MACRO_COUNT).flat_map(|index| file.full_slot(index)).collect()
        }
        (Kind::Keymap | Kind::Macro | Kind::DualAction, "hex") => {
            let region = kind.region().expect("퀵 매크로가 아닌 종류는 플래시 영역이 있다");
            savefile::region_from_hex(&text, &layout, region)?
        }
        (_, other) => return Err(wrong_extension(kind, other)),
    };
    Ok(Loaded { layout, data, quick_slot_size })
}

const LAYER_NAMES: [&str; LAYERS] = ["Normal", "FN", "FN2", "FN3"];

/// 매크로 종류별 해석 방법, 한 칸의 크기, 화면에 쓸 이름.
fn macro_shape(kind: Kind) -> (MacroKind, usize, &'static str) {
    match kind {
        Kind::Macro => (MacroKind::Custom, CUSTOM_MACRO_SIZE, "CST Mac"),
        _ => (MacroKind::Quick, QUICK_MACRO_SIZE, "Macro"),
    }
}

fn read(options: &Options, kind: Kind) -> AnyResult<()> {
    let loaded = load_from_device(options, kind)?;
    match kind {
        Kind::Keymap => {
            for (layer, name) in LAYER_NAMES.iter().enumerate() {
                println!("[{name}]");
                let start = layer * loaded.layout.layer_size();
                for row in 0..loaded.layout.rows {
                    let offset = start + loaded.layout.key_offset(row, 0);
                    println!("  행 {row:2}: {}", hex_line(&loaded.data[offset..offset + COLUMNS]));
                }
            }
        }
        Kind::Macro | Kind::QuickMacro => {
            let (macro_kind, slot_size, title) = macro_shape(kind);
            for (index, slot) in loaded.data.chunks(slot_size).enumerate() {
                let used = macros::decode(macro_kind, slot).used_bytes;
                println!("{title}{:<2} ({used:3}/{slot_size}): {}", index + 1, hex_line(&slot[..used]));
            }
        }
        Kind::DualAction => {
            for (index, pair) in loaded.data.chunks(2).take(DUAL_ACTION_COUNT).enumerate() {
                println!("Dual Act{:<2}: 조합 {:3}, 단독 {:3}", index + 1, pair[0], pair[1]);
            }
        }
    }
    Ok(())
}

fn show(options: &Options, kind: Kind, path: Option<&str>) -> AnyResult<()> {
    let loaded = match path {
        Some(path) => load_from_file(path, kind, offline_layout(options))?,
        None => load_from_device(options, kind)?,
    };
    print_loaded(kind, &loaded, options.show_keys);
    Ok(())
}

fn print_loaded(kind: Kind, loaded: &Loaded, show_keys: bool) {
    match kind {
        Kind::Keymap => print_keymap(&loaded.layout, &loaded.data),
        Kind::DualAction => print_dual_action(&loaded.data),
        Kind::Macro | Kind::QuickMacro => {
            if kind == Kind::QuickMacro && loaded.quick_slot_size != QUICK_MACRO_SIZE {
                println!(
                    "원본의 한 칸은 {}바이트입니다. 뒤는 0 으로 채워 76바이트로 봅니다.",
                    loaded.quick_slot_size
                );
            }
            print_macros(kind, &loaded.data, show_keys);
        }
    }
}

fn cell_text(index: u8) -> String {
    match index {
        0 => "-".to_string(),
        _ => keys::label(index),
    }
}

fn print_keymap(layout: &BoardLayout, keymap: &[u8]) {
    let width = keymap.iter().map(|&index| cell_text(index).len()).max().unwrap_or(1);
    for (layer, name) in LAYER_NAMES.iter().enumerate() {
        println!("[{name}]");
        let start = layer * layout.layer_size();
        for row in 0..layout.rows {
            let offset = start + layout.key_offset(row, 0);
            let cells: Vec<String> = keymap[offset..offset + COLUMNS]
                .iter()
                .map(|&index| format!("{:<width$}", cell_text(index)))
                .collect();
            println!("  행 {row:2}: {}", cells.join(" ").trim_end());
        }
    }
    let unnamed = keymap.iter().filter(|&&index| index != 0 && keys::name(index).is_none()).count();
    if unnamed > 0 {
        println!("이름이 없는 번호가 {unnamed}칸 있습니다. #번호 로 표시했습니다.");
    }
}

fn print_dual_action(table: &[u8]) {
    let mut used = 0;
    for (index, pair) in table.chunks(2).take(DUAL_ACTION_COUNT).enumerate() {
        let (compound, alone) = (pair[0], pair[1]);
        // 펌웨어와 예전 클라이언트 모두 0 이나 255 가 든 칸은 쓰지 않는 칸으로 본다.
        if [compound, alone].iter().any(|&value| value == 0 || value == 0xFF) {
            continue;
        }
        used += 1;
        println!(
            "Dual Act{:<2}: 누르고 있으면 {}, 짧게 누르면 {}",
            index + 1,
            keys::label(compound),
            keys::label(alone)
        );
    }
    println!("쓰는 칸 {used}/{DUAL_ACTION_COUNT}");
}

fn print_macros(kind: Kind, data: &[u8], show_keys: bool) {
    let (macro_kind, slot_size, title) = macro_shape(kind);
    for (index, slot) in data.chunks(slot_size).enumerate() {
        let decoded = macros::decode(macro_kind, slot);
        let mut line = format!(
            "{title}{:<2}: {:2}단계, {:3}/{slot_size}바이트",
            index + 1,
            decoded.steps.len(),
            decoded.used_bytes
        );
        if !decoded.held_at_end.is_empty() {
            let held: Vec<String> = decoded.held_at_end.iter().map(|&key| keys::label(key)).collect();
            line.push_str(&format!(", 눌린 채 끝나는 키: {}", held.join(" ")));
        }
        if decoded.flag_mismatches > 0 {
            line.push_str(&format!(", 누름 표시가 순서와 다른 단계 {}개", decoded.flag_mismatches));
        }
        println!("{line}");
        if show_keys && !decoded.steps.is_empty() {
            let actions: Vec<String> =
                macros::actions(&decoded.steps).iter().map(ToString::to_string).collect();
            println!("    {}", actions.join(", "));
        }
    }
    if !show_keys {
        println!("내용까지 보려면 --keys 를 붙입니다.");
    }
}

/// 종류와 확장자에 맞는 파일 글을 만든다.
fn file_text(kind: Kind, path: &str, loaded: &Loaded) -> AnyResult<String> {
    Ok(match (kind, extension(path).as_str()) {
        (Kind::Keymap, "json") => savefile::keymap_to_json(&loaded.layout, &loaded.data)?,
        (Kind::QuickMacro, "json") => savefile::quick_macros_to_json(&loaded.data)?,
        (Kind::Keymap | Kind::Macro | Kind::DualAction, "hex") => {
            let region = kind.region().expect("퀵 매크로가 아닌 종류는 플래시 영역이 있다");
            savefile::region_to_hex(&loaded.layout, region, &loaded.data)?
        }
        (_, other) => return Err(wrong_extension(kind, other)),
    })
}

/// 파일을 쓴다. `force` 가 아니면 이미 있는 파일은 건드리지 않는다.
fn write_file(path: &str, text: &str, force: bool) -> AnyResult<()> {
    let mut open = OpenOptions::new();
    open.write(true);
    if force {
        open.create(true).truncate(true);
    } else {
        open.create_new(true);
    }
    let mut file = open.open(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => {
            format!("{path} 가 이미 있습니다. 덮어쓰려면 --force 를 붙입니다.")
        }
        _ => format!("{path} 를 만들지 못했습니다: {error}"),
    })?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

/// 파일을 쓰고, 다시 읽어 같은 내용인지 확인한다.
fn write_and_verify(kind: Kind, path: &str, loaded: &Loaded, force: bool) -> AnyResult<()> {
    let text = file_text(kind, path, loaded)?;
    write_file(path, &text, force)?;
    let again = load_from_file(path, kind, loaded.layout)?;
    if again.data != loaded.data {
        return Err(format!("{path} 를 다시 읽은 내용이 저장한 내용과 다릅니다.").into());
    }
    println!(
        "{} {}바이트를 {path} 에 저장했습니다. 다시 읽어 같은지 확인했습니다.",
        kind.name(),
        loaded.data.len()
    );
    Ok(())
}

fn save(options: &Options, kind: Kind, path: &str) -> AnyResult<()> {
    // 키보드를 읽기 전에 확장자부터 본다. 잘못된 이름이면 읽을 필요가 없다.
    match (kind, extension(path).as_str()) {
        (Kind::Keymap, "hex" | "json") | (Kind::QuickMacro, "json") => {}
        (Kind::Macro | Kind::DualAction, "hex") => {}
        (_, other) => return Err(wrong_extension(kind, other)),
    }
    let loaded = load_from_device(options, kind)?;
    write_and_verify(kind, path, &loaded, options.force)
}

/// 키보드에서 읽은 값과 저장해 둔 파일의 값을 비교한다.
fn compare(options: &Options, kind: Kind, path: &str) -> AnyResult<()> {
    let device = load_from_device(options, kind)?;
    let file = load_from_file(path, kind, device.layout)?;
    println!("키보드: {}바이트", device.data.len());
    println!("파일  : {}바이트", file.data.len());

    if kind == Kind::QuickMacro {
        let compared = file.quick_slot_size.min(device.quick_slot_size);
        if compared != QUICK_MACRO_SIZE {
            println!("한 칸이 {compared}바이트인 쪽이 있어, 칸마다 앞 {compared}바이트만 비교합니다.");
        }
        let different: Vec<usize> = (0..QUICK_MACRO_COUNT)
            .filter(|&index| {
                let start = index * QUICK_MACRO_SIZE;
                device.data[start..start + compared] != file.data[start..start + compared]
            })
            .map(|index| index + 1)
            .collect();
        if different.is_empty() {
            println!("결과  : 12칸이 모두 같습니다.");
        } else {
            println!("결과  : 다른 칸 {different:?}");
        }
        return Ok(());
    }

    let differences: Vec<usize> =
        (0..device.data.len()).filter(|&i| device.data[i] != file.data[i]).collect();
    if differences.is_empty() {
        println!("결과  : 같습니다.");
        return Ok(());
    }
    println!("결과  : {}바이트가 다릅니다.", differences.len());
    // 매크로는 입력 내용이 드러나지 않도록 다른 칸의 번호만 보여 준다.
    if kind == Kind::Macro {
        let mut slots: Vec<usize> =
            differences.iter().map(|offset| offset / CUSTOM_MACRO_SIZE + 1).collect();
        slots.dedup();
        println!("  다른 칸 {slots:?}");
    } else {
        for &offset in differences.iter().take(16) {
            println!(
                "  위치 {offset:4}: 키보드 {:02X}, 파일 {:02X}",
                device.data[offset], file.data[offset]
            );
        }
    }
    Ok(())
}

/// 파일의 내용을 보고 어떤 종류인지 알아낸다.
fn detect_kind(path: &str, text: &str, layout: &BoardLayout) -> AnyResult<Kind> {
    match extension(path).as_str() {
        "hex" => Ok(match savefile::identify_hex(text, layout)? {
            Region::Keymap => Kind::Keymap,
            Region::CustomMacro => Kind::Macro,
            Region::DualAction => Kind::DualAction,
        }),
        // 키맵은 배열로, 퀵 매크로는 객체로 시작한다.
        "json" => match text.trim_start_matches('\u{feff}').trim_start().chars().next() {
            Some('[') => Ok(Kind::Keymap),
            Some('{') => Ok(Kind::QuickMacro),
            _ => Err("JSON 파일이 배열이나 객체로 시작하지 않습니다.".into()),
        },
        other => {
            Err(format!("확장자 .{other} 는 저장 파일이 아닙니다. .hex 나 .json 이어야 합니다.").into())
        }
    }
}

fn check(options: &Options, path: &str) -> AnyResult<()> {
    let layout = offline_layout(options);
    let text = std::fs::read_to_string(path)?;
    let kind = detect_kind(path, &text, &layout)?;
    let loaded = load_from_file(path, kind, layout)?;

    println!("종류  : {}", kind.name());
    println!("크기  : {}바이트", loaded.data.len());
    match kind {
        Kind::Keymap => {
            let assigned = loaded.data.iter().filter(|&&index| index != 0).count();
            let unnamed = loaded
                .data
                .iter()
                .filter(|&&index| index != 0 && keys::name(index).is_none())
                .count();
            println!(
                "내용  : {LAYERS}개 레이어 × {}행 × {COLUMNS}열, 키가 지정된 칸 {assigned}개",
                layout.rows
            );
            if unnamed > 0 {
                println!("이름이 없는 번호가 {unnamed}칸 있습니다.");
            }
        }
        Kind::DualAction => print_dual_action(&loaded.data),
        Kind::Macro | Kind::QuickMacro => print_loaded(kind, &loaded, false),
    }
    println!("결과  : 읽을 수 있는 파일입니다.");
    Ok(())
}

fn convert(options: &Options, input: &str, output: &str) -> AnyResult<()> {
    let loaded = load_from_file(input, Kind::Keymap, offline_layout(options))?;
    write_and_verify(Kind::Keymap, output, &loaded, options.force)
}

/// 키보드의 퀵 매크로 12칸을 읽는다.
///
/// 칸마다 76바이트로 맞춰 이어 붙이고, 키보드가 실제로 돌려준 한 칸의 크기를 함께 돌려준다.
fn read_quick_macros(keyboard: &Keyboard<HidDevice>) -> AnyResult<(Vec<u8>, usize)> {
    let with_extra = keyboard.read_info()?.has_quick_macro_extra();
    let mut slot_size = QUICK_MACRO_SIZE;
    let mut all = Vec::with_capacity(QUICK_MACRO_COUNT * QUICK_MACRO_SIZE);
    for index in 0..QUICK_MACRO_COUNT {
        let mut slot = keyboard.read_quick_macro(index, with_extra)?;
        slot_size = slot.len();
        slot.resize(QUICK_MACRO_SIZE, 0);
        all.extend(slot);
    }
    Ok((all, slot_size))
}

/// `bm set` 이 받은 요청.
enum SetRequest {
    One(Setting),
    Rainbow([Rgb; RAINBOW_COLOR_COUNT]),
}

fn parse_number(name: &str, word: &str) -> AnyResult<u8> {
    word.parse()
        .map_err(|_| format!("{name} 의 값 {word} 은(는) 0~255 사이의 숫자가 아닙니다.").into())
}

fn parse_color(word: &str) -> AnyResult<Rgb> {
    Rgb::from_hex(word)
        .ok_or_else(|| format!("색 {word} 은(는) RRGGBB 형식이 아닙니다. 예: FF8800").into())
}

fn parse_on_off(name: &str, word: &str) -> AnyResult<bool> {
    match word {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("{name} 의 값은 on 또는 off 입니다. 받은 값: {word}").into()),
    }
}

/// FN 잠금 표시 색. 화면에서는 1~3 으로 쓰고, 펌웨어에는 0~2 로 보낸다.
fn parse_fn_lock(word: &str) -> AnyResult<u8> {
    match word {
        "none" => Ok(FN_LOCK_LED_NONE),
        "1" => Ok(0),
        "2" => Ok(1),
        "3" => Ok(2),
        _ => Err(format!("fn-lock-led 의 값은 1~3 또는 none 입니다. 받은 값: {word}").into()),
    }
}

fn parse_set_request(words: &[&str]) -> AnyResult<SetRequest> {
    let (name, values) = match words {
        [name, values @ ..] => (*name, values),
        [] => return Err(SET_USAGE.into()),
    };
    let number = |word: &str| parse_number(name, word);

    let setting = match (name, values) {
        ("rgb-mode", [value]) => Setting::RgbMode(number(value)?),
        ("rgb-brightness", [value]) => Setting::RgbBrightness(number(value)?),
        ("rgb-color", [slot, color]) => {
            Setting::RgbColor { slot: number(slot)?, color: parse_color(color)? }
        }
        ("rainbow", colors) if colors.len() == RAINBOW_COLOR_COUNT => {
            let mut parsed = [Rgb { r: 0, g: 0, b: 0 }; RAINBOW_COLOR_COUNT];
            for (slot, word) in parsed.iter_mut().zip(colors) {
                *slot = parse_color(word)?;
            }
            return Ok(SetRequest::Rainbow(parsed));
        }
        ("fade", [value]) => Setting::FadeType(number(value)?),
        ("rgb-speed", [value]) => Setting::TransitionDelay(number(value)?),
        ("key-mode", [value]) => Setting::KeyEventMode(number(value)?),
        ("key-color", [color]) => Setting::KeyColor(parse_color(color)?),
        ("led-mode", [value]) => Setting::FullLedMode(number(value)?),
        ("led-brightness", [value]) => Setting::FullLedBrightness(number(value)?),
        ("led-off-at-power-on", [value]) => Setting::LedOffAtPowerOn(parse_on_off(name, value)?),
        ("esc-tilde", [value]) => Setting::EscToTilde(parse_on_off(name, value)?),
        ("fn-lock-led", [fn2, fn3]) => {
            Setting::FnLockLed { fn2: parse_fn_lock(fn2)?, fn3: parse_fn_lock(fn3)? }
        }
        ("lock-led", [key, mode]) => {
            let key = match *key {
                "num" => LockKey::Num,
                "caps" => LockKey::Caps,
                "scroll" => LockKey::Scroll,
                other => {
                    return Err(format!(
                        "lock-led 의 대상은 num, caps, scroll 중 하나입니다. 받은 값: {other}"
                    )
                    .into())
                }
            };
            Setting::LockLed { key, mode: number(mode)? }
        }
        ("numlock-layer", [value]) => Setting::NumlockLayer(number(value)?),
        ("debounce", [value]) => Setting::Debounce(number(value)?),
        _ => {
            return Err(format!(
                "알 수 없는 옵션이거나 값의 개수가 맞지 않습니다: {}\n{SET_USAGE}",
                words.join(" ")
            )
            .into())
        }
    };
    Ok(SetRequest::One(setting))
}

/// 옵션 하나를 바꾸고, 바꾸기 전과 후의 값을 보여 준다.
fn set(options: &Options, words: &[&str]) -> AnyResult<()> {
    if words.is_empty() {
        println!("{SET_USAGE}");
        return Ok(());
    }
    let request = parse_set_request(words)?;
    // 키보드를 열기 전에 값의 범위부터 본다.
    if let SetRequest::One(setting) = &request {
        setting.validate()?;
    }

    let keyboard = open_keyboard(options.selection)?;
    let before = keyboard.read_info()?;
    let after = match &request {
        SetRequest::One(setting) => keyboard.apply_setting(setting)?,
        SetRequest::Rainbow(colors) => keyboard.write_rainbow(colors)?,
    };

    let name = words[0];
    let value_of = |info: &DeviceInfo| {
        setting_lines(info)
            .into_iter()
            .find(|(line, _)| *line == name)
            .map(|(_, value)| value)
            .unwrap_or_default()
    };
    let (old, new) = (value_of(&before), value_of(&after));
    if old == new {
        println!("{name}: {new} (바꾸기 전과 같습니다)");
    } else {
        println!("{name}: {old} → {new}");
    }
    if let SetRequest::One(Setting::RgbBrightness(wanted)) = request {
        if after.rgb_brightness != wanted {
            println!("키보드가 LED 개수에 따른 한도에 맞춰 {wanted} 보다 낮췄습니다.");
        }
    }
    println!("키보드에서 다시 읽어 확인했습니다.");
    Ok(())
}

/// 저장해 둔 퀵 매크로 파일을 키보드에 올린다.
///
/// `--yes` 가 없으면 쓰지 않고, 키보드와 파일이 다른 칸만 알려 준다. 매크로의 내용은 보여 주지 않는다.
fn upload_quick_macros(options: &Options, path: &str) -> AnyResult<()> {
    let kind = Kind::QuickMacro;
    if extension(path) != "json" {
        return Err(wrong_extension(kind, &extension(path)));
    }
    let file = savefile::quick_macros_from_json(&std::fs::read_to_string(path)?)?;
    let data: Vec<u8> = (0..QUICK_MACRO_COUNT).flat_map(|index| file.full_slot(index)).collect();

    let keyboard = open_keyboard(options.selection)?;
    let info = keyboard.read_info()?;
    if !info.has_quick_macro_extra() {
        let (major, minor, patch) = info.version;
        return Err(format!(
            "펌웨어 {major}.{minor}.{patch} 에는 퀵 매크로를 올릴 수 없습니다. 1.5.0 이상에서만 확인했습니다."
        )
        .into());
    }
    let (current, _) = read_quick_macros(&keyboard)?;
    let different: Vec<String> = current
        .chunks(QUICK_MACRO_SIZE)
        .zip(data.chunks(QUICK_MACRO_SIZE))
        .enumerate()
        .filter(|(_, (on_keyboard, in_file))| on_keyboard != in_file)
        .map(|(index, _)| (index + 1).to_string())
        .collect();

    if file.slot_size != QUICK_MACRO_SIZE {
        println!(
            "파일의 한 칸은 {}바이트입니다. 뒤를 0 으로 채워 76바이트로 올립니다.",
            file.slot_size
        );
    }
    if different.is_empty() {
        println!("키보드의 퀵 매크로 {QUICK_MACRO_COUNT}칸이 이미 파일과 같습니다.");
    } else {
        println!(
            "키보드와 파일이 다른 칸: {} ({QUICK_MACRO_COUNT}칸 중 {}칸)",
            different.join(", "),
            different.len()
        );
    }
    if !options.yes {
        if !different.is_empty() {
            println!("아직 쓰지 않았습니다. 올리면 이 칸들이 파일의 내용으로 바뀝니다.");
            println!("올리려면 --yes 를 붙여 다시 실행하세요.");
        }
        return Ok(());
    }

    keyboard.write_quick_macros(&data)?;
    println!(
        "퀵 매크로를 올렸습니다. 키보드에서 다시 읽어 {QUICK_MACRO_COUNT}칸이 파일과 같은지 확인했습니다."
    );
    Ok(())
}

/// 부트로더가 나타나거나 키보드가 돌아오기를 기다리는 시간.
const DEVICE_WAIT: Duration = Duration::from_secs(60);
/// 장치 목록을 다시 보는 간격.
const DEVICE_POLL: Duration = Duration::from_millis(300);

/// 연결된 부트로더. 벤더 ID 와 제품 ID 가 같은 다른 장치를 제품 이름으로 걸러 낸다.
fn bootloaders() -> AnyResult<Vec<DeviceEntry>> {
    Ok(bm_hid::list_devices(bootloader::VENDOR_ID, bootloader::PRODUCT_ID)?
        .into_iter()
        .filter(|entry| entry.product == bootloader::PRODUCT_NAME)
        .collect())
}

/// `probe` 가 값을 돌려줄 때까지 기다린다. 시간이 다 되면 `None`.
fn wait_for<T>(mut probe: impl FnMut() -> AnyResult<Option<T>>) -> AnyResult<Option<T>> {
    let deadline = Instant::now() + DEVICE_WAIT;
    loop {
        if let Some(found) = probe()? {
            return Ok(Some(found));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(DEVICE_POLL);
    }
}

/// 부트로더가 하나 나타날 때까지 기다렸다가 연다.
fn wait_for_bootloader() -> AnyResult<Bootloader<HidDevice>> {
    let entry = wait_for(|| Ok(bootloaders()?.into_iter().next()))?.ok_or(
        "부트로더가 나타나지 않았습니다. 키보드가 그대로 켜져 있으면 아무것도 바뀌지 않은 것입니다. \
         키보드가 사라졌다면 USB 케이블을 뽑았다 꽂은 뒤 bm bootloader status 로 확인하세요.",
    )?;
    // 장치가 막 나타난 직후에는 열기가 실패할 수 있어 몇 번 다시 해 본다.
    let device = wait_for(|| Ok(bm_hid::open(&entry).ok()))?
        .ok_or("부트로더를 찾았지만 열지 못했습니다.")?;
    Ok(Bootloader::new(device))
}

/// 경로가 `path` 인 키보드가 돌아와 설정 정보를 읽을 수 있을 때까지 기다렸다가 연다.
fn wait_for_keyboard(path: &str) -> AnyResult<Keyboard<HidDevice>> {
    wait_for(|| {
        let Some(entry) = keyboards()?.into_iter().find(|entry| entry.path == path) else {
            return Ok(None);
        };
        let Ok(device) = bm_hid::open(&entry) else {
            return Ok(None);
        };
        let keyboard = Keyboard::new(device);
        Ok(keyboard.read_info().is_ok().then_some(keyboard))
    })?
    .ok_or_else(|| {
        "키보드가 다시 나타나지 않았습니다. bm bootloader status 로 상태를 확인하세요. \
         부트로더 상태로 남아 있으면 bm bootloader leave 로 되돌립니다."
            .into()
    })
}

const STILL_IN_BOOTLOADER: &str = "키보드는 지금 부트로더 상태입니다. bm bootloader leave 로 되돌린 뒤 \
     같은 upload 명령을 다시 실행하세요. 되돌린 키보드에는 일부만 바뀐 내용이 들어 있을 수 있습니다.";

fn bootloader_command(options: &Options, action: &str) -> AnyResult<()> {
    match action {
        "status" => bootloader_status(),
        "enter" => bootloader_enter(options),
        "leave" => bootloader_leave(),
        _ => Err(format!("bootloader 뒤에는 status, enter, leave 중 하나를 적습니다.\n{USAGE}").into()),
    }
}

fn bootloader_status() -> AnyResult<()> {
    let found = bootloaders()?;
    if found.is_empty() {
        println!("부트로더 상태인 키보드가 없습니다.");
    }
    for entry in &found {
        let description = match bm_hid::open(entry).map(Bootloader::new) {
            Ok(boot) => match boot.read_info() {
                Ok(info) => format!(
                    "페이지 {}바이트, 플래시 {}바이트{}",
                    info.page_size,
                    info.flash_size,
                    if info.is_expected() { "" } else { " (이 프로그램이 아는 부트로더가 아닙니다)" }
                ),
                Err(error) => format!("정보를 읽지 못했습니다 ({error})"),
            },
            Err(error) => format!("열지 못했습니다 ({error})"),
        };
        println!("부트로더: {description}");
    }
    println!("펌웨어로 켜진 키보드: {}대", keyboards()?.len());
    Ok(())
}

/// 키보드를 부트로더로 넘기고 부트로더가 나타날 때까지 기다린다. 플래시에는 쓰지 않는다.
fn bootloader_enter(options: &Options) -> AnyResult<()> {
    if !bootloaders()?.is_empty() {
        return Err("이미 부트로더 상태인 키보드가 있습니다. bm bootloader leave 로 먼저 되돌리세요.".into());
    }
    let keyboard = Keyboard::new(bm_hid::open(&select_keyboard(options.selection)?)?);
    keyboard.read_info()?;
    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 부트로더가 나타나는지로 판단한다.
    let _ = keyboard.enter_bootloader();
    drop(keyboard);
    println!("부트로더를 기다립니다...");
    let info = wait_for_bootloader()?.read_info()?;
    println!(
        "부트로더 상태입니다 (페이지 {}바이트, 플래시 {}바이트). 되돌리려면 bm bootloader leave 를 실행하세요.",
        info.page_size, info.flash_size
    );
    Ok(())
}

/// 부트로더 상태인 키보드를 펌웨어로 되돌린다. 플래시에는 쓰지 않는다.
fn bootloader_leave() -> AnyResult<()> {
    let found = bootloaders()?;
    let entry = match found.as_slice() {
        [] => return Err("부트로더 상태인 키보드가 없습니다.".into()),
        [entry] => entry,
        _ => return Err("부트로더 상태인 키보드가 여러 대입니다. 한 대만 남기고 다시 실행하세요.".into()),
    };
    let before = keyboards()?.len();
    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 키보드가 돌아오는지로 판단한다.
    let _ = Bootloader::new(bm_hid::open(entry)?).leave();
    println!("키보드가 다시 켜지기를 기다립니다...");
    let returned = wait_for(|| Ok((bootloaders()?.is_empty() && keyboards()?.len() > before).then_some(())))?;
    if returned.is_none() {
        return Err("키보드가 펌웨어로 돌아오지 않았습니다. USB 케이블을 뽑았다 꽂은 뒤 bm bootloader status 로 확인하세요.".into());
    }
    println!("펌웨어로 돌아왔습니다.");
    list()
}

/// 플래시에 있는 설정 하나를 영역 전체 크기로 읽는다. 듀얼 액션은 128바이트다.
fn read_flash_region(
    keyboard: &Keyboard<HidDevice>,
    layout: &BoardLayout,
    kind: Kind,
) -> AnyResult<Vec<u8>> {
    Ok(match kind {
        Kind::Keymap => keyboard.read_keymap(layout)?,
        Kind::Macro => {
            let mut all = Vec::with_capacity(CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE);
            for index in 0..CUSTOM_MACRO_COUNT {
                all.extend(keyboard.read_custom_macro(index)?);
            }
            all
        }
        Kind::DualAction => keyboard.read_dual_action()?,
        Kind::QuickMacro => return Err("퀵 매크로는 플래시에 있지 않습니다.".into()),
    })
}

/// 지금 내용과 새 내용이 어디가 다른지 한 줄로 알려 준다. 매크로의 내용은 보여 주지 않는다.
fn describe_difference(kind: Kind, current: &[u8], wanted: &[u8]) -> String {
    let numbers = |size: usize| -> Vec<String> {
        current
            .chunks(size)
            .zip(wanted.chunks(size))
            .enumerate()
            .filter(|(_, (old, new))| old != new)
            .map(|(index, _)| (index + 1).to_string())
            .collect()
    };
    match kind {
        Kind::Keymap => {
            let cells = current.iter().zip(wanted).filter(|(old, new)| old != new).count();
            format!("바뀌는 키: {cells}칸")
        }
        Kind::Macro => {
            let slots = numbers(CUSTOM_MACRO_SIZE);
            format!("바뀌는 커스텀 매크로: {}", if slots.is_empty() { "없음".into() } else { slots.join(", ") })
        }
        _ => {
            let pairs = numbers(2);
            format!("바뀌는 듀얼 액션: {}", if pairs.is_empty() { "없음".into() } else { pairs.join(", ") })
        }
    }
}

/// 키맵, 커스텀 매크로, 듀얼 액션 파일을 부트로더를 거쳐 플래시에 쓴다.
///
/// `--yes` 가 없으면 쓰지 않고 무엇이 바뀌는지만 알려 준다. 쓴 뒤에는 펌웨어로 돌아와
/// 다시 읽어서 확인한다.
fn upload_flash(options: &Options, kind: Kind, path: &str) -> AnyResult<()> {
    let region = kind.region().expect("퀵 매크로가 아닌 종류는 플래시 영역이 있다");
    let entry = select_keyboard(options.selection)?;
    let keyboard = Keyboard::new(bm_hid::open(&entry)?);
    let layout = keyboard.read_layout()?;

    // 파일은 기판에 맞는 주소와 길이일 때만 읽힌다.
    let file = load_from_file(path, kind, layout)?;
    let current = read_flash_region(&keyboard, &layout, kind)?;
    // 듀얼 액션 파일은 48바이트이고 영역은 128바이트다. 파일에 없는 뒷부분은 지금 값을 그대로 둔다.
    let mut wanted = current.clone();
    wanted[..file.data.len()].copy_from_slice(&file.data);

    let plan = FlashPlan::new::<bm_hid::HidError>(region.address(&layout), &current, &wanted)?;
    println!("{}", describe_difference(kind, &current, &wanted));
    println!("바뀌는 페이지: {}/{}", plan.changed.len(), plan.pages.len());

    let pages = plan.pages_to_write(options.all_pages);
    if pages.is_empty() {
        println!("키보드의 {} 이(가) 이미 파일과 같습니다. 쓰지 않았습니다.", kind.name());
        return Ok(());
    }
    for page in &pages {
        bootloader::check_page::<bm_hid::HidError>(&layout, page)?;
    }
    if !options.yes {
        println!("아직 쓰지 않았습니다. 올리면 키보드가 잠시 꺼졌다가 부트로더로 켜지고, 다 쓴 뒤 다시 켜집니다.");
        println!("올리려면 --yes 를 붙여 다시 실행하세요.");
        return Ok(());
    }
    if !bootloaders()?.is_empty() {
        return Err("이미 부트로더 상태인 키보드가 있습니다. bm bootloader leave 로 먼저 되돌리세요.".into());
    }

    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 부트로더가 나타나는지로 판단한다.
    let _ = keyboard.enter_bootloader();
    drop(keyboard);
    println!("부트로더를 기다립니다...");
    let started = Instant::now();
    let boot = wait_for_bootloader()?;
    println!("부트로더가 {:.1}초 만에 나타났습니다.", started.elapsed().as_secs_f32());

    println!("플래시에 씁니다. {}페이지", pages.len());
    if let Err(error) = boot.write_pages(&layout, &pages, |_, _| {}) {
        return Err(format!("{error}\n{STILL_IN_BOOTLOADER}").into());
    }
    let last = pages.last().expect("위에서 비어 있지 않은 것을 확인했다");
    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 키보드가 돌아오는지로 판단한다.
    let left = boot.leave_after(last);
    drop(boot);

    println!("키보드가 다시 켜지기를 기다립니다...");
    let started = Instant::now();
    let keyboard = wait_for_keyboard(&entry.path)?;
    println!("키보드가 {:.1}초 만에 돌아왔습니다.", started.elapsed().as_secs_f32());
    if let Err(error) = left {
        println!("참고: 펌웨어로 돌아가라는 요청은 실패로 돌아왔습니다 ({error}). 키보드가 먼저 재시작하면 생기는 일입니다.");
    }
    let after = read_flash_region(&keyboard, &layout, kind)?;
    if after != wanted {
        return Err(format!(
            "썼지만 키보드에서 다시 읽은 내용이 파일과 다릅니다. {} 같은 upload 명령을 다시 실행하세요.",
            describe_difference(kind, &after, &wanted).replace("바뀌는", "아직 다른")
        )
        .into());
    }
    println!(
        "{} 을(를) 올렸습니다. 키보드에서 다시 읽어 파일과 같은지 확인했습니다.",
        kind.name()
    );
    Ok(())
}

/// 저장해 둔 파일을 키보드에 올린다.
fn upload(options: &Options, kind: Kind, path: &str) -> AnyResult<()> {
    match kind {
        Kind::QuickMacro => upload_quick_macros(options, path),
        _ => upload_flash(options, kind, path),
    }
}

/// 키보드를 재시작하고 펌웨어로 돌아올 때까지 기다린다. 설정은 바꾸지 않는다.
fn restart(options: &Options) -> AnyResult<()> {
    let entry = select_keyboard(options.selection)?;
    let keyboard = Keyboard::new(bm_hid::open(&entry)?);
    keyboard.read_info()?;
    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 키보드가 돌아오는지로 판단한다.
    let _ = keyboard.restart();
    drop(keyboard);
    println!("키보드가 다시 켜지기를 기다립니다...");
    // 꺼지기 전에 다시 열리는 일이 없도록 잠시 기다린 뒤에 찾는다.
    std::thread::sleep(Duration::from_secs(2));
    let info = wait_for_keyboard(&entry.path)?.read_info()?;
    let (major, minor, patch) = info.version;
    println!("다시 켜졌습니다: {} {major}.{minor}.{patch}", info.firmware);
    if !bootloaders()?.is_empty() {
        println!("부트로더 상태인 키보드가 있습니다. bm bootloader status 로 확인하세요.");
    }
    Ok(())
}

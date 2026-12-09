//! ps2avrGB 키보드용 명령줄 도구.
//!
//! 지금 있는 명령은 키보드의 설정을 바꾸지 않는다. 키보드에서 읽거나, 파일을 읽고 쓴다.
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
//!
//! 종류는 keymap, macro, qmacro, dualaction 중 하나다.

use std::error::Error;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use bm_core::device_info::FirmwareKind;
use bm_core::keys;
use bm_core::layout::{
    COLUMNS, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, DUAL_ACTION_COUNT, LAYERS, QUICK_MACRO_COUNT,
    QUICK_MACRO_SIZE,
};
use bm_core::macros::{self, MacroKind};
use bm_core::protocol::{PRODUCT_ID, VENDOR_ID, VENDOR_USAGE_PAGE};
use bm_core::savefile::{self, Region};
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

종류   : keymap | macro | qmacro | dualaction
파일   : 키맵은 .hex 또는 .json, 매크로와 듀얼 액션은 .hex, 퀵 매크로는 .json
--keys : 매크로의 내용(입력되는 키)까지 보여 줍니다. 주지 않으면 길이만 보여 줍니다.
--board: 키보드 없이 파일만 다룰 때의 기판. gb(기본값) | gb4u | gb4u-aikon
--force: 이미 있는 파일을 덮어씁니다.

키보드가 여러 대 연결돼 있으면 bm list 가 보여 주는 번호를 -d 로 고릅니다.";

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

fn print_keys() -> AnyResult<()> {
    for (index, name) in keys::all() {
        println!("{index:3}  {name}");
    }
    Ok(())
}

fn info(options: &Options) -> AnyResult<()> {
    let info = open_keyboard(options.selection)?.read_info()?;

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
            let with_extra = keyboard.read_info()?.has_quick_macro_extra();
            let mut all = Vec::with_capacity(QUICK_MACRO_COUNT * QUICK_MACRO_SIZE);
            for index in 0..QUICK_MACRO_COUNT {
                let mut slot = keyboard.read_quick_macro(index, with_extra)?;
                quick_slot_size = slot.len();
                slot.resize(QUICK_MACRO_SIZE, 0);
                all.extend(slot);
            }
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

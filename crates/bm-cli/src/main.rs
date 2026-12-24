//! ps2avrGB 키보드용 명령줄 도구.
//!
//! 키보드의 설정을 바꾸는 명령은 `set` 과 `upload` 둘뿐이다. `bootloader enter` 와 `leave` 는
//! 키보드를 재시작시키지만 설정은 바꾸지 않는다. 나머지는 키보드에서 읽거나, 파일을 읽고 쓴다.
//!
//! - `bm list`                    : 연결된 키보드와 펌웨어 버전을 보여 준다.
//! - `bm keys`                    : 키 번호 표를 보여 준다.
//! - `bm info`                    : 펌웨어 버전과 설정 정보를 보여 준다.
//! - `bm name [이름]`             : 키보드 이름을 이 PC 에 저장하거나 보여 준다. (`bm_ops::settings`)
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
use std::time::Duration;

use bm_core::bootloader::Bootloader;
use bm_core::custom_layout::{self, CustomLayout};
use bm_core::quick_layout::{self, QuickLayout};
use bm_core::device_info::{DeviceInfo, FirmwareKind, Rgb, RECOVERY_COUNT_MAX};
use bm_core::keys;
use bm_core::layout::{
    COLUMNS, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, DUAL_ACTION_COUNT, LAYERS, QUICK_MACRO_BASE_SIZE,
    QUICK_MACRO_COUNT, QUICK_MACRO_SIZE,
};
use bm_core::macros::{self, MacroKind};
use bm_core::options::{LockKey, Setting, FN_LOCK_LED_NONE};
use bm_core::quick;
use bm_core::savefile::{self, Region};
use bm_core::keyboard::RAINBOW_COLOR_COUNT;
use bm_core::{BoardLayout, Keyboard};
use bm_hid::{DeviceEntry, HidDevice};
use bm_ops::settings::{display_label, KeyboardKey, Settings};
use bm_ops::{
    bootloaders, keyboards, read_quick_macros, wait_for_bootloader, wait_for_keyboard, FlashJob,
    Step,
};

type AnyResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// 이 프로그램의 버전. 워크스페이스의 `Cargo.toml` 에 적힌 값이다.
const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
사용법:
  bm version
  bm list
  bm keys
  bm [-d <번호>] info
  bm [-d <번호>] name [<이름> | --clear]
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
bm set 만 입력하면 바꿀 수 있는 옵션을 보여 줍니다.
bm name 은 키보드 이름을 이 PC 에 저장합니다. 이름 없이 쓰면 지금 이름을 보여 줍니다.";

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
    clear: bool,
    board: Option<FirmwareKind>,
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if matches!(raw.as_slice(), [flag] if flag == "--version" || flag == "-V") {
        println!("bm {VERSION}");
        return ExitCode::SUCCESS;
    }
    let (options, words) = match parse_options(&raw) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let words: Vec<&str> = words.iter().map(String::as_str).collect();

    let result = match words.as_slice() {
        ["version"] => {
            println!("bm {VERSION}");
            Ok(())
        }
        ["list"] => list(),
        ["keys"] => print_keys(),
        ["info"] => info(&options),
        ["name", rest @ ..] => name_command(&options, rest),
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
            eprintln!("bm {VERSION}\n\n{USAGE}");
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
            "--clear" => options.clear = true,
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
    let settings = load_settings_or_warn();
    for (index, entry) in entries.iter().enumerate() {
        let description = match bm_hid::open(entry).map(Keyboard::new) {
            Ok(keyboard) => match keyboard.read_info() {
                Ok(info) => {
                    let key = KeyboardKey::new(&entry.serial, info.firmware);
                    display_label(settings.name(&key), &firmware_text(&info))
                }
                Err(error) => format!("정보를 읽지 못했습니다 ({error})"),
            },
            Err(error) => format!("열지 못했습니다 ({error})"),
        };
        println!("{index}: {description}");
    }
    Ok(())
}

/// `ps2avrGB split 2.0.0` 처럼 펌웨어 종류와 버전.
fn firmware_text(info: &DeviceInfo) -> String {
    let (major, minor, patch) = info.version;
    format!("{} {major}.{minor}.{patch}", info.firmware)
}

/// 이 PC 의 설정 파일을 읽는다. 읽지 못하면 알리고 빈 설정으로 계속한다.
fn load_settings_or_warn() -> Settings {
    Settings::load().unwrap_or_else(|error| {
        eprintln!("참고: 설정 파일을 읽지 못해 키보드 이름 없이 보여 줍니다. ({error})");
        Settings::default()
    })
}

/// `bm name` : 키보드 이름을 보여 주거나 붙이거나 지운다.
fn name_command(options: &Options, words: &[&str]) -> AnyResult<()> {
    let entry = select_keyboard(options.selection)?;
    let info = Keyboard::new(bm_hid::open(&entry)?).read_info()?;
    let key = KeyboardKey::new(&entry.serial, info.firmware);
    let mut settings = Settings::load()?;
    let basis = match &key {
        KeyboardKey::Id(id) => format!("고유 ID {id} 로 기억합니다."),
        KeyboardKey::Firmware(kind) => format!(
            "이 펌웨어에는 고유 ID 가 없어 펌웨어 종류({kind})로 기억합니다. 종류가 같은 키보드는 같은 이름으로 보입니다. 펌웨어 2.0.0 부터는 키보드마다 따로 기억합니다."
        ),
    };

    let new_name = match (options.clear, words) {
        (true, []) => String::new(),
        (true, _) => return Err("--clear 와 이름을 함께 쓸 수 없습니다.".into()),
        (false, []) => {
            match settings.name(&key) {
                Some(name) => println!("이름: {name}"),
                None => println!("이름이 없습니다. bm name <이름> 으로 붙입니다."),
            }
            println!("{basis}");
            return Ok(());
        }
        (false, words) => words.join(" "),
    };
    settings.set_name(&key, &new_name)?;
    settings.save()?;
    match settings.name(&key) {
        Some(name) => println!("이름을 \"{name}\" 로 붙였습니다."),
        None => println!("이름을 지웠습니다."),
    }
    println!("{basis}");
    if let Some(path) = settings.path() {
        println!("저장한 곳: {}", path.display());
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
    let entry = select_keyboard(options.selection)?;
    let info = Keyboard::new(bm_hid::open(&entry)?).read_info()?;
    let key = KeyboardKey::new(&entry.serial, info.firmware);

    if let Some(name) = load_settings_or_warn().name(&key) {
        println!("이름            : {name}");
    }
    println!("펌웨어          : {}", firmware_text(&info));
    match &key {
        KeyboardKey::Id(id) => println!("고유 ID         : {id}"),
        KeyboardKey::Firmware(_) => println!("고유 ID         : 없음 (펌웨어 2.0.0 부터)"),
    }
    if let Some(text) = split_link_text(&info) {
        println!("반대쪽 절반     : {text}");
    }
    if let Some(text) = led_chips_text(&info) {
        println!("밑판 LED 칩     : {text}");
    }
    println!("자동 복구       : {}", recovery_text(&info));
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

/// 스플릿 키보드에서 USB 가 없는 반쪽과의 통신 상태. 스플릿이 아니면 `None`.
fn split_link_text(info: &DeviceInfo) -> Option<String> {
    if info.firmware != FirmwareKind::GbSplit && info.firmware != FirmwareKind::Gb4uSplit {
        return None;
    }
    let Some(link) = info.split_link else {
        return Some("알 수 없음 (펌웨어 2.0.1 부터 알려 줍니다)".to_string());
    };
    let now = if link.responding { "응답 중" } else { "응답 없음" };
    let mut text = format!(
        "{now} · 켜진 뒤 끊김 {}번 · 통신이 멈춰 되살림 {}번",
        link.disconnects, link.recoveries
    );
    if let Some(step) = link.last_step {
        text.push_str(&format!(" (마지막: {step} 단계, TWSR {:#04X})", link.last_status));
    }
    Some(text)
}

/// 스플릿 키보드의 두 밑판 LED 칩이 마지막 LED 데이터를 받았는지. 펌웨어 2.0.1 의 스플릿에서만 나온다.
fn led_chips_text(info: &DeviceInfo) -> Option<String> {
    let link = info.split_link?;
    let Some(chips) = link.led_chips else {
        return Some("아직 LED 데이터를 보내지 않음".to_string());
    };
    let took = |ok: bool| if ok { "받음" } else { "받지 않음" };
    Some(format!("마지막 LED 데이터를 왼쪽 {} · 오른쪽 {}", took(chips.left), took(chips.right)))
}

/// 키보드가 멈췄을 때 스스로 풀린 횟수 (펌웨어 2.0.2 의 자동 복구). 누적 값이라 USB 를 다시 꽂아도 남는다.
fn recovery_text(info: &DeviceInfo) -> String {
    let Some(recovery) = info.recovery else {
        return "알 수 없음 (펌웨어 2.0.2 부터 알려 줍니다)".to_string();
    };
    let count = |value: u16| {
        if value >= RECOVERY_COUNT_MAX {
            format!("{RECOVERY_COUNT_MAX}번 이상")
        } else {
            format!("{value}번")
        }
    };
    let mut text = format!(
        "PC 가 키 입력을 가져가지 않아 다시 연결 {} · 키보드가 멈춰 다시 시작 {} (누적)",
        count(recovery.stalls),
        count(recovery.hangs)
    );
    if recovery.reconnects_since_power_on > 0 {
        text.push_str(&format!(" · 켜진 뒤 다시 연결 {}번", recovery.reconnects_since_power_on));
    }
    text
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
    /// 커스텀 매크로의 칸 배치. 키보드는 펌웨어 버전, 파일은 20칸 배치 표시로 정한다(`custom_layout`).
    macro_layout: CustomLayout,
    /// 퀵 매크로의 칸 배치. 키보드는 펌웨어 버전, 파일은 16칸 배치 표시로 정한다(`quick_layout`).
    quick_layout: QuickLayout,
    /// 퀵 매크로에서, 원본에 실제로 있던 한 칸의 크기(48 또는 76).
    quick_slot_size: usize,
}

fn load_from_device(options: &Options, kind: Kind) -> AnyResult<Loaded> {
    let keyboard = open_keyboard(options.selection)?;
    let layout = keyboard.read_layout()?;
    let version = keyboard.read_info()?.version;
    let macro_layout = CustomLayout::for_firmware(version);
    let quick_layout = QuickLayout::for_firmware(version);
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
    Ok(Loaded { layout, data, macro_layout, quick_layout, quick_slot_size })
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn wrong_extension(kind: Kind, extension: &str) -> Box<dyn Error + Send + Sync> {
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
    let macro_layout = if kind == Kind::Macro && custom_layout::has_v2_marker(&data) {
        custom_layout::V2
    } else {
        custom_layout::V1
    };
    let quick_layout = if kind == Kind::QuickMacro && quick_layout::has_v2_marker(&data) {
        quick_layout::V2
    } else {
        quick_layout::V1
    };
    Ok(Loaded { layout, data, macro_layout, quick_layout, quick_slot_size })
}

const LAYER_NAMES: [&str; LAYERS] = ["Normal", "FN", "FN2", "FN3"];

/// 매크로 종류별 해석 방법, 한 칸의 크기, 칸 수, 화면에 쓸 이름.
fn macro_shape(kind: Kind, macro_layout: CustomLayout, quick: QuickLayout) -> (MacroKind, usize, usize, &'static str) {
    match kind {
        Kind::Macro => (MacroKind::Custom, macro_layout.size, macro_layout.count, "CST Mac"),
        _ => (MacroKind::Quick, quick.size, quick.count, "Qck Macro"),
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
            let (macro_kind, slot_size, count, title) = macro_shape(kind, loaded.macro_layout, loaded.quick_layout);
            for (index, slot) in loaded.data.chunks(slot_size).take(count).enumerate() {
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
            if kind == Kind::Macro && loaded.macro_layout == custom_layout::V2 {
                println!("커스텀 매크로 20칸 배치(펌웨어 2.1.0)입니다.");
            }
            if kind == Kind::QuickMacro && loaded.quick_layout == quick_layout::V2 {
                println!("퀵 매크로 16칸 배치(펌웨어 2.1.0)입니다.");
            }
            print_macros(kind, &loaded.data, show_keys, loaded.macro_layout, loaded.quick_layout);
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

fn print_macros(kind: Kind, data: &[u8], show_keys: bool, macro_layout: CustomLayout, quick: QuickLayout) {
    let (macro_kind, slot_size, count, title) = macro_shape(kind, macro_layout, quick);
    for (index, slot) in data.chunks(slot_size).take(count).enumerate() {
        // 커스텀 매크로의 칸 이어 쓰기(펌웨어 2.0.0)도 앞 칸에서 눌린 채 넘어온 키를 셈에 넣는다.
        let decoded = if kind == Kind::QuickMacro {
            macros::decode(macro_kind, slot)
        } else {
            macros::decode_after(macro_kind, slot, &macros::custom_held_before_in(data, index, slot_size))
        };
        // 펌웨어 2.0.0 에서 녹화한 새 형식 퀵 매크로.
        // 앞 칸에서 눌린 채 넘어온 조합 키를 셈에 넣어야 이어 쓴 칸의 뗌을 누름으로 잘못 읽지 않는다.
        let new_format = if kind == Kind::QuickMacro {
            quick::decode_slot_after(slot, &quick::held_before_in(data, index, slot_size))
        } else {
            None
        };
        // 새 형식 칸은 새 형식으로 푼 결과로 센다. 예전 형식으로 풀면 쉼과 이어짐 표시를 키로 센다.
        let (steps, used, held_at_end) = match &new_format {
            Some(slot) => (quick::to_steps(&slot.items).len(), slot.used_bytes, slot.held_at_end.clone()),
            None => (decoded.steps.len(), decoded.used_bytes, decoded.held_at_end.clone()),
        };
        let mut line = format!("{title}{:<2}: {steps:2}단계, {used:3}/{slot_size}바이트", index + 1);
        // 다음 칸으로 이어지는 칸은 조합 키를 다음 칸에서 뗄 수 있다.
        let continues = new_format.as_ref().map_or(decoded.continues, |slot| slot.continues);
        if !held_at_end.is_empty() && !continues {
            let held: Vec<String> = held_at_end.iter().map(|&key| keys::label(key)).collect();
            line.push_str(&format!(", 눌린 채 끝나는 키: {}", held.join(" ")));
        }
        if new_format.is_none() && decoded.flag_mismatches > 0 {
            line.push_str(&format!(", 누름 표시가 순서와 다른 단계 {}개", decoded.flag_mismatches));
        }
        if new_format.is_none() && decoded.resume {
            line.push_str(", 앞 칸에서 이어지는 칸(이 칸의 키로는 재생하지 않음)");
        }
        if new_format.is_none() && decoded.continues {
            line.push_str(", 다음 칸으로 이어짐");
        }
        if let Some(slot) = &new_format {
            let waits: u32 = slot.items.iter().filter_map(quick::Item::wait_ms).sum();
            if waits > 0 {
                line.push_str(&format!(", 쉼 {}.{}초", waits / 1000, waits % 1000 / 100));
            }
            if slot.format == quick::SlotFormat::Continuation {
                line.push_str(", 앞 칸에서 이어 쓴 칸(이 칸의 키로는 재생하지 않음)");
            }
            if slot.continues {
                line.push_str(", 다음 칸으로 이어짐");
            }
            if let Some(byte) = slot.unknown_byte {
                line.push_str(&format!(", 알 수 없는 바이트 {byte:#04X} 에서 멈춤"));
            }
        }
        println!("{line}");
        if !show_keys {
            continue;
        }
        match &new_format {
            Some(slot) if !slot.items.is_empty() => {
                let items: Vec<String> = slot.items.iter().map(ToString::to_string).collect();
                println!("    {}", items.join(", "));
            }
            Some(_) => {}
            None if !decoded.steps.is_empty() => {
                let actions: Vec<String> =
                    macros::actions(&decoded.steps).iter().map(ToString::to_string).collect();
                println!("    {}", actions.join(", "));
            }
            None => {}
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

    if kind == Kind::QuickMacro && (device.quick_layout == quick_layout::V2 || file.quick_layout == quick_layout::V2) {
        if device.quick_layout != file.quick_layout {
            println!("결과  : 칸 배치가 다릅니다(키보드 {}칸, 파일 {}칸). 화면 프로그램으로 파일을 열면 새 배치로 바꿉니다.", device.quick_layout.count, file.quick_layout.count);
            return Ok(());
        }
        let shape = device.quick_layout;
        let different: Vec<usize> = (0..shape.count)
            .filter(|&index| shape.slot(&device.data, index) != shape.slot(&file.data, index))
            .map(|index| index + 1)
            .collect();
        if different.is_empty() {
            println!("결과  : {}칸이 모두 같습니다.", shape.count);
        } else {
            println!("결과  : 다른 칸 {different:?}");
        }
        return Ok(());
    }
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
        let shape = device.macro_layout;
        let mut slots: Vec<usize> = differences
            .iter()
            .filter(|&&offset| offset < shape.count * shape.size)
            .map(|offset| offset / shape.size + 1)
            .collect();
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
    let shape = QuickLayout::for_firmware(info.version);
    let data = quick_file_for(data, shape)?;
    let (current, _) = read_quick_macros(&keyboard)?;
    let different: Vec<String> = (0..shape.count)
        .filter(|&index| shape.slot(&current, index) != shape.slot(&data, index))
        .map(|index| (index + 1).to_string())
        .collect();

    if file.slot_size != QUICK_MACRO_SIZE {
        println!(
            "파일의 한 칸은 {}바이트입니다. 뒤를 0 으로 채워 76바이트로 올립니다.",
            file.slot_size
        );
    }
    let count = shape.count;
    if different.is_empty() {
        println!("키보드의 퀵 매크로 {count}칸이 이미 파일과 같습니다.");
    } else {
        println!("키보드와 파일이 다른 칸: {} ({count}칸 중 {}칸)", different.join(", "), different.len());
    }
    if !options.yes {
        if !different.is_empty() {
            println!("아직 쓰지 않았습니다. 올리면 이 칸들이 파일의 내용으로 바뀝니다.");
            println!("올리려면 --yes 를 붙여 다시 실행하세요.");
        }
        return Ok(());
    }

    keyboard.write_quick_macros(&data)?;
    println!("퀵 매크로를 올렸습니다. 키보드에서 다시 읽어 파일과 같은지 확인했습니다.");
    Ok(())
}

/// 퀵 매크로 파일을 키보드의 칸 배치에 맞춘다. (`macro_file_for` 의 퀵 매크로판)
fn quick_file_for(data: Vec<u8>, keyboard_layout: QuickLayout) -> AnyResult<Vec<u8>> {
    let marked = quick_layout::has_v2_marker(&data);
    match (keyboard_layout == quick_layout::V2, marked) {
        (false, true) => Err("펌웨어 2.1.0 의 16칸 배치로 저장한 파일입니다. 이 키보드(12칸 배치)에는 올릴 수 없습니다.".into()),
        (false, false) | (true, true) => Ok(data),
        (true, false) => {
            if quick_layout::is_empty(&data, quick_layout::V1) {
                let mut data = data;
                quick_layout::put_v2_marker(&mut data);
                return Ok(data);
            }
            let converted = quick_layout::convert_v1_to_v2(&data)?;
            if !converted.moved.is_empty() {
                let moved: Vec<String> = converted
                    .moved
                    .iter()
                    .map(|&(from, to)| format!("{} → {}", keys::label(from), if to == 0 { "-".to_string() } else { keys::label(to) }))
                    .collect();
                return Err(format!(
                    "예전 12칸 배치의 파일입니다. 16칸 배치로 바꾸면 매크로 키의 자리가 바뀌어({}) 키맵도 함께 바꿔야 합니다. \
                     화면 프로그램(bootmapper.exe)에서 이 파일을 열고 \"모두 올리기\"로 키맵과 함께 올리세요.",
                    moved.join(", ")
                )
                .into());
            }
            println!("예전 12칸 배치의 파일을 16칸 배치로 바꿔 올립니다. 매크로 키의 자리는 그대로입니다.");
            Ok(converted.data)
        }
    }
}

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
    if !bootloaders()?.is_empty() {
        println!("키보드가 다시 켜지기를 기다립니다...");
    }
    bm_ops::leave_bootloader()?;
    println!("펌웨어로 돌아왔습니다.");
    list()
}

/// 커스텀 매크로 파일을 키보드의 칸 배치에 맞춘다.
///
/// - 20칸 배치(펌웨어 2.1.0) 키보드에 예전 12칸 배치 파일이면 새 배치로 바꾼다. 그러다 매크로 키의 자리가 바뀌면
///   키맵도 함께 바꿔야 하므로 여기서는 올리지 않고 화면 프로그램의 "새 배치로 바꾸기"를 쓰라고 알린다.
/// - 20칸 배치 키보드에 올릴 때는 표시(`custom_layout::V2_MARKER`)를 적는다.
/// - 12칸 배치 키보드에 20칸 배치 파일은 받지 않는다.
fn macro_file_for(file: &Loaded, keyboard_layout: CustomLayout) -> AnyResult<Vec<u8>> {
    match (keyboard_layout == custom_layout::V2, file.macro_layout == custom_layout::V2) {
        (false, true) => Err("펌웨어 2.1.0 의 20칸 배치로 저장한 파일입니다. 이 키보드(12칸 배치)에는 올릴 수 없습니다.".into()),
        (false, false) => Ok(file.data.clone()),
        (true, true) => Ok(file.data.clone()),
        (true, false) => {
            if custom_layout::is_empty(&file.data, custom_layout::V1) {
                let mut data = file.data.clone();
                custom_layout::put_v2_marker(&mut data);
                return Ok(data);
            }
            let converted = custom_layout::convert_v1_to_v2(&file.data)?;
            if !converted.moved.is_empty() {
                let moved: Vec<String> = converted
                    .moved
                    .iter()
                    .map(|&(from, to)| format!("{} → {}", keys::label(from), if to == 0 { "-".to_string() } else { keys::label(to) }))
                    .collect();
                return Err(format!(
                    "예전 12칸 배치의 파일입니다. 20칸 배치로 바꾸면 매크로 키의 자리가 바뀌어({}) 키맵도 함께 바꿔야 합니다. \
                     화면 프로그램(bootmapper.exe)에서 이 파일을 열고 \"모두 올리기\"로 키맵과 함께 올리세요.",
                    moved.join(", ")
                )
                .into());
            }
            println!("예전 12칸 배치의 파일을 20칸 배치로 바꿔 올립니다. 매크로 키의 자리는 그대로입니다.");
            Ok(converted.data)
        }
    }
}

/// 지금 내용과 새 내용이 어디가 다른지 한 줄로 알려 준다. 매크로의 내용은 보여 주지 않는다.
fn describe_difference(kind: Kind, current: &[u8], wanted: &[u8], macro_layout: CustomLayout) -> String {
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
            let slots: Vec<String> = numbers(macro_layout.size).into_iter().filter(|slot| {
                slot.parse::<usize>().is_ok_and(|number| number <= macro_layout.count)
            }).collect();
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
    let mut file = load_from_file(path, kind, layout)?;
    let macro_layout = CustomLayout::for_firmware(keyboard.read_info()?.version);
    if kind == Kind::Macro {
        file.data = macro_file_for(&file, macro_layout)?;
    }
    let job = FlashJob::prepare(&entry, &keyboard, layout, region, &file.data)?;
    drop(keyboard);
    println!("{}", describe_difference(kind, &job.current, &job.wanted, macro_layout));
    println!("바뀌는 페이지: {}/{}", job.plan.changed.len(), job.plan.pages.len());

    if job.is_unchanged() && !options.all_pages {
        println!("키보드의 {} 이(가) 이미 파일과 같습니다. 쓰지 않았습니다.", kind.name());
        return Ok(());
    }
    if !options.yes {
        println!("아직 쓰지 않았습니다. 올리면 키보드가 잠시 꺼졌다가 부트로더로 켜지고, 다 쓴 뒤 다시 켜집니다.");
        println!("올리려면 --yes 를 붙여 다시 실행하세요.");
        return Ok(());
    }

    bm_ops::run_flash(&job, options.all_pages, &mut |step| match step {
        Step::WaitingForBootloader => println!("부트로더를 기다립니다..."),
        Step::BootloaderAppeared { after } => {
            println!("부트로더가 {:.1}초 만에 나타났습니다.", after.as_secs_f32())
        }
        Step::Writing { pages } => println!("플래시에 씁니다. {pages}페이지"),
        Step::PageWritten { .. } => {}
        Step::WaitingForKeyboard => println!("키보드가 다시 켜지기를 기다립니다..."),
        Step::KeyboardReturned { after } => {
            println!("키보드가 {:.1}초 만에 돌아왔습니다.", after.as_secs_f32())
        }
        Step::LeaveRequestFailed { reason } => println!(
            "참고: 펌웨어로 돌아가라는 요청은 실패로 돌아왔습니다 ({reason}). 키보드가 먼저 재시작하면 생기는 일입니다."
        ),
    })?;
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

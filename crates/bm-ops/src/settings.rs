//! 이 PC 에 남기는 프로그램 설정. 키보드마다 붙인 이름(닉네임)과 화면 프로그램의 언어를 담는다.
//!
//! 파일은 `%APPDATA%\Bootmapper\settings.json` 이다. 환경 변수 `BM_SETTINGS` 에 경로를 주면
//! 그 파일을 쓴다(시험과 개발용).
//!
//! ```json
//! {
//!   "version": 1,
//!   "keyboards": {
//!     "id:1A2B3C4D5E6F7788": "괴수가면 B.pad",
//!     "firmware:ps2avrGB split": "버밀리온 VE.A"
//!   }
//! }
//! ```
//!
//! # 키보드를 알아보는 기준
//!
//! - 펌웨어 2.0.0 부터는 키보드가 USB 시리얼 번호로 고유 ID 를 알려 준다. 이 ID 로 이름을
//!   저장하므로 같은 기종이 여러 대여도 따로 이름을 붙일 수 있다. (`id:<ID>`)
//! - 그 전 펌웨어는 고유 ID 가 없다. 펌웨어 종류로 저장하므로 종류가 같은 키보드는 같은 이름으로
//!   보인다. (`firmware:<펌웨어 종류>`)
//!
//! 고유 ID 가 있는 키보드는 펌웨어 종류로 저장한 이름을 쓰지 않는다. 같은 종류의 다른 키보드에
//! 붙인 이름일 수 있기 때문이다.
//!
//! 파일에 이 프로그램이 모르는 항목이 있어도 지우지 않고 그대로 둔다.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bm_core::FirmwareKind;
use serde_json::{Map, Value};

/// 설정 파일 경로를 바꾸는 환경 변수.
pub const SETTINGS_ENV: &str = "BM_SETTINGS";
/// 이름의 최대 글자 수. 화면의 키보드 목록에 들어가는 길이로 정했다.
pub const NAME_MAX_CHARS: usize = 40;

const FILE_VERSION: u64 = 1;
const KEYBOARDS: &str = "keyboards";
const LANGUAGE: &str = "language";

/// 키보드 한 대를 설정 파일에서 찾는 열쇠.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyboardKey {
    /// 펌웨어 2.0.0 이상: 키보드 고유 ID(USB 시리얼 번호).
    Id(String),
    /// 고유 ID 가 없는 예전 펌웨어: 펌웨어 종류.
    Firmware(String),
}

impl KeyboardKey {
    /// USB 시리얼 번호와 펌웨어 종류로 열쇠를 정한다. 시리얼 번호가 비어 있으면 펌웨어 종류를 쓴다.
    pub fn new(serial: &str, firmware: FirmwareKind) -> Self {
        let serial = serial.trim();
        if serial.is_empty() {
            KeyboardKey::Firmware(firmware.to_string())
        } else {
            KeyboardKey::Id(serial.to_ascii_uppercase())
        }
    }

    fn as_text(&self) -> String {
        match self {
            KeyboardKey::Id(id) => format!("id:{id}"),
            KeyboardKey::Firmware(kind) => format!("firmware:{kind}"),
        }
    }
}

/// 설정을 읽거나 쓰다 생긴 문제.
#[derive(Debug)]
pub enum SettingsError {
    /// 설정 파일을 둘 곳을 정하지 못했다(`APPDATA` 가 없는 경우 등).
    NoLocation,
    Io { path: PathBuf, error: io::Error },
    /// 파일이 JSON 이 아니거나 모양이 다르다.
    Invalid { path: PathBuf, reason: String },
    /// 이름이 너무 길거나 줄바꿈 같은 제어 문자가 들어 있다.
    BadName(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::NoLocation => write!(f, "설정 파일을 둘 폴더를 찾지 못했습니다"),
            SettingsError::Io { path, error } => write!(f, "{}: {error}", path.display()),
            SettingsError::Invalid { path, reason } => {
                write!(f, "{} 를 읽지 못했습니다: {reason}", path.display())
            }
            SettingsError::BadName(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for SettingsError {}

/// 프로그램 설정 한 벌.
#[derive(Debug, Clone)]
pub struct Settings {
    path: Option<PathBuf>,
    root: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { path: None, root: Map::new() }
    }
}

/// 기본 설정 파일 경로.
pub fn default_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(SETTINGS_ENV).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    if cfg!(windows) {
        let appdata = std::env::var_os("APPDATA").filter(|value| !value.is_empty())?;
        return Some(Path::new(&appdata).join("Bootmapper").join("settings.json"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))?;
    Some(base.join("bootmapper").join("settings.json"))
}

impl Settings {
    /// 기본 경로에서 읽는다. 파일이 없으면 빈 설정이다.
    pub fn load() -> Result<Self, SettingsError> {
        Self::load_from(&default_path().ok_or(SettingsError::NoLocation)?)
    }

    /// 주어진 경로에서 읽는다. 파일이 없으면 빈 설정이다.
    pub fn load_from(path: &Path) -> Result<Self, SettingsError> {
        let mut settings = match fs::read_to_string(path) {
            Ok(text) => Self::from_json(&text)
                .map_err(|reason| SettingsError::Invalid { path: path.to_path_buf(), reason })?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(error) => return Err(SettingsError::Io { path: path.to_path_buf(), error }),
        };
        settings.path = Some(path.to_path_buf());
        Ok(settings)
    }

    /// JSON 글에서 만든다. 경로는 정해지지 않는다.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| error.to_string())?;
        let Value::Object(root) = value else {
            return Err("맨 바깥이 객체({ })가 아닙니다".into());
        };
        if let Some(keyboards) = root.get(KEYBOARDS) {
            if !keyboards.is_object() {
                return Err(format!("\"{KEYBOARDS}\" 가 객체가 아닙니다"));
            }
        }
        Ok(Settings { path: None, root })
    }

    /// JSON 글로 만든다.
    pub fn to_json(&self) -> String {
        let mut root = self.root.clone();
        root.insert("version".into(), Value::from(FILE_VERSION));
        let mut text = serde_json::to_string_pretty(&Value::Object(root)).expect("JSON 값은 항상 글로 바뀐다");
        text.push('\n');
        text
    }

    /// 읽어 온 파일 경로. `from_json` 이나 `default()` 로 만들었으면 없다.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 파일에 쓴다. 폴더가 없으면 만든다.
    pub fn save(&self) -> Result<(), SettingsError> {
        let path = match &self.path {
            Some(path) => path.clone(),
            None => default_path().ok_or(SettingsError::NoLocation)?,
        };
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|error| SettingsError::Io { path: parent.to_path_buf(), error })?;
        }
        // 쓰는 도중에 멈춰도 원래 파일이 깨지지 않도록 옆 파일에 쓴 뒤 바꿔 넣는다.
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, self.to_json())
            .map_err(|error| SettingsError::Io { path: temporary.clone(), error })?;
        fs::rename(&temporary, &path).map_err(|error| SettingsError::Io { path: path.clone(), error })
    }

    /// 화면 프로그램의 언어(`"ko"`, `"en"`, `"ja"`). 고른 적이 없으면 없다.
    pub fn language(&self) -> Option<&str> {
        self.root.get(LANGUAGE)?.as_str().filter(|code| !code.is_empty())
    }

    /// 화면 프로그램의 언어를 정한다. 값이 맞는지는 부르는 쪽이 확인한다.
    pub fn set_language(&mut self, code: &str) {
        self.root.insert(LANGUAGE.into(), Value::from(code));
    }

    /// 키보드에 붙인 이름.
    pub fn name(&self, key: &KeyboardKey) -> Option<&str> {
        self.root.get(KEYBOARDS)?.get(key.as_text())?.as_str().filter(|name| !name.is_empty())
    }

    /// 이름을 붙이거나 바꾼다. 앞뒤 공백은 지우고, 빈 이름이면 이름을 지운다.
    pub fn set_name(&mut self, key: &KeyboardKey, name: &str) -> Result<(), SettingsError> {
        let name = name.trim();
        if name.chars().count() > NAME_MAX_CHARS {
            return Err(SettingsError::BadName(format!("이름은 {NAME_MAX_CHARS}글자까지 쓸 수 있습니다")));
        }
        if name.chars().any(char::is_control) {
            return Err(SettingsError::BadName("이름에 줄바꿈 같은 제어 문자를 쓸 수 없습니다".into()));
        }
        let keyboards = self
            .root
            .entry(KEYBOARDS)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .expect("from_json 이 객체인지 확인했다");
        if name.is_empty() {
            keyboards.remove(&key.as_text());
        } else {
            keyboards.insert(key.as_text(), Value::from(name));
        }
        Ok(())
    }
}

/// 목록과 화면 위쪽에 보이는 키보드 이름. 이름이 있으면 `이름 (펌웨어 버전)`, 없으면 `펌웨어 버전`.
pub fn display_label(name: Option<&str>, firmware_text: &str) -> String {
    match name {
        Some(name) => format!("{name} ({firmware_text})"),
        None => firmware_text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_serial_number_makes_an_id_key_and_none_makes_a_firmware_key() {
        assert_eq!(
            KeyboardKey::new("1a2b3c4d5e6f7788", FirmwareKind::Gb),
            KeyboardKey::Id("1A2B3C4D5E6F7788".into())
        );
        assert_eq!(KeyboardKey::new("", FirmwareKind::GbSplit), KeyboardKey::Firmware("ps2avrGB split".into()));
        assert_eq!(KeyboardKey::new("  ", FirmwareKind::Gb), KeyboardKey::Firmware("ps2avrGB".into()));
    }

    #[test]
    fn names_round_trip_through_json_and_keep_unknown_fields() {
        let mut settings = Settings::from_json(r#"{"language":"ja","future":{"a":1}}"#).unwrap();
        let pad = KeyboardKey::Id("1A2B3C4D5E6F7788".into());
        let split = KeyboardKey::Firmware("ps2avrGB split".into());
        settings.set_name(&pad, "  괴수가면 B.pad ").unwrap();
        settings.set_name(&split, "버밀리온 VE.A").unwrap();

        let again = Settings::from_json(&settings.to_json()).unwrap();
        assert_eq!(again.name(&pad), Some("괴수가면 B.pad"));
        assert_eq!(again.name(&split), Some("버밀리온 VE.A"));
        let text = again.to_json();
        assert!(text.contains("\"language\": \"ja\""), "{text}");
        assert!(text.contains("\"future\""), "{text}");
        assert!(text.contains("\"version\": 1"), "{text}");
    }

    #[test]
    fn an_id_key_does_not_borrow_the_firmware_name() {
        let mut settings = Settings::default();
        settings.set_name(&KeyboardKey::Firmware("ps2avrGB".into()), "옛 이름").unwrap();
        assert_eq!(settings.name(&KeyboardKey::new("00112233AABBCCDD", FirmwareKind::Gb)), None);
        assert_eq!(settings.name(&KeyboardKey::new("", FirmwareKind::Gb)), Some("옛 이름"));
    }

    #[test]
    fn an_empty_name_removes_it_and_bad_names_are_refused() {
        let mut settings = Settings::default();
        let key = KeyboardKey::Id("AA".into());
        settings.set_name(&key, "이름").unwrap();
        settings.set_name(&key, "   ").unwrap();
        assert_eq!(settings.name(&key), None);

        assert!(settings.set_name(&key, "줄\n바꿈").is_err());
        assert!(settings.set_name(&key, &"가".repeat(NAME_MAX_CHARS + 1)).is_err());
        assert!(settings.set_name(&key, &"가".repeat(NAME_MAX_CHARS)).is_ok());
    }

    #[test]
    fn broken_files_are_reported_not_replaced() {
        assert!(Settings::from_json("not json").is_err());
        assert!(Settings::from_json("[1, 2]").is_err());
        assert!(Settings::from_json(r#"{"keyboards": "x"}"#).is_err());
        assert!(Settings::from_json("\u{feff}{}").is_ok());
    }

    #[test]
    fn save_and_load_use_the_given_file() {
        let directory = std::env::temp_dir().join(format!("bm-settings-test-{}", std::process::id()));
        let path = directory.join("nested").join("settings.json");
        let mut settings = Settings::load_from(&path).unwrap();
        assert_eq!(settings.name(&KeyboardKey::Id("AA".into())), None);
        settings.set_name(&KeyboardKey::Id("AA".into()), "넘패드").unwrap();
        settings.save().unwrap();

        let loaded = Settings::load_from(&path).unwrap();
        assert_eq!(loaded.name(&KeyboardKey::Id("AA".into())), Some("넘패드"));
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn the_language_is_kept_next_to_the_names() {
        let mut settings = Settings::default();
        assert_eq!(settings.language(), None);
        settings.set_name(&KeyboardKey::Id("AA".into()), "넘패드").unwrap();
        settings.set_language("ja");
        let again = Settings::from_json(&settings.to_json()).unwrap();
        assert_eq!(again.language(), Some("ja"));
        assert_eq!(again.name(&KeyboardKey::Id("AA".into())), Some("넘패드"));
    }

    #[test]
    fn labels_put_the_name_first() {
        assert_eq!(display_label(Some("괴수가면 B.pad"), "ps2avrGB 2.0.0"), "괴수가면 B.pad (ps2avrGB 2.0.0)");
        assert_eq!(display_label(None, "ps2avrGB 2.0.0"), "ps2avrGB 2.0.0");
    }
}

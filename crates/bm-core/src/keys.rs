//! 키 번호 표.
//!
//! 펌웨어는 키를 USB 키코드가 아니라 자기만의 번호(0–255)로 다룬다. 키맵, 매크로, 듀얼 액션에
//! 저장되는 값이 모두 이 번호다. 번호의 뜻은 펌웨어 `keymap.h` 의 열거형이 정본이고,
//! 이름은 예전 클라이언트의 `keyindex.json` 에서 줄바꿈만 빈칸으로 바꿔 가져왔다.
//!
//! 예전 표에 없던 143–158(F13–F24, 키패드 `=`·`,` 등)은 `keymap.h` 를 보고 추가했다.

/// 왼쪽 Shift. 글자를 매크로로 바꿀 때 쓴다.
pub const LSHIFT: u8 = 104;
/// 펌웨어가 매크로에서 키로 다루는 번호의 상한(이 값은 빠진다). (`keymap.h` 의 `KEY_MAX`)
pub const KEY_MAX: u8 = 189;
/// 퀵 매크로 녹화를 시작하고 끝내는 키 "Qck Macro Start". 1.1.0 까지 이름은 "Qck Macro". (`keymap.h` 의 `KEY_QUICK_MACRO`)
pub const QUICK_MACRO_RECORD: u8 = 242;
/// 퀵 매크로를 녹화하는 동안 누를 때마다 0.5초 쉼을 더하는 키 "Qck Macro Delay".
/// 펌웨어 2.0.0 부터 있다. (`keymap.h` 의 `KEY_QUICK_DELAY`)
pub const QUICK_MACRO_DELAY: u8 = 240;

/// 번호가 속한 묶음. 펌웨어가 번호 범위로 동작을 가르는 것과 같은 기준이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// 0. 키가 없음.
    None,
    /// 4–101. USB 키보드 키코드와 순서가 같은 일반 키.
    Normal,
    /// 103–110. Ctrl, Shift, Alt, GUI.
    Modifier,
    /// 113–138. 전원·멀티미디어 키.
    Multimedia,
    /// 141–158. 한자, 한/영, F13–F24 처럼 키코드가 따로 정해진 키.
    Extended,
    /// 176. Shift 와 함께 누르면 `~`, 아니면 Esc.
    EscTilde,
    /// 189–200 은 커스텀 매크로 1–12번, 177–184 는 13–20번(펌웨어 2.1.0)을 재생하는 키. 값은 0부터 센 매크로 번호.
    CustomMacro(u8),
    /// 201–212 는 퀵 매크로 1–12번, 185–188 은 13–16번(펌웨어 2.1.0)을 재생하는 키. 값은 0부터 센 매크로 번호.
    QuickMacro(u8),
    /// 214–237. 듀얼 액션 1–24번 키. 값은 0부터 센 번호.
    DualAction(u8),
    /// 240–254. FN, LED 조절처럼 키보드 안에서만 쓰는 기능 키. 240 은 퀵 매크로 쉼 키(펌웨어 2.0.0).
    Function,
    /// 이름이 정해지지 않은 번호.
    Unassigned,
}

const NAMES: &[(u8, &str)] = &[
    (4, "A"), (5, "B"), (6, "C"), (7, "D"), (8, "E"), (9, "F"), (10, "G"), (11, "H"), (12, "I"),
    (13, "J"), (14, "K"), (15, "L"), (16, "M"), (17, "N"), (18, "O"), (19, "P"), (20, "Q"),
    (21, "R"), (22, "S"), (23, "T"), (24, "U"), (25, "V"), (26, "W"), (27, "X"), (28, "Y"),
    (29, "Z"),
    (30, "! 1"), (31, "@ 2"), (32, "# 3"), (33, "$ 4"), (34, "% 5"), (35, "^ 6"), (36, "& 7"),
    (37, "* 8"), (38, "( 9"), (39, ") 0"),
    (40, "Enter"), (41, "ESC"), (42, "BackSpc"), (43, "Tab"), (44, "Space"),
    (45, "_ -"), (46, "+ ="), (47, "{ ["), (48, "} ]"), (49, "| \\"), (50, "Europe1"),
    (51, ": ;"), (52, "\" '"), (53, "~ `"), (54, "< ,"), (55, "> ."), (56, "? /"),
    (57, "CapsLock"),
    (58, "F1"), (59, "F2"), (60, "F3"), (61, "F4"), (62, "F5"), (63, "F6"), (64, "F7"),
    (65, "F8"), (66, "F9"), (67, "F10"), (68, "F11"), (69, "F12"),
    (70, "PrtSc"), (71, "Scr Lock"), (72, "Pause"), (73, "Insert"), (74, "Home"), (75, "PgUp"),
    (76, "Del"), (77, "End"), (78, "PgDn"), (79, "Right"), (80, "Left"), (81, "Down"), (82, "Up"),
    (83, "Num Lock"), (84, "Pad /"), (85, "Pad *"), (86, "Pad -"), (87, "Pad +"),
    (88, "Pad Enter"), (89, "Pad 1"), (90, "Pad 2"), (91, "Pad 3"), (92, "Pad 4"), (93, "Pad 5"),
    (94, "Pad 6"), (95, "Pad 7"), (96, "Pad 8"), (97, "Pad 9"), (98, "Pad 0"), (99, "Pad ."),
    (100, "Europe2"), (101, "Apps"),
    (103, "LCtrl"), (104, "LShift"), (105, "LAlt"), (106, "LGui"),
    (107, "RCtrl"), (108, "RShift"), (109, "RAlt"), (110, "RGui"),
    (113, "power"), (114, "sleep"), (115, "wake"), (116, "Email"), (117, "WWW Search"),
    (118, "WWW Home"), (119, "WWW Back"), (120, "WWW Forw"), (121, "WWW Stop"),
    (122, "WWW refresh"), (123, "WWW fav"), (124, "Next trk"), (125, "Prev trk"), (126, "Stop"),
    (127, "play"), (128, "Mute"), (129, "Vol up"), (130, "vol dn"), (131, "media"),
    (132, "calc"), (133, "my com"), (134, "scr save"), (135, "rec"), (136, "rewind"),
    (137, "minimize"), (138, "eject"),
    (141, "Hanja"), (142, "Han/Eng"),
    // 여기부터 158 까지는 예전 표에 없던 키다. (버그 목록 C-16)
    (143, "KBD Power"), (144, "Pad ="),
    (145, "F13"), (146, "F14"), (147, "F15"), (148, "F16"), (149, "F17"), (150, "F18"),
    (151, "F19"), (152, "F20"), (153, "F21"), (154, "F22"), (155, "F23"), (156, "F24"),
    (157, "Pad ,"), (158, "Pad = (AS/400)"),
    (176, "~ ESC"),
    (177, "CST Mac13"), (178, "CST Mac14"), (179, "CST Mac15"), (180, "CST Mac16"),
    (181, "CST Mac17"), (182, "CST Mac18"), (183, "CST Mac19"), (184, "CST Mac20"),
    (185, "Qck Macro13"), (186, "Qck Macro14"), (187, "Qck Macro15"), (188, "Qck Macro16"),
    (189, "CST Mac1"), (190, "CST Mac2"), (191, "CST Mac3"), (192, "CST Mac4"),
    (193, "CST Mac5"), (194, "CST Mac6"), (195, "CST Mac7"), (196, "CST Mac8"),
    (197, "CST Mac9"), (198, "CST Mac10"), (199, "CST Mac11"), (200, "CST Mac12"),
    (201, "Qck Macro1"), (202, "Qck Macro2"), (203, "Qck Macro3"), (204, "Qck Macro4"),
    (205, "Qck Macro5"), (206, "Qck Macro6"), (207, "Qck Macro7"), (208, "Qck Macro8"),
    (209, "Qck Macro9"), (210, "Qck Macro10"), (211, "Qck Macro11"), (212, "Qck Macro12"),
    (214, "Dual Act1"), (215, "Dual Act2"), (216, "Dual Act3"), (217, "Dual Act4"),
    (218, "Dual Act5"), (219, "Dual Act6"), (220, "Dual Act7"), (221, "Dual Act8"),
    (222, "Dual Act9"), (223, "Dual Act10"), (224, "Dual Act11"), (225, "Dual Act12"),
    (226, "Dual Act13"), (227, "Dual Act14"), (228, "Dual Act15"), (229, "Dual Act16"),
    (230, "Dual Act17"), (231, "Dual Act18"), (232, "Dual Act19"), (233, "Dual Act20"),
    (234, "Dual Act21"), (235, "Dual Act22"), (236, "Dual Act23"), (237, "Dual Act24"),
    (240, "Qck Macro Delay"), (241, "RGB mode"), (242, "Qck Macro Start"), (243, "LOCK WIN"), (244, "LOCK KEY"),
    (245, "LED on/off"), (246, "FN3"), (247, "toggle FN3"), (248, "FN2"), (249, "LED BR DN"),
    (250, "LED BR UP"), (251, "Nor"), (252, "toggle FN2"), (253, "LED mode"), (254, "FN"),
];

const fn build_table() -> [&'static str; 256] {
    let mut table = [""; 256];
    let mut i = 0;
    while i < NAMES.len() {
        table[NAMES[i].0 as usize] = NAMES[i].1;
        i += 1;
    }
    table
}

static TABLE: [&str; 256] = build_table();

/// 번호의 이름. 이름이 정해지지 않은 번호면 `None`.
pub fn name(index: u8) -> Option<&'static str> {
    let name = TABLE[index as usize];
    (!name.is_empty()).then_some(name)
}

/// 화면에 보여 줄 이름. 0 은 빈 글, 이름이 없는 번호는 `#143` 처럼 번호로 적는다.
///
/// 모르는 번호도 지우지 않고 그대로 보여 주기 위해서다. (버그 목록 C-21)
pub fn label(index: u8) -> String {
    match (index, name(index)) {
        (0, _) => String::new(),
        (_, Some(name)) => name.to_string(),
        (_, None) => format!("#{index}"),
    }
}

/// 이름으로 번호를 찾는다. 대소문자는 가리지 않는다. `#143` 형태도 받는다.
pub fn find(name: &str) -> Option<u8> {
    // "# 3" 은 3번 키의 이름이므로, 숫자로 읽히지 않으면 이름으로 찾는다.
    if let Some(index) = name.strip_prefix('#').and_then(|number| number.parse().ok()) {
        return Some(index);
    }
    NAMES
        .iter()
        .find(|(_, known)| known.eq_ignore_ascii_case(name))
        .map(|&(index, _)| index)
        .or_else(|| legacy_name(name))
}

/// 1.1.0 까지 쓰던 이름. 퀵 매크로 키는 "Macro1"–"Macro12", 녹화 키는 "Qck Macro" 였다.
/// 예전에 적어 둔 이름도 그대로 찾을 수 있게 한다.
fn legacy_name(name: &str) -> Option<u8> {
    if name.eq_ignore_ascii_case("Qck Macro") {
        return Some(QUICK_MACRO_RECORD);
    }
    let (head, number) = name.split_at_checked(5)?;
    if !head.eq_ignore_ascii_case("Macro") {
        return None;
    }
    let number: u8 = number.parse().ok()?;
    (1..=12).contains(&number).then(|| 200 + number)
}

/// 이름이 있는 번호를 번호 순으로 돌려준다.
pub fn all() -> impl Iterator<Item = (u8, &'static str)> {
    (0..=255u8).filter_map(|index| name(index).map(|name| (index, name)))
}

/// 번호가 속한 묶음.
pub fn kind(index: u8) -> KeyKind {
    match index {
        0 => KeyKind::None,
        4..=101 => KeyKind::Normal,
        103..=110 => KeyKind::Modifier,
        113..=138 => KeyKind::Multimedia,
        141..=158 => KeyKind::Extended,
        176 => KeyKind::EscTilde,
        177..=184 => KeyKind::CustomMacro(12 + (index - 177)),
        185..=188 => KeyKind::QuickMacro(12 + (index - 185)),
        189..=200 => KeyKind::CustomMacro(index - 189),
        201..=212 => KeyKind::QuickMacro(index - 201),
        214..=237 => KeyKind::DualAction(index - 214),
        240..=254 => KeyKind::Function,
        _ => KeyKind::Unassigned,
    }
}

/// Ctrl, Shift, Alt, GUI 인지.
pub fn is_modifier(index: u8) -> bool {
    kind(index) == KeyKind::Modifier
}

/// 매크로에 넣을 수 있는 번호인지.
///
/// 펌웨어는 `KEY_MAX`(189) 이상의 번호를 매크로 재생 중에 처리하지 않는다. 0 과 255 는 끝 표시다.
pub fn is_macro_key(index: u8) -> bool {
    matches!(
        kind(index),
        KeyKind::Normal | KeyKind::Modifier | KeyKind::Multimedia | KeyKind::Extended
    )
}

/// 글자를 입력하는 키와, Shift 를 함께 눌러야 하는지를 돌려준다. 미국식 자판 기준이다.
///
/// 예전 클라이언트는 이 표에서 역슬래시가 빠져 `\` 를 넣을 수 없었다. (버그 목록 C-14)
pub fn for_char(character: char) -> Option<(u8, bool)> {
    const PLAIN: &str = "1234567890\n\u{1b}\u{8}\t -=[]\\\u{0};'`,./";
    const SHIFTED: &str = "!@#$%^&*()\u{0}\u{0}\u{0}\u{0}\u{0}_+{}|\u{0}:\"~<>?";
    const FIRST: u8 = 30; // 숫자 1 의 번호. 위 두 줄은 30번부터 56번까지 번호 순이다.

    match character {
        'a'..='z' => Some((4 + (character as u8 - b'a'), false)),
        'A'..='Z' => Some((4 + (character as u8 - b'A'), true)),
        '\u{0}' | '\u{1b}' | '\u{8}' => None,
        _ => {
            if let Some(position) = PLAIN.chars().position(|known| known == character) {
                Some((FIRST + position as u8, false))
            } else {
                SHIFTED
                    .chars()
                    .position(|known| known == character)
                    .map(|position| (FIRST + position as u8, true))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cover_what_the_firmware_defines() {
        assert_eq!(name(4), Some("A"));
        assert_eq!(name(41), Some("ESC"));
        assert_eq!(name(104), Some("LShift"));
        assert_eq!(name(254), Some("FN"));
        // 펌웨어 열거형의 묶음 표시 값은 키가 아니다.
        for marker in [102, 111, 112, 139, 140, 159, 213, 238] {
            assert_eq!(name(marker), None, "{marker}");
        }
    }

    #[test]
    fn keys_missing_from_the_old_table_have_names() {
        // 버그 목록 C-16: 143–158 을 지정할 수 없었다.
        for index in 143..=158u8 {
            assert!(name(index).is_some(), "{index}");
            assert_eq!(kind(index), KeyKind::Extended);
        }
        assert_eq!(name(145), Some("F13"));
        assert_eq!(name(156), Some("F24"));
    }

    #[test]
    fn old_quick_macro_names_still_resolve() {
        assert_eq!(find("Qck Macro1"), Some(201));
        assert_eq!(find("Macro1"), Some(201));
        assert_eq!(find("macro12"), Some(212));
        assert_eq!(find("Macro13"), None);
        assert_eq!(find("Qck Macro"), Some(QUICK_MACRO_RECORD));
        assert_eq!(find("Qck Macro Start"), Some(QUICK_MACRO_RECORD));
        assert_eq!(label(QUICK_MACRO_RECORD), "Qck Macro Start");
    }

    #[test]
    fn names_are_unique_so_lookup_by_name_is_safe() {
        let mut seen = std::collections::HashSet::new();
        for (index, name) in all() {
            assert!(seen.insert(name.to_ascii_lowercase()), "{index} {name}");
            assert_eq!(find(name), Some(index));
        }
    }

    #[test]
    fn unknown_numbers_keep_their_value_in_the_label() {
        assert_eq!(label(0), "");
        assert_eq!(label(160), "#160");
        assert_eq!(find("#160"), Some(160));
        assert_eq!(find("lshift"), Some(104));
        assert_eq!(find("no such key"), None);
    }

    #[test]
    fn kinds_follow_the_firmware_ranges() {
        assert_eq!(kind(189), KeyKind::CustomMacro(0));
        assert_eq!(kind(200), KeyKind::CustomMacro(11));
        assert_eq!(kind(201), KeyKind::QuickMacro(0));
        assert_eq!(kind(212), KeyKind::QuickMacro(11));
        assert_eq!(kind(214), KeyKind::DualAction(0));
        assert_eq!(kind(237), KeyKind::DualAction(23));
        assert_eq!(kind(176), KeyKind::EscTilde);
        assert_eq!(kind(240), KeyKind::Function);
        assert_eq!(name(240), Some("Qck Macro Delay"));
        assert!(!is_macro_key(240));
        assert!(is_modifier(103) && is_modifier(110) && !is_modifier(102) && !is_modifier(111));
        assert!(is_macro_key(4) && is_macro_key(142) && !is_macro_key(189) && !is_macro_key(0));
    }

    #[test]
    fn characters_map_to_us_layout_keys() {
        assert_eq!(for_char('a'), Some((4, false)));
        assert_eq!(for_char('Z'), Some((29, true)));
        assert_eq!(for_char('1'), Some((30, false)));
        assert_eq!(for_char('0'), Some((39, false)));
        assert_eq!(for_char('!'), Some((30, true)));
        assert_eq!(for_char(')'), Some((39, true)));
        assert_eq!(for_char('\n'), Some((40, false)));
        assert_eq!(for_char('\t'), Some((43, false)));
        assert_eq!(for_char(' '), Some((44, false)));
        assert_eq!(for_char('-'), Some((45, false)));
        assert_eq!(for_char('_'), Some((45, true)));
        assert_eq!(for_char('='), Some((46, false)));
        assert_eq!(for_char('+'), Some((46, true)));
        assert_eq!(for_char('['), Some((47, false)));
        assert_eq!(for_char('}'), Some((48, true)));
        assert_eq!(for_char(';'), Some((51, false)));
        assert_eq!(for_char('"'), Some((52, true)));
        assert_eq!(for_char('`'), Some((53, false)));
        assert_eq!(for_char('~'), Some((53, true)));
        assert_eq!(for_char(','), Some((54, false)));
        assert_eq!(for_char('>'), Some((55, true)));
        assert_eq!(for_char('/'), Some((56, false)));
        assert_eq!(for_char('?'), Some((56, true)));
        assert_eq!(for_char('한'), None);
        assert_eq!(for_char('\u{0}'), None);
    }

    #[test]
    fn backslash_and_pipe_can_be_typed() {
        // 버그 목록 C-14
        assert_eq!(for_char('\\'), Some((49, false)));
        assert_eq!(for_char('|'), Some((49, true)));
    }

    #[test]
    fn every_typed_character_lands_on_a_macro_key() {
        for code in 0x20u8..0x7F {
            let (index, _) = for_char(code as char).unwrap_or_else(|| panic!("{code}"));
            assert!(is_macro_key(index), "{code}");
        }
    }
}

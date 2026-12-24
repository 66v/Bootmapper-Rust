//! 매크로 탭. 커스텀 매크로와 퀵 매크로가 같은 화면을 쓴다.
//!
//! 왼쪽에 12칸의 목록, 가운데에 고른 칸의 내용, 오른쪽에 넣을 키의 목록이 있다.
//!
//! 매크로에는 비밀번호처럼 남에게 보이면 안 되는 입력이 들어 있을 수 있다. 그래서 목록에는
//! 단계 수와 바이트 수만 보이고, 내용은 칸을 골랐을 때 그 칸만 보인다.
//!
//! 고치지 않은 칸의 바이트는 건드리지 않는다. 칸을 고르기만 해서는 바이트가 바뀌지 않고,
//! 내용을 고쳤을 때만 그 칸을 새로 만든다. 새로 만든 칸은 펌웨어가 읽는 형식에 맞는지
//! 먼저 보고(칸 크기를 넘지 않는지, 눌린 채 끝나는 키가 없는지), 맞지 않으면 바이트에
//! 반영하지 않고 이유를 보여 준다.
//!
//! 퀵 매크로는 펌웨어 2.0.0 부터 새 형식(쉼, 칸 이어 쓰기)으로도 저장된다. 펌웨어가 2.0.0 이상이면
//! 새 형식 칸도 고칠 수 있고, 오른쪽의 "퀵 매크로 동작"으로 쉼, "앞 칸에서 이어서 시작",
//! "다음 칸을 이어서 재생"을 넣는다. 고친 칸은 새 형식으로 저장한다. 다만 새 형식은 조합 키만
//! 누름과 뗌을 나눌 수 있으므로, 다른 키를 누름·뗌으로 나눈 칸은 (쉼과 이어 쓰기가 없을 때만)
//! 예전 형식으로 저장한다. 펌웨어가 2.0.0 보다 낮으면 새 형식 칸은 보기만 한다.
//!
//! 커스텀 매크로는 펌웨어 2.0.0 부터 칸 이어 쓰기("앞 칸에서 이어서 시작", "다음 칸을 이어서 재생")를
//! 넣을 수 있다(`macros::Chain`). 쉼은 원래 줄마다 0.1초 단위로 넣으므로 따로 없다.
//!
//! 조합 키(Ctrl·Shift·Alt·GUI)는 거의 언제나 누른 채 다른 키를 친다. 그래서 눌렀다 떼는 조합 키 줄의
//! 동작 칸을 누르면 누름 줄과 뗌 줄 두 줄로 나눈다.

use bm_core::custom_layout::{self, CustomLayout};
use bm_core::quick_layout::{self, QuickLayout};
use bm_core::keys::{self, KeyKind};
use bm_core::layout::{
    BoardLayout, QUICK_MACRO_COUNT,
};
use bm_core::macros::{self, Action, MacroKind, DELAY_MAX};
use bm_core::quick::{self, Item, SlotFormat};
use bm_core::savefile::{self, Region};
use eframe::egui;

use crate::buffer::Edited;
use crate::common::{self, flash_warning, Notes};
use crate::i18n::{pick, tr};
use crate::holds::{self, Edge};
use crate::picker;
use crate::worker::{Job, Loaded};

/// 왼쪽 칸 목록의 너비.
const SLOT_LIST_WIDTH: f32 = 250.0;
/// 오른쪽 키 목록의 너비.
const PICKER_WIDTH: f32 = 330.0;

/// 줄의 동작 칸 너비. 눌렀다 뗌은 글자가 없어도 이 너비만큼 누를 자리가 있다.
const ACTION_CELL_WIDTH: f32 = 44.0;

pub struct MacroTab {
    kind: MacroKind,
    /// 커스텀 매크로는 기판 정보가 있어야 파일을 읽고 쓸 수 있다.
    layout: Option<BoardLayout>,
    /// 12칸을 이어 붙인 바이트.
    buffer: Edited,
    /// 고른 칸(0부터).
    selected: Option<usize>,
    /// 고른 칸의 내용.
    rows: Vec<Row>,
    /// 고른 칸이 앞 칸에서 이어지는 칸인가(머리표 `HEAD_CONTINUE`). 퀵 매크로 새 형식만.
    resume: bool,
    /// 고른 칸이 끝나면 다음 칸을 이어서 재생하는가(끝의 `NEXT`). 퀵 매크로 새 형식만.
    continues: bool,
    /// 키보드의 펌웨어가 새 기능을 아는가. 퀵 매크로는 새 형식(2.0.0 이상), 커스텀 매크로는 칸 이어 쓰기
    /// (2.0.0 이상)다. 그래야 그 기능이 든 칸을 고치고 올린다.
    new_format: bool,
    /// `rows` 를 바이트로 바꾸지 못한 이유. 있는 동안에는 `rows` 가 바이트에 반영되지 않은 상태다.
    row_error: Option<String>,
    /// 고른 줄들(작은 번호부터, 겹치지 않게). 새 동작은 마지막으로 고른 줄 바로 뒤에 들어가고,
    /// 위로·아래로·행 삭제는 고른 줄을 한꺼번에 다룬다.
    selection: Vec<usize>,
    /// Shift 로 범위를 고를 때의 시작 줄. 마지막으로 그냥 누르거나 Ctrl 로 누른 줄이다.
    anchor: Option<usize>,
    /// 지난 화면에서 줄마다 차지한 자리(표의 왼쪽 끝부터 오른쪽 끝까지). 칸 사이 빈 곳을 눌러도
    /// 그 줄을 고르도록, 다음 화면에서 이 자리를 칸들보다 먼저(아래에) 눌림 영역으로 둔다.
    row_rects: Vec<egui::Rect>,
    text: String,
    filter: String,
    confirming: bool,
    /// 커스텀 매크로의 칸 배치. 펌웨어 2.1.0 부터 20칸 × 100바이트다(`custom_layout`). 퀵 매크로는 쓰지 않는다.
    custom_layout: CustomLayout,
    /// 퀵 매크로의 칸 배치. 펌웨어 2.1.0 부터 16칸 × 56바이트다(`quick_layout`). 커스텀 매크로는 쓰지 않는다.
    quick_layout: QuickLayout,
    /// 예전 배치의 매크로를 새 배치로 바꿨을 때 자리가 바뀐 매크로 키 (예전 키, 새 키).
    /// 화면(App)이 꺼내서 키맵에도 적용한다(`take_key_moves`).
    key_moves: Option<Vec<(u8, u8)>>,
}

fn action_key(action: &Action) -> u8 {
    match *action {
        Action::Tap { key, .. } | Action::Press { key, .. } | Action::Release { key, .. } => key,
    }
}

fn action_delay(action: &mut Action) -> &mut u8 {
    match action {
        Action::Tap { delay, .. } | Action::Press { delay, .. } | Action::Release { delay, .. } => delay,
    }
}

/// 줄에 적을 동작의 종류. 눌렀다 떼는 보통의 경우는 적지 않는다. 적을 것이 줄어 눈에 잘 들어온다.
fn action_kind(action: &Action) -> &'static str {
    match action {
        Action::Tap { .. } => "",
        Action::Press { .. } => press_text(),
        Action::Release { .. } => release_text(),
    }
}

/// 편집 화면의 한 줄. 쉼은 퀵 매크로의 새 형식에만 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Key(Action),
    /// 0.5초 단위의 쉼.
    Wait(u16),
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Row::Key(action) => write!(f, "{action}"),
            Row::Wait(count) => write!(f, "wait {count}"),
        }
    }
}

fn rows_from_items(items: &[Item]) -> Vec<Row> {
    items
        .iter()
        .map(|item| match *item {
            Item::Tap(key) => Row::Key(Action::Tap { key, delay: 0 }),
            Item::Press(key) => Row::Key(Action::Press { key, delay: 0 }),
            Item::Release(key) => Row::Key(Action::Release { key, delay: 0 }),
            Item::Wait(count) => Row::Wait(count),
        })
        .collect()
}

fn items_from_rows(rows: &[Row]) -> Vec<Item> {
    rows.iter()
        .map(|row| match *row {
            Row::Key(Action::Tap { key, .. }) => Item::Tap(key),
            Row::Key(Action::Press { key, .. }) => Item::Press(key),
            Row::Key(Action::Release { key, .. }) => Item::Release(key),
            Row::Wait(count) => Item::Wait(count),
        })
        .collect()
}

fn is_modifier(key: u8) -> bool {
    key < keys::KEY_MAX && keys::kind(key) == KeyKind::Modifier
}

/// 쉼 `count` 단위(0.5초씩)를 "1.5초" 처럼 쓴다.
fn wait_text(count: u16) -> String {
    let tenths = u32::from(count) * 5;
    let (seconds, tenth) = (tenths / 10, tenths % 10);
    tr!("{seconds}.{tenth}초", "{seconds}.{tenth} s", "{seconds}.{tenth} 秒")
}

fn resume_tag() -> &'static str {
    pick("앞에서 이어짐", "resume", "前から続く")
}

fn continue_tag() -> &'static str {
    pick("다음으로 계속", "continue", "次へ続く")
}

fn press_text() -> &'static str {
    pick("누름", "Press", "押す")
}

fn release_text() -> &'static str {
    pick("뗌", "Release", "離す")
}

/// 동작 칸을 눌렀을 때 바뀌는 다음 동작. 눌렀다 뗌 → 누름 → 뗌 → 눌렀다 뗌. 키와 쉬는 시간은 그대로다.
/// 조합 키 `key` 의 누름 줄(`from_press` 가 참) 또는 뗌 줄 `row` 의 짝을 찾는다.
/// 같은 키가 그 사이에 다시 눌렸다 떼였으면 그 쌍은 건너뛴다.
fn find_partner(rows: &[Row], row: usize, key: u8, from_press: bool) -> Option<usize> {
    let mut depth = 0usize;
    let mut check = |index: usize| -> bool {
        let (same, opposite) = match rows[index] {
            Row::Key(Action::Press { key: other, .. }) if other == key => (from_press, !from_press),
            Row::Key(Action::Release { key: other, .. }) if other == key => (!from_press, from_press),
            _ => (false, false),
        };
        if same {
            depth += 1;
        } else if opposite {
            if depth == 0 {
                return true;
            }
            depth -= 1;
        }
        false
    };
    if from_press {
        (row + 1..rows.len()).find(|&index| check(index))
    } else {
        (0..row).rev().find(|&index| check(index))
    }
}

fn next_action(action: Action) -> Action {
    match action {
        Action::Tap { key, delay } => Action::Press { key, delay },
        Action::Press { key, delay } => Action::Release { key, delay },
        Action::Release { key, delay } => Action::Tap { key, delay },
    }
}

/// 칸에 줄이 얼마나 들어가는지 (`MacroTab::row_budget`).
struct RowBudget {
    rows: usize,
    /// 남은 자리를 눌렀다 떼는 일반 키로 채웠을 때의 줄 수.
    max_rows: usize,
    used: usize,
    size: usize,
    /// 눌렀다 떼는 일반 키 한 줄의 바이트.
    tap: usize,
}

impl RowBudget {
    /// "5/25줄" 처럼 짧게.
    fn short(&self) -> String {
        let (rows, max) = (self.rows, self.max_rows);
        tr!("{rows:>2}/{max:<2}줄", "{rows:>2}/{max:<2} rows", "{rows:>2}/{max:<2} 行")
    }

    /// 마우스를 올렸을 때 보여 줄 자세한 설명.
    fn detail(&self, kind: MacroKind) -> String {
        let (rows, max, used, size, tap) = (self.rows, self.max_rows, self.used, self.size, self.tap);
        let more = max - rows;
        let head = tr!(
            "지금 {rows}줄, 눌렀다 떼는 키를 {more}줄 더 넣을 수 있습니다(최대 {max}줄). 바이트로는 {used}/{size}.",
            "{rows} rows now; {more} more press-and-release rows fit (up to {max}). In bytes: {used}/{size}.",
            "現在 {rows} 行、押して離すキーをあと {more} 行入れられます(最大 {max} 行)。バイトでは {used}/{size}。"
        );
        let rule = match (kind, tap) {
            (MacroKind::Custom, _) => tr!(
                "커스텀 매크로: 눌렀다 떼는 줄 4바이트, 누름·뗌 줄 2바이트. 쉬는 시간은 줄에 함께 들어가 따로 차지하지 않습니다.",
                "Custom macro: a press-and-release row takes 4 bytes, a press or release row 2. Delays are stored in the row and take no extra space.",
                "カスタムマクロ: 押して離す行 4 バイト、押す・離す行 2 バイト。待ち時間は行に含まれ、別に場所を取りません。"
            ),
            (MacroKind::Quick, 1) => tr!(
                "퀵 매크로: 눌렀다 떼는 일반 키 1바이트, 조합 키의 누름·뗌 각 1바이트, 쉼 1바이트(21.5초까지), 머리표 1바이트.",
                "Quick macro: a normal press-and-release key takes 1 byte, a modifier press or release 1 each, a wait 1 (up to 21.5 s), plus a 1-byte header.",
                "クイックマクロ: 押して離す通常キー 1 バイト、修飾キーの押す・離す 各 1 バイト、待ち 1 バイト(21.5 秒まで)、先頭 1 バイト。"
            ),
            (MacroKind::Quick, _) => tr!(
                "퀵 매크로(예전 형식): 눌렀다 떼는 줄 2바이트, 누름·뗌 줄 1바이트.",
                "Quick macro (old format): a press-and-release row takes 2 bytes, a press or release row 1.",
                "クイックマクロ(旧形式): 押して離す行 2 バイト、押す・離す行 1 バイト。"
            ),
        };
        format!("{head}\n{rule}")
    }
}

/// 예전 배치를 새 배치로 바꾼 결과를 알리는 글.
fn conversion_note(kind: MacroKind, converted: &custom_layout::Converted) -> String {
    let prefix = match kind {
        MacroKind::Custom => "CST Mac",
        MacroKind::Quick => "Qck Macro",
    };
    let long: Vec<String> = converted
        .slots_used
        .iter()
        .filter(|&&(_, _, used)| used > 1)
        .map(|&(old, _, used)| format!("{prefix}{} ({used})", old + 1))
        .collect();
    let moved: Vec<String> = converted
        .moved
        .iter()
        .map(|&(from, to)| {
            if to == 0 {
                format!("{} → -", keys::label(from))
            } else {
                format!("{} → {}", keys::label(from), keys::label(to))
            }
        })
        .collect();
    let mut text = match kind {
        MacroKind::Custom => tr!(
            "커스텀 매크로를 20칸 배치로 바꿨습니다. 키보드에는 아직 쓰지 않았습니다.",
            "Converted the custom macros to the 20-slot layout. Nothing has been written to the keyboard yet.",
            "カスタムマクロを 20 スロット配置に変換しました。キーボードにはまだ書き込んでいません。"
        ),
        MacroKind::Quick => tr!(
            "퀵 매크로를 16칸 배치로 바꿨습니다. 키보드에는 아직 쓰지 않았습니다.",
            "Converted the quick macros to the 16-slot layout. Nothing has been written to the keyboard yet.",
            "クイックマクロを 16 スロット配置に変換しました。キーボードにはまだ書き込んでいません。"
        ),
    };
    if !long.is_empty() {
        let list = long.join(", ");
        text.push_str(&tr!(" 여러 칸을 쓰는 매크로: {list}.", " Macros using several slots: {list}.", " 複数スロットを使うマクロ: {list}。"));
    }
    if !moved.is_empty() {
        let list = moved.join(", ");
        text.push_str(&tr!(
            " 키맵의 매크로 키도 바꿉니다: {list}. \"모두 올리기\"로 함께 올리세요.",
            " Macro keys in the keymap change too: {list}. Upload both with \"Upload all\".",
            " キーマップのマクロキーも変えます: {list}。「すべて書き込む」で一緒に書き込んでください。"
        ));
    }
    text
}

impl MacroTab {
    pub fn new(kind: MacroKind) -> Self {
        MacroTab {
            kind,
            layout: None,
            buffer: Edited::default(),
            selected: None,
            rows: Vec::new(),
            resume: false,
            continues: false,
            new_format: false,
            row_error: None,
            selection: Vec::new(),
            anchor: None,
            row_rects: Vec::new(),
            text: String::new(),
            filter: String::new(),
            confirming: false,
            custom_layout: custom_layout::V1,
            quick_layout: quick_layout::V1,
            key_moves: None,
        }
    }

    fn slot_size(&self) -> usize {
        match self.kind {
            MacroKind::Custom => self.custom_layout.size,
            MacroKind::Quick => self.quick_layout.size,
        }
    }

    fn slot_count(&self) -> usize {
        match self.kind {
            MacroKind::Custom => self.custom_layout.count,
            MacroKind::Quick => self.quick_layout.count,
        }
    }

    /// 버퍼 전체의 길이. 커스텀 매크로는 칸 배치와 상관없이 영역 전체(2016바이트)다.
    fn data_len(&self) -> usize {
        match self.kind {
            MacroKind::Custom => custom_layout::REGION_SIZE,
            MacroKind::Quick => quick_layout::REGION_SIZE,
        }
    }

    /// 커스텀 매크로의 칸 배치를 정한다. 펌웨어 버전으로 고른다(`CustomLayout::for_firmware`).
    pub fn set_custom_layout(&mut self, layout: CustomLayout) {
        if self.custom_layout != layout {
            self.custom_layout = layout;
            self.selected = None;
            self.rows.clear();
            self.row_error = None;
        }
    }

    /// 퀵 매크로의 칸 배치를 정한다. 펌웨어 버전으로 고른다(`QuickLayout::for_firmware`).
    pub fn set_quick_layout(&mut self, layout: QuickLayout) {
        if self.quick_layout != layout {
            self.quick_layout = layout;
            self.selected = None;
            self.rows.clear();
            self.row_error = None;
        }
    }

    /// 펌웨어가 새 배치(2.1.0: 커스텀 20칸, 퀵 16칸)를 쓰는가.
    fn on_new_layout(&self) -> bool {
        match self.kind {
            MacroKind::Custom => self.custom_layout == custom_layout::V2,
            MacroKind::Quick => self.quick_layout == quick_layout::V2,
        }
    }

    /// 새 배치로 썼다는 표시가 있는가.
    fn has_new_layout_marker(&self, data: &[u8]) -> bool {
        match self.kind {
            MacroKind::Custom => custom_layout::has_v2_marker(data),
            MacroKind::Quick => quick_layout::has_v2_marker(data),
        }
    }

    /// 예전 배치로 볼 때 매크로가 하나도 없는가.
    fn old_layout_is_empty(&self, data: &[u8]) -> bool {
        match self.kind {
            MacroKind::Custom => custom_layout::is_empty(data, custom_layout::V1),
            MacroKind::Quick => quick_layout::is_empty(data, quick_layout::V1),
        }
    }

    /// 예전 배치를 새 배치로 바꾼다.
    fn convert_layout(&self, data: &[u8]) -> Result<custom_layout::Converted, custom_layout::ConvertError> {
        match self.kind {
            MacroKind::Custom => custom_layout::convert_v1_to_v2(data),
            MacroKind::Quick => quick_layout::convert_v1_to_v2(data),
        }
    }

    /// 예전 배치를 바꾸면서 자리가 바뀐 매크로 키를 꺼낸다. 화면이 키맵에 적용한다.
    pub fn take_key_moves(&mut self) -> Option<Vec<(u8, u8)>> {
        self.key_moves.take()
    }

    /// 펌웨어는 20칸 배치(2.1.0)인데, 고치는 내용이 아직 예전 12칸 배치인가.
    ///
    /// 2.0.x 키보드에 2.1.0 을 올리면 매크로 영역은 지워지지 않고 예전 배치로 남는다. 이 프로그램이 20칸 배치로
    /// 올릴 때 적는 표시가 없고 매크로가 있으면 예전 배치로 본다.
    fn needs_conversion(&self) -> bool {
        self.on_new_layout()
            && self.buffer.edited.len() == self.data_len()
            && !self.has_new_layout_marker(&self.buffer.edited)
            && !self.old_layout_is_empty(&self.buffer.edited)
    }

    /// 예전 12칸 배치를 20칸 배치로 바꿔 고친 내용으로 둔다. 키보드에는 아직 쓰지 않는다.
    fn convert_to_v2(&mut self, notes: &mut Notes) {
        match self.convert_layout(&self.buffer.edited) {
            Ok(converted) => {
                notes.push((conversion_note(self.kind, &converted), false));
                self.buffer.edited = converted.data;
                self.selected = None;
                self.rows.clear();
                self.row_error = None;
                if !converted.moved.is_empty() {
                    self.key_moves = Some(converted.moved);
                }
            }
            Err(error) => notes.push((
                tr!(
                    "새 배치로 바꾸지 못했습니다: {error}",
                    "Could not convert to the new layout: {error}",
                    "新しい配置に変換できませんでした: {error}"
                ),
                true,
            )),
        }
    }

    /// 키보드에 올릴 바이트. 20칸 배치면 표시를 적는다(`custom_layout::V2_MARKER`).
    fn data_for_upload(&self) -> Vec<u8> {
        let mut data = self.buffer.edited.clone();
        if self.on_new_layout() {
            match self.kind {
                MacroKind::Custom => custom_layout::put_v2_marker(&mut data),
                MacroKind::Quick => quick_layout::put_v2_marker(&mut data),
            }
        }
        data
    }

    /// 키맵에서 이 칸을 부르는 키의 이름.
    fn slot_title(&self, slot: usize) -> String {
        match self.kind {
            MacroKind::Custom => format!("CST Mac{}", slot + 1),
            MacroKind::Quick => format!("Qck Macro{}", slot + 1),
        }
    }

    fn what(&self) -> &'static str {
        match self.kind {
            MacroKind::Custom => pick("커스텀 매크로", "custom macros", "カスタムマクロ"),
            MacroKind::Quick => pick("퀵 매크로", "quick macros", "クイックマクロ"),
        }
    }

    fn slot_bytes(&self, slot: usize) -> &[u8] {
        let size = self.slot_size();
        &self.buffer.edited[slot * size..(slot + 1) * size]
    }

    /// 키보드의 펌웨어가 새 기능을 아는지 알려 준다. 퀵 매크로는 `DeviceInfo::has_quick_macro_v2`,
    /// 커스텀 매크로는 `DeviceInfo::has_custom_macro_chain` 이다.
    pub fn set_new_format(&mut self, supported: bool) {
        self.new_format = supported;
    }

    /// 퀵 매크로를 새 형식으로 고칠 수 있는가.
    fn edits_new_format(&self) -> bool {
        self.kind == MacroKind::Quick && self.new_format
    }

    /// 칸 이어 쓰기("앞 칸에서 이어서 시작", "다음 칸을 이어서 재생")를 넣을 수 있는가.
    fn can_chain(&self) -> bool {
        self.new_format
    }

    /// `slot` 번 칸이 앞 칸에서 이어지는 칸일 때, 앞 칸들에서 눌린 채 넘어오는 키.
    fn held_before(&self, slot: usize) -> Vec<u8> {
        match self.kind {
            MacroKind::Custom => macros::custom_held_before_in(&self.buffer.edited, slot, self.slot_size()),
            MacroKind::Quick => quick::held_before_in(&self.buffer.edited, slot, self.slot_size()),
        }
    }

    /// `slot` 번 칸이 "앞 칸에서 이어서 시작"인가. 다음 칸이 없으면 거짓이다.
    fn slot_resumes(&self, slot: usize) -> bool {
        if slot >= self.slot_count() {
            return false;
        }
        let bytes = self.slot_bytes(slot);
        match self.kind {
            MacroKind::Custom => bytes.first() == Some(&quick::HEAD_CONTINUE),
            MacroKind::Quick => quick::format_of(bytes) == SlotFormat::Continuation,
        }
    }

    pub fn set_device(&mut self, layout: Option<BoardLayout>, data: Option<Vec<u8>>) {
        self.layout = layout;
        self.buffer.set_device(data.unwrap_or_default());
        if self.buffer.edited.len() != self.data_len() {
            self.selected = None;
            self.rows.clear();
            self.row_error = None;
        } else if self.row_error.is_none() {
            self.reload_rows();
        }
    }

    pub fn has_edits(&self) -> bool {
        self.buffer.has_edits() || self.row_error.is_some()
    }

    /// 바뀐 칸의 번호(0부터). ("모두 올리기" 확인 창에 쓴다)
    pub fn changed_slots(&self) -> Vec<usize> {
        let count = self.slot_count();
        self.buffer.changed_chunks(self.slot_size()).into_iter().filter(|&slot| slot < count).collect()
    }

    /// 형식에 맞지 않는 내용이 있어 올릴 수 없는가.
    pub fn has_error(&self) -> bool {
        self.row_error.is_some()
    }

    /// 올릴 내용. (`upload_job` 과 같다)
    pub fn upload_data(&self) -> Vec<u8> {
        self.data_for_upload()
    }

    /// 고른 칸의 바이트를 풀어 `rows` 에 담는다.
    fn reload_rows(&mut self) {
        (self.rows, self.resume, self.continues) = match self.selected {
            Some(slot) => self.slot_rows(slot),
            None => (Vec::new(), false, false),
        };
        self.row_error = None;
        self.clear_selection();
    }

    /// 칸 하나를 화면의 줄로 푼다. (줄들, 앞 칸에서 이어지는가, 다음 칸으로 이어지는가)
    fn slot_rows(&self, slot: usize) -> (Vec<Row>, bool, bool) {
        match self.new_format_slot(slot) {
            Some(decoded) => {
                (rows_from_items(&decoded.items), decoded.format == SlotFormat::Continuation, decoded.continues)
            }
            None => {
                let decoded = macros::decode_after(self.kind, self.slot_bytes(slot), &self.held_before(slot));
                let rows = macros::actions(&decoded.steps).into_iter().map(Row::Key).collect();
                (rows, decoded.resume, decoded.continues)
            }
        }
    }

    /// 칸에 줄이 얼마나 들어가는지. 매크로 종류마다 줄 하나가 차지하는 바이트가 달라서, 사용자에게는
    /// 바이트 대신 "지금 줄 수 / 최대 줄 수"로 보여 준다. 최대 줄 수는 남은 자리를 눌렀다 떼는 일반 키로
    /// 채웠을 때의 줄 수다.
    fn row_budget(&self, rows: &[Row], resume: bool, continues: bool) -> RowBudget {
        let size = self.slot_size();
        let quick_new = self.kind == MacroKind::Quick && self.edits_new_format();
        // 눌렀다 떼는 일반 키 한 줄의 바이트.
        let tap = match self.kind {
            MacroKind::Custom => 4,
            MacroKind::Quick if quick_new => 1,
            MacroKind::Quick => 2,
        };
        let legacy = || {
            rows.iter()
                .map(|row| match row {
                    Row::Key(Action::Tap { .. }) => 2,
                    Row::Key(_) => 1,
                    Row::Wait(_) => 0,
                })
                .sum::<usize>()
                * self.kind.step_size()
                // 커스텀 매크로의 이어 쓰기 표도 한 쌍씩 차지한다.
                + if self.kind == MacroKind::Custom {
                    (usize::from(resume) + usize::from(continues)) * self.kind.step_size()
                } else {
                    0
                }
        };
        let used = if quick_new {
            if rows.is_empty() && !resume && !continues {
                0
            } else {
                quick::encoded_len(&items_from_rows(rows), continues).unwrap_or_else(|_| legacy())
            }
        } else {
            legacy()
        };
        // 새 형식 퀵 매크로는 첫 줄을 넣을 때 머리표 1바이트가 붙는다.
        let reserved = if quick_new && used == 0 { 1 } else { 0 };
        let free = size.saturating_sub(used + reserved);
        RowBudget { rows: rows.len(), max_rows: rows.len() + free / tap, used, size, tap }
    }

    fn clear_selection(&mut self) {
        self.selection.clear();
        self.anchor = None;
    }

    /// 줄 하나만 고른다.
    fn select_only(&mut self, row: usize) {
        self.selection = vec![row];
        self.anchor = Some(row);
    }

    /// 줄을 눌렀을 때 고르기를 바꾼다.
    ///
    /// - 그냥 누르면 그 줄만 고른다. 이미 그 줄만 골라져 있으면 고르기를 푼다.
    /// - Shift 를 누른 채 누르면 시작 줄부터 그 줄까지 고른다.
    /// - Ctrl 을 누른 채 누르면 그 줄을 더하거나 뺀다.
    fn click_row(&mut self, row: usize, shift: bool, ctrl: bool) {
        if shift {
            let start = self.anchor.unwrap_or(row);
            let (low, high) = if start <= row { (start, row) } else { (row, start) };
            self.selection = (low..=high).collect();
            self.anchor = Some(start);
        } else if ctrl {
            match self.selection.binary_search(&row) {
                Ok(position) => {
                    self.selection.remove(position);
                }
                Err(position) => self.selection.insert(position, row),
            }
            self.anchor = Some(row);
        } else if self.selection == [row] {
            self.clear_selection();
        } else {
            self.select_only(row);
        }
    }

    /// 칸을 고른다. 지금 칸에 반영되지 않은 내용이 있으면 고르지 않고 거짓을 돌려준다.
    fn select(&mut self, slot: usize) -> bool {
        if self.row_error.is_some() && self.selected != Some(slot) {
            return false;
        }
        if self.selected != Some(slot) {
            self.selected = Some(slot);
            self.reload_rows();
        }
        true
    }

    /// `rows` 를 바이트로 바꿔 고른 칸에 넣는다. 형식에 맞지 않으면 넣지 않고 이유를 남긴다.
    fn commit(&mut self) {
        let Some(slot) = self.selected else {
            return;
        };
        let size = self.slot_size();
        match self.encode_rows(slot) {
            Ok(bytes) => {
                self.buffer.edited[slot * size..(slot + 1) * size].copy_from_slice(&bytes);
                self.row_error = None;
            }
            Err(error) => self.row_error = Some(error),
        }
    }

    /// `rows` 를 칸의 바이트로 바꾼다.
    ///
    /// 퀵 매크로를 새 형식으로 고칠 수 있으면 새 형식으로 만든다. 조합 키가 아닌 키를 누름과 뗌으로
    /// 나눈 줄이 있으면 새 형식으로는 못 적으므로, 쉼과 이어 쓰기가 없을 때만 예전 형식으로 만든다.
    fn encode_rows(&self, slot: usize) -> Result<Vec<u8>, String> {
        let size = self.slot_size();
        if self.resume && slot == 0 {
            return Err(tr!(
                "첫 칸은 앞 칸에서 이어질 수 없습니다.",
                "The first slot cannot resume from a previous slot.",
                "最初のスロットは前のスロットから続けられません。"
            ));
        }
        if self.continues && slot + 1 >= self.slot_count() {
            return Err(tr!(
                "마지막 칸은 다음 칸으로 이어질 수 없습니다.",
                "The last slot cannot continue into a next slot.",
                "最後のスロットは次のスロットに続けられません。"
            ));
        }
        if self.edits_new_format() {
            if self.rows.is_empty() && !self.resume && !self.continues {
                // 펌웨어처럼 아무것도 없으면 칸을 비운다.
                return Ok(vec![0; size]);
            }
            let items = items_from_rows(&self.rows);
            let split = items.iter().find_map(|item| match *item {
                Item::Press(key) | Item::Release(key) if !is_modifier(key) => Some(key),
                _ => None,
            });
            match split {
                None => {
                    let held_in =
                        if self.resume { quick::held_before_in(&self.buffer.edited, slot, self.slot_size()) } else { Vec::new() };
                    quick::check_held(&items, &held_in, self.continues).map_err(|error| held_error_text(&error))?;
                    return quick::encode_slot_sized(&items, self.resume, self.continues, self.slot_size())
                        .map_err(|error| encode_error_text(&error));
                }
                Some(key) if self.resume || self.continues || items.iter().any(|item| matches!(item, Item::Wait(_))) => {
                    return Err(encode_error_text(&quick::EncodeError::SplitNonModifier(key)));
                }
                // 예전 형식으로 적는다. 아래로 간다.
                Some(_) => {}
            }
        }
        let actions: Vec<Action> = self
            .rows
            .iter()
            .filter_map(|row| match *row {
                Row::Key(action) => Some(action),
                Row::Wait(_) => None,
            })
            .collect();
        let steps = macros::steps_from_actions(&actions);
        if self.kind == MacroKind::Custom && (self.resume || self.continues) {
            let held_in = if self.resume { self.held_before(slot) } else { Vec::new() };
            let chain = macros::Chain { held_in: &held_in, resume: self.resume, continues: self.continues };
            return macros::encode_chained(self.kind, &steps, size, chain).map_err(|error| error.to_string());
        }
        macros::encode(self.kind, &steps, size).map_err(|error| error.to_string())
    }

    /// 고른 줄 바로 뒤에, 고른 줄이 없으면 맨 뒤에 줄들을 넣는다.
    fn insert_rows(&mut self, rows: Vec<Row>) {
        if rows.is_empty() {
            return;
        }
        let at = self.selection.last().map_or(self.rows.len(), |row| row + 1).min(self.rows.len());
        let count = rows.len();
        self.rows.splice(at..at, rows);
        // 방금 넣은 마지막 줄을 고른다. 이어서 넣는 키가 그 뒤에 차례로 붙는다.
        self.select_only(at + count - 1);
        self.commit();
    }

    fn insert(&mut self, actions: Vec<Action>) {
        self.insert_rows(actions.into_iter().map(Row::Key).collect());
    }

    /// 0.5초 쉼을 넣는다. 바로 앞 줄이 쉼이면 그 쉼을 0.5초 늘린다.
    fn insert_wait(&mut self) {
        if !self.edits_new_format() || self.selected_is_read_only() {
            return;
        }
        let before = self.selection.last().copied().map_or(self.rows.len().checked_sub(1), Some);
        if let Some(Row::Wait(count)) = before.and_then(|row| self.rows.get_mut(row)) {
            *count = count.saturating_add(1);
            self.commit();
            return;
        }
        self.insert_rows(vec![Row::Wait(1)]);
    }

    /// "앞 칸에서 이어서 시작"을 켜거나 끈다.
    fn set_resume(&mut self, on: bool) {
        if (self.can_chain() || !on) && self.resume != on {
            self.resume = on;
            self.commit();
        }
    }

    /// "다음 칸을 이어서 재생"을 켜거나 끈다.
    fn set_continues(&mut self, on: bool) {
        if (self.can_chain() || !on) && self.continues != on {
            self.continues = on;
            self.commit();
        }
    }

    /// 퀵 매크로의 새 형식 칸이면 푼 결과. 앞 칸에서 눌린 채 넘어온 조합 키를 셈에 넣는다.
    fn new_format_slot(&self, slot: usize) -> Option<quick::Slot> {
        if self.kind != MacroKind::Quick {
            return None;
        }
        quick::decode_slot_after(self.slot_bytes(slot), &quick::held_before_in(&self.buffer.edited, slot, self.slot_size()))
    }

    /// 펌웨어가 새 형식을 모를 때만 새 형식 칸을 보기만 한다.
    fn selected_is_read_only(&self) -> bool {
        !self.edits_new_format() && self.selected.is_some_and(|slot| self.new_format_slot(slot).is_some())
    }

    /// 목록에서 고른 키를 눌렀다 떼는 줄로 넣는다. 누름이나 뗌은 줄의 동작 칸을 눌러 바꾼다.
    fn insert_key(&mut self, key: u8) {
        if self.selected_is_read_only() {
            return;
        }
        self.insert(vec![Action::Tap { key, delay: 0 }]);
    }

    /// 그 줄의 동작을 바꾼다. 쉼 줄은 바꾸지 않는다.
    ///
    /// - 조합 키(Ctrl·Shift·Alt·GUI)는 나누기와 합치기만 한다. 눌렀다 떼는 줄은 누름으로 바꾸고 바로 아래에
    ///   같은 키의 뗌 줄을 넣는다. 쉬는 시간은 뗌 쪽에 남는다. 누름 줄을 골라 두므로, 이어서 고르는 키는
    ///   누름과 뗌 사이에 들어간다. 나뉜 누름이나 뗌 줄을 누르면 짝과 다시 한 줄로 합친다(`merge_modifier`).
    ///   누름 하나만 다시 나누거나 뗌으로 바꾸면 짝이 맞지 않는 줄이 생기기 때문이다.
    /// - 다른 키는 `next_action` 순서(누름 → 뗌 → 눌렀다 뗌)로 바꾼다.
    fn cycle_action(&mut self, row: usize) {
        let Some(Row::Key(action)) = self.rows.get_mut(row) else {
            return;
        };
        match *action {
            Action::Tap { key, delay } if is_modifier(key) => {
                *action = Action::Press { key, delay: 0 };
                self.rows.insert(row + 1, Row::Key(Action::Release { key, delay }));
                self.select_only(row);
            }
            Action::Press { key, .. } | Action::Release { key, .. } if is_modifier(key) => {
                let merged = self.merge_modifier(row);
                self.select_only(merged);
            }
            _ => *action = next_action(*action),
        }
        self.commit();
    }

    /// 조합 키의 누름 줄이나 뗌 줄을 짝과 합쳐 눌렀다 떼는 한 줄로 만들고, 그 줄의 번호를 돌려준다.
    ///
    /// 합친 줄은 누름이 있던 자리에 두고, 쉬는 시간은 뗌 쪽의 것을 쓴다(나눌 때 뗌 쪽으로 옮겼으므로).
    /// 사이에 있던 키는 그대로 합친 줄 뒤에 남는다. 짝을 찾지 못하면 그 줄만 눌렀다 떼는 줄로 바꾼다.
    fn merge_modifier(&mut self, row: usize) -> usize {
        let Some(&Row::Key(action)) = self.rows.get(row) else {
            return row;
        };
        let (press, release) = match action {
            Action::Press { key, .. } => (Some(row), find_partner(&self.rows, row, key, true)),
            Action::Release { key, .. } => (find_partner(&self.rows, row, key, false), Some(row)),
            Action::Tap { .. } => return row,
        };
        let key = action_key(&action);
        let delay = |index: Option<usize>| match index.and_then(|index| self.rows.get(index)) {
            Some(Row::Key(Action::Press { delay, .. } | Action::Release { delay, .. })) => *delay,
            _ => 0,
        };
        match (press, release) {
            (Some(press), Some(release)) => {
                let delay = delay(Some(release));
                self.rows[press] = Row::Key(Action::Tap { key, delay });
                self.rows.remove(release);
                press
            }
            _ => {
                let delay = delay(Some(row));
                self.rows[row] = Row::Key(Action::Tap { key, delay });
                row
            }
        }
    }

    /// 글자들을 키 입력으로 바꿔 넣는다. 바꿀 수 없는 글자가 있으면 이유를 돌려준다.
    fn insert_text(&mut self, text: &str) -> Result<(), String> {
        let steps = macros::steps_for_text(text).map_err(|error| error.to_string())?;
        self.insert(macros::actions(&steps));
        Ok(())
    }

    /// 고른 줄들을 지운다. 지운 뒤에는 지운 첫 줄 자리의 줄을 고른다(새 키가 그 뒤에 들어간다).
    fn delete_selected_rows(&mut self) {
        let selected: Vec<usize> = self.selection.iter().copied().filter(|&row| row < self.rows.len()).collect();
        let Some(&first) = selected.first() else {
            return;
        };
        for &row in selected.iter().rev() {
            self.rows.remove(row);
        }
        if self.rows.is_empty() {
            self.clear_selection();
        } else {
            self.select_only(first.min(self.rows.len() - 1));
        }
        self.commit();
    }

    /// 고른 줄들을 위(`up` 이 참)나 아래로 한 칸씩 함께 옮긴다. 하나라도 끝에 닿아 있으면 옮기지 않는다.
    fn move_selected_rows(&mut self, up: bool) {
        let selected: Vec<usize> = self.selection.iter().copied().filter(|&row| row < self.rows.len()).collect();
        if selected.is_empty() {
            return;
        }
        if up {
            if selected[0] == 0 {
                return;
            }
            for &row in &selected {
                self.rows.swap(row - 1, row);
            }
            self.selection = selected.iter().map(|row| row - 1).collect();
            self.anchor = self.anchor.map(|row| row.saturating_sub(1));
        } else {
            if selected[selected.len() - 1] + 1 >= self.rows.len() {
                return;
            }
            for &row in selected.iter().rev() {
                self.rows.swap(row, row + 1);
            }
            self.selection = selected.iter().map(|row| row + 1).collect();
            self.anchor = self.anchor.map(|row| row + 1);
        }
        self.commit();
    }

    fn clear_slot(&mut self) {
        self.rows.clear();
        self.resume = false;
        self.continues = false;
        self.clear_selection();
        self.commit();
    }

    /// 고른 칸을 키보드에 있는 내용으로 되돌린다.
    fn revert_slot(&mut self) {
        let Some(slot) = self.selected else {
            return;
        };
        let size = self.slot_size();
        let range = slot * size..(slot + 1) * size;
        let device = self.buffer.device[range.clone()].to_vec();
        self.buffer.edited[range].copy_from_slice(&device);
        self.reload_rows();
    }

    /// 개발용. 칸 하나를 고르고 글자들로 채운다. (`screenshot` 모듈 참고)
    pub fn demo_text(&mut self, slot: usize, text: &str) {
        if slot < self.slot_count() && self.buffer.edited.len() == self.data_len() {
            self.select(slot);
            self.rows.clear();
            self.resume = false;
            self.continues = false;
            self.clear_selection();
            let _ = self.insert_text(text);
            self.commit();
        }
    }

    /// 개발용. `BM_GUI_DEMO_CHAIN` 이 있으면 펌웨어가 칸 이어 쓰기를 아는 것처럼 하고, 고른 칸에
    /// "다음 칸을 이어서 재생"을 켠다. 키보드의 펌웨어가 낮아도 그 화면을 찍어 볼 수 있다. (`screenshot` 모듈 참고)
    pub fn demo_chain(&mut self) {
        if std::env::var_os("BM_GUI_DEMO_CHAIN").is_some() {
            self.new_format = true;
            self.set_continues(true);
        }
    }

    /// 개발용. `BM_GUI_DEMO_ROWS` 에 적은 줄들(1부터)을 고른다. (`screenshot` 모듈 참고)
    pub fn demo_select_rows(&mut self) {
        // `BM_GUI_DEMO_CYCLE` 에 적은 줄(1부터)의 동작 칸을 한 번 누른 것처럼 한다. 조합 키를 나누거나 합친 모습을 찍을 때.
        if let Some(row) = std::env::var("BM_GUI_DEMO_CYCLE").ok().and_then(|text| text.trim().parse::<usize>().ok()) {
            if row >= 1 && row <= self.rows.len() {
                self.cycle_action(row - 1);
            }
        }
        let Ok(text) = std::env::var("BM_GUI_DEMO_ROWS") else {
            return;
        };
        let mut rows: Vec<usize> = text
            .split(',')
            .filter_map(|word| word.trim().parse::<usize>().ok())
            .filter(|&row| row >= 1 && row <= self.rows.len())
            .map(|row| row - 1)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        self.anchor = rows.first().copied();
        self.selection = rows;
    }

    /// 개발용. 퀵 매크로 파일을 연 것처럼 넣고 칸 하나를 고른다. (`screenshot` 모듈 참고)
    pub fn demo_load(&mut self, slot: usize, path: &str) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let Ok(file) = savefile::quick_macros_from_json(&text) else {
            return;
        };
        let data: Vec<u8> = (0..QUICK_MACRO_COUNT).flat_map(|index| file.full_slot(index)).collect();
        if data.len() == self.buffer.edited.len() && slot < self.slot_count() {
            self.buffer.edited = data;
            self.selected = Some(slot);
            self.reload_rows();
        }
    }

    pub fn upload_job(&self, path: &str) -> Job {
        let data = self.data_for_upload();
        match self.kind {
            MacroKind::Custom => {
                Job::UploadFlash { path: path.to_string(), region: Region::CustomMacro, data }
            }
            MacroKind::Quick => Job::UploadQuickMacros { path: path.to_string(), data },
        }
    }

    fn open_file(&mut self, notes: &mut Notes) {
        let (filter_name, extension) = match self.kind {
            MacroKind::Custom => (tr!("커스텀 매크로 파일", "Custom macro file", "カスタムマクロファイル"), "hex"),
            MacroKind::Quick => (tr!("퀵 매크로 파일", "Quick macro file", "クイックマクロファイル"), "json"),
        };
        let Some(path) = rfd::FileDialog::new().add_filter(filter_name, &[extension]).pick_file() else {
            return;
        };
        let name = common::file_name(&path);
        let parsed = std::fs::read_to_string(&path).map_err(|error| error.to_string()).and_then(|text| {
            match (self.kind, self.layout) {
                (MacroKind::Custom, Some(layout)) => {
                    savefile::region_from_hex(&text, &layout, Region::CustomMacro)
                }
                (MacroKind::Custom, None) => {
                    return Err(tr!(
                        "이 펌웨어의 매크로 파일은 다루지 못합니다.",
                        "Macro files of this firmware are not supported.",
                        "このファームウェアのマクロファイルには対応していません。"
                    ))
                }
                (MacroKind::Quick, _) => savefile::quick_macros_from_json(&text)
                    .map(|file| (0..QUICK_MACRO_COUNT).flat_map(|slot| file.full_slot(slot)).collect()),
            }
            .map_err(|error| error.to_string())
        });
        // 새 배치(2.1.0) 키보드에 예전 12칸 배치의 파일을 열면 새 배치로 바꾼다. 반대는 받지 않는다.
        let parsed = parsed.and_then(|data| {
            if data.len() != self.data_len() {
                return Ok((data, None));
            }
            let marked = self.has_new_layout_marker(&data);
            if !self.on_new_layout() && marked {
                return Err(tr!(
                    "펌웨어 2.1.0 의 새 배치로 저장한 파일입니다. 이 키보드(12칸 배치)에는 열 수 없습니다.",
                    "This file was saved in the new layout of firmware 2.1.0. It cannot be opened for this keyboard (12-slot layout).",
                    "ファームウェア 2.1.0 の新しい配置で保存したファイルです。このキーボード(12 スロット配置)では開けません。"
                ));
            }
            if self.on_new_layout() && !marked && !self.old_layout_is_empty(&data) {
                return self.convert_layout(&data)
                    .map(|converted| (converted.data.clone(), Some(converted)))
                    .map_err(|error| error.to_string());
            }
            Ok((data, None))
        });
        match parsed {
            Ok((data, converted)) if data.len() == self.buffer.edited.len() => {
                self.buffer.edited = data;
                self.reload_rows();
                if let Some(converted) = converted {
                    notes.push((conversion_note(self.kind, &converted), false));
                    if !converted.moved.is_empty() {
                        self.key_moves = Some(converted.moved);
                    }
                }
                notes.push((
                    tr!(
                        "{name} 을(를) 열었습니다. 키보드에는 아직 쓰지 않았습니다.",
                        "Opened {name}. Nothing has been written to the keyboard yet.",
                        "{name} を開きました。キーボードにはまだ書き込んでいません。"
                    ),
                    false,
                ));
            }
            Ok(_) => notes.push((
                tr!(
                    "{name} 의 크기가 이 키보드와 맞지 않습니다.",
                    "The size of {name} does not match this keyboard.",
                    "{name} のサイズがこのキーボードと合いません。"
                ),
                true,
            )),
            Err(error) => notes.push((
                tr!("{name} 을(를) 열지 못했습니다: {error}", "Could not open {name}: {error}", "{name} を開けませんでした: {error}"),
                true,
            )),
        }
    }

    fn save_file(&self, notes: &mut Notes) {
        let (filter_name, extension, default_name) = match self.kind {
            MacroKind::Custom => (tr!("커스텀 매크로 파일", "Custom macro file", "カスタムマクロファイル"), "hex", "macro"),
            MacroKind::Quick => (tr!("퀵 매크로 파일", "Quick macro file", "クイックマクロファイル"), "json", "quick_macro"),
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter_name, &[extension])
            .set_file_name(common::suggested_file_name(default_name, extension))
            .save_file()
        else {
            return;
        };
        let name = common::file_name(&path);
        let text = match (self.kind, self.layout) {
            (MacroKind::Custom, Some(layout)) => {
                savefile::region_to_hex(&layout, Region::CustomMacro, &self.buffer.edited)
            }
            (MacroKind::Custom, None) => {
                notes.push((
                    tr!(
                        "이 펌웨어의 매크로 파일은 다루지 못합니다.",
                        "Macro files of this firmware are not supported.",
                        "このファームウェアのマクロファイルには対応していません。"
                    ),
                    true,
                ));
                return;
            }
            (MacroKind::Quick, _) => savefile::quick_macros_to_json(&self.buffer.edited),
        };
        let written = text
            .map_err(|error| error.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|error| error.to_string()));
        match written {
            Ok(()) => {
                let what = self.what();
                notes.push((
                    tr!("화면의 {what} 을(를) {name} 에 저장했습니다.", "Saved the {what} on screen to {name}.", "画面の{what}を {name} に保存しました。"),
                    false,
                ))
            }
            Err(error) => notes.push((
                tr!("{name} 에 저장하지 못했습니다: {error}", "Could not save {name}: {error}", "{name} に保存できませんでした: {error}"),
                true,
            )),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, loaded: &Loaded, busy: bool, jobs: &mut Vec<Job>, notes: &mut Notes) {
        if self.buffer.edited.len() != self.data_len() {
            let what = self.what();
            ui.label(tr!(
                "이 펌웨어의 {what} 은(는) 아직 다루지 못합니다.",
                "The {what} of this firmware are not supported yet.",
                "このファームウェアの{what}にはまだ対応していません。"
            ));
            return;
        }
        if self.needs_conversion() {
            ui.horizontal_wrapped(|ui| {
                let warning = match self.kind {
                    MacroKind::Custom => tr!(
                        "이 키보드의 커스텀 매크로는 예전 배치(12칸 × 168바이트)로 저장돼 있습니다. 펌웨어 2.1.0 은 20칸 × 100바이트로 읽으므로 지금은 매크로가 깨져 보입니다.",
                        "This keyboard's custom macros are stored in the old layout (12 slots × 168 bytes). Firmware 2.1.0 reads 20 slots × 100 bytes, so they look broken now.",
                        "このキーボードのカスタムマクロは旧配置(12 スロット × 168 バイト)で保存されています。ファームウェア 2.1.0 は 20 スロット × 100 バイトで読むため、今は壊れて見えます。"
                    ),
                    MacroKind::Quick => tr!(
                        "이 키보드의 퀵 매크로는 예전 배치(12칸 × 76바이트)로 저장돼 있습니다. 펌웨어 2.1.0 은 16칸 × 56바이트로 읽으므로 지금은 매크로가 깨져 보입니다.",
                        "This keyboard's quick macros are stored in the old layout (12 slots × 76 bytes). Firmware 2.1.0 reads 16 slots × 56 bytes, so they look broken now.",
                        "このキーボードのクイックマクロは旧配置(12 スロット × 76 バイト)で保存されています。ファームウェア 2.1.0 は 16 スロット × 56 バイトで読むため、今は壊れて見えます。"
                    ),
                };
                ui.colored_label(ui.visuals().warn_fg_color, warning);
                if ui
                    .button(tr!("새 배치로 바꾸기", "Convert to the new layout", "新しい配置に変換"))
                    .on_hover_text(tr!(
                        "매크로를 20칸 배치로 다시 적습니다. 100바이트가 넘는 매크로는 다음 칸으로 이어지고, 그 때문에 자리가 바뀐 매크로 키는 키맵에서도 바꿉니다. 키보드에는 아직 쓰지 않습니다. 바꾼 뒤 \"모두 올리기\"로 키맵과 함께 올리세요.",
                        "Rewrites the macros in the 20-slot layout. A macro longer than 100 bytes continues in the next slot, and macro keys that move because of it are changed in the keymap too. Nothing is written yet; upload with \"Upload all\" afterwards so the keymap goes too.",
                        "マクロを 20 スロット配置で書き直します。100 バイトを超えるマクロは次のスロットに続き、そのため位置が変わるマクロキーはキーマップでも変えます。まだ書き込みません。変換後に「すべて書き込む」でキーマップと一緒に書き込んでください。"
                    ))
                    .clicked()
                {
                    self.convert_to_v2(notes);
                }
            });
            ui.add_space(4.0);
        }
        let changed = self.changed_slots();
        let can_upload = !changed.is_empty() && self.row_error.is_none() && !busy;

        ui.horizontal(|ui| {
            if ui.button(tr!("파일 열기", "Open file", "ファイルを開く")).clicked() {
                self.open_file(notes);
            }
            if ui.button(tr!("파일로 저장", "Save to file", "ファイルに保存")).clicked() {
                self.save_file(notes);
            }
            ui.separator();
            let has_edits = !changed.is_empty() || self.row_error.is_some();
            let discard = egui::Button::new(tr!("고친 것 모두 버리기", "Discard all edits", "編集をすべて破棄"));
            if ui.add_enabled(has_edits, discard).clicked() {
                self.buffer.discard();
                self.reload_rows();
            }
            let count = changed.len();
            let upload = egui::Button::new(tr!(
                "키보드에 올리기 ({count}칸)",
                "Upload to keyboard ({count} changed)",
                "キーボードに書き込む ({count} スロット)"
            ));
            if ui.add_enabled(can_upload, upload).clicked() {
                self.confirming = true;
            }
        });
        ui.add_space(6.0);

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(SLOT_LIST_WIDTH);
                self.slot_list(ui, &changed, notes);
            });
            ui.separator();
            let editor_width = (ui.available_width() - PICKER_WIDTH - 16.0).max(260.0);
            ui.allocate_ui(egui::vec2(editor_width, ui.available_height()), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(editor_width);
                    self.editor(ui, notes);
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(PICKER_WIDTH);
                let enabled = self.selected.is_some() && !self.selected_is_read_only();
                if self.can_chain() {
                    self.chain_actions(ui, enabled);
                }
                if let Some(key) = picker::show(ui, &mut self.filter, enabled, keys::is_macro_key, None) {
                    self.insert_key(key);
                }
            });
        });

        if self.confirming {
            let slots = changed.iter().map(|slot| (slot + 1).to_string()).collect::<Vec<_>>().join(", ");
            let mut lines = vec![tr!("바뀌는 칸: {slots}", "Slots to change: {slots}", "変更するスロット: {slots}")];
            lines.push(match self.kind {
                MacroKind::Custom => flash_warning(),
                MacroKind::Quick => tr!(
                    "12칸을 모두 씁니다. 키보드가 꺼지지는 않습니다.",
                    "All 12 slots are written. The keyboard does not restart.",
                    "12 スロットをすべて書き込みます。キーボードは再起動しません。"
                ),
            });
            let what = self.what();
            let title = tr!("{what} 을(를) 키보드에 올릴까요?", "Upload the {what} to the keyboard?", "{what}をキーボードに書き込みますか?");
            let accept = tr!("올리기", "Upload", "書き込む");
            match common::confirm(ui, "confirm-macro", &title, &lines, &accept) {
                Some(true) => {
                    jobs.push(self.upload_job(&loaded.path));
                    self.confirming = false;
                }
                Some(false) => self.confirming = false,
                None => {}
            }
        }
    }

    /// 오른쪽 위의 매크로 동작: 앞 칸에서 이어서 시작, 다음 칸을 이어서 재생. 퀵 매크로는 쉼도 있다.
    fn chain_actions(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let slot = self.selected.unwrap_or(0);
        ui.strong(match self.kind {
            MacroKind::Custom => tr!("커스텀 매크로 동작", "Custom macro actions", "カスタムマクロの動作"),
            MacroKind::Quick => tr!("퀵 매크로 동작", "Quick macro actions", "クイックマクロの動作"),
        });
        ui.horizontal_wrapped(|ui| {
            if self.edits_new_format() {
                let wait = egui::Button::new(tr!("쉼 0.5초", "Wait 0.5 s", "待ち 0.5 秒"));
                let wait_hint = tr!(
                    "고른 줄 뒤에 0.5초 쉼을 넣습니다. 바로 앞 줄이 쉼이면 0.5초 늘립니다.",
                    "Adds a 0.5 s wait after the selected row. If the row before is a wait, it grows by 0.5 s.",
                    "選んだ行の後に 0.5 秒の待ちを入れます。直前の行が待ちなら 0.5 秒延ばします。"
                );
                if ui.add_enabled(enabled, wait).on_hover_text(wait_hint).clicked() {
                    self.insert_wait();
                }
            }
            let resume = egui::Button::new(tr!("앞 칸에서 이어서 시작", "Resume from previous", "前のスロットから続ける"));
            let resume_hint = tr!(
                "이 칸을 앞 칸에 이어서 재생되는 칸으로 만듭니다. 이 칸의 키로는 재생하지 않습니다.",
                "Makes this slot play as the continuation of the previous slot. Its own key does not play it.",
                "このスロットを前のスロットの続きにします。このスロットのキーでは再生しません。"
            );
            if ui.add_enabled(enabled && slot > 0 && !self.resume, resume).on_hover_text(resume_hint).clicked() {
                self.set_resume(true);
            }
            let next = egui::Button::new(tr!("다음 칸을 이어서 재생", "Continue to next", "次のスロットへ続ける"));
            let next_hint = tr!(
                "이 칸이 끝나면 다음 칸을 이어서 재생합니다. 다음 칸은 \"앞 칸에서 이어서 시작\"이어야 합니다.",
                "After this slot, the next slot plays too. The next slot must be set to \"Resume from previous\".",
                "このスロットの後に次のスロットも再生します。次のスロットは「前のスロットから続ける」にしてください。"
            );
            let can_continue = enabled && slot + 1 < self.slot_count() && !self.continues;
            if ui.add_enabled(can_continue, next).on_hover_text(next_hint).clicked() {
                self.set_continues(true);
            }
        });
        ui.add_space(6.0);
    }

    /// 12칸의 목록. 단계 수와 바이트 수만 보여 준다.
    fn slot_list(&mut self, ui: &mut egui::Ui, changed: &[usize], notes: &mut Notes) {
        let changed_color = ui.visuals().warn_fg_color;
        let mut picked = None;
        // 가운데 편집 화면과 같은 단위(줄)로 센다.
        let summaries: Vec<(RowBudget, bool, bool)> = (0..self.slot_count())
            .map(|slot| {
                let (rows, resume, continues) = self.slot_rows(slot);
                (self.row_budget(&rows, resume, continues), resume, continues)
            })
            .collect();
        let any_chain = summaries.iter().any(|&(_, resume, continues)| resume || continues);
        // 이어 쓰기 설명을 둘 목록인가. 표시 줄은 표시가 있는 칸 아래에만 둔다. 칸마다 빈 줄을 잡아 두면
        // 목록이 두 배로 길어져 작은 창에서 아래 칸이 잘린다. 표시는 "이어서" 단추를 누를 때만 바뀐다.
        let tag_lines = self.kind == MacroKind::Quick || self.can_chain() || any_chain;
        for (slot, (budget, resume, continues)) in summaries.iter().enumerate() {
            let (resume, continues) = (*resume, *continues);
            let mut tags = Vec::new();
            if resume {
                tags.push(resume_tag());
            }
            if continues {
                tags.push(continue_tag());
            }
            let title = self.slot_title(slot);
            let short = budget.short();
            let mut text = egui::RichText::new(format!("{title:<9} {short}")).monospace();
            if changed.contains(&slot) {
                text = text.color(changed_color);
            }
            if ui.selectable_label(self.selected == Some(slot), text).on_hover_text(budget.detail(self.kind)).clicked() {
                picked = Some(slot);
            }
            // 이어 쓰기 표시는 칸 아래 줄에 글로 적는다.
            if !tags.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.label(egui::RichText::new(tags.join(", ")).color(ui.visuals().hyperlink_color));
                });
            }
        }
        if let Some(slot) = picked {
            if !self.select(slot) {
                notes.push((
                    tr!(
                        "지금 칸의 내용이 형식에 맞지 않습니다. 먼저 고치거나 \"수정 사항 폐기\"를 누르세요.",
                        "The current macro is not valid. Fix it first or press \"Discard changes\".",
                        "現在のマクロの内容が形式に合いません。先に直すか「変更を破棄」を押してください。"
                    ),
                    true,
                ));
            }
        }
        ui.add_space(8.0);
        ui.weak(tr!("칸을 고르면 그 칸의 내용이 보입니다.", "Pick a slot to see its contents.", "スロットを選ぶと内容が表示されます。"));
        if tag_lines {
            let resume = resume_tag();
            let next = continue_tag();
            ui.weak(tr!(
                "{resume}: 앞 칸에 이어서 재생되는 칸. 이 칸의 키로는 재생하지 않습니다.",
                "{resume}: plays as the continuation of the previous slot; its own key does not play it.",
                "{resume}: 前のスロットの続きとして再生されるスロット。このスロットのキーでは再生しません。"
            ));
            ui.weak(tr!(
                "{next}: 이 칸이 끝나면 다음 칸을 이어서 재생합니다.",
                "{next}: after this slot, the next slot plays too.",
                "{next}: このスロットの後に次のスロットも再生します。"
            ));
        }
    }

    /// 새 형식 퀵 매크로 칸을 보여 준다. 고칠 수는 없고 비우거나 되돌릴 수 있다.
    fn read_only_view(&mut self, ui: &mut egui::Ui, slot: usize, decoded: &quick::Slot) {
        ui.horizontal(|ui| {
            ui.strong(self.slot_title(slot));
            let rows = rows_from_items(&decoded.items);
            let budget = self.row_budget(&rows, decoded.format == SlotFormat::Continuation, decoded.continues);
            let (count, max) = (budget.rows, budget.max_rows);
            ui.label(tr!("{count}/{max}줄", "{count}/{max} rows", "{count}/{max} 行")).on_hover_text(budget.detail(self.kind));
        });
        ui.label(tr!(
            "키보드에서 녹화한 새 형식입니다. 쉼과 칸 이어 쓰기가 들어 있어 화면에서는 고치지 않습니다.",
            "Recorded on the keyboard in the new format. It has delays and slot chaining, so it cannot be edited here.",
            "キーボードで録画した新しい形式です。待ち時間とスロットの続き書きを含むため、画面では編集できません。"
        ));
        if decoded.format == SlotFormat::Continuation {
            let from = slot;
            let own = slot + 1;
            ui.label(tr!(
                "{from}번 칸에서 넘쳐 이어 쓴 칸입니다. 이 칸의 키(Qck Macro{own})를 눌러도 재생하지 않습니다.",
                "This slot continues from slot {from}. Pressing its own key (Qck Macro{own}) does not play it.",
                "スロット {from} からあふれて続けて書いたスロットです。このスロットのキー(Qck Macro{own})を押しても再生しません。"
            ));
        }
        if decoded.continues {
            let next = slot + 2;
            ui.label(tr!("{next}번 칸으로 이어집니다.", "Continues in slot {next}.", "スロット {next} に続きます。"));
        }
        if let Some(byte) = decoded.unknown_byte {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr!(
                    "알 수 없는 바이트 {byte:#04X} 에서 재생이 멈춥니다.",
                    "Playback stops at the unknown byte {byte:#04X}.",
                    "不明なバイト {byte:#04X} で再生が止まります。"
                ),
            );
        }
        ui.horizontal(|ui| {
            if ui.button(clear_macro_text()).clicked() {
                self.clear_slot();
            }
            if ui.button(discard_text()).on_hover_text(discard_hint()).clicked() {
                self.revert_slot();
            }
        });
        ui.add_space(4.0);
        let edges: Vec<Edge> = decoded
            .items
            .iter()
            .map(|item| match *item {
                Item::Press(key) => Edge::Press(key),
                Item::Release(key) => Edge::Release(key),
                _ => Edge::Other,
            })
            .collect();
        let map = holds::build(&edges);
        let row_colors = map.tints.clone();
        let edge_text = |text: &str, row: usize| match map.edge_colors[row] {
            Some(color) => egui::RichText::new(text).color(color).strong(),
            None => egui::RichText::new(text),
        };
        egui::ScrollArea::vertical().id_salt("macro-rows").auto_shrink(false).show(ui, |ui| {
            if decoded.items.is_empty() {
                ui.weak(tr!("비어 있습니다.", "Empty.", "空です。"));
            }
            let grid = egui::Grid::new("quick-items-grid")
                .num_columns(4)
                .spacing([16.0, 4.0])
                .with_row_color(move |row, _| row_colors.get(row).copied().flatten());
            grid.show(ui, |ui| {
                for (index, item) in decoded.items.iter().enumerate() {
                    ui.weak(format!("{}", index + 1));
                    holds::paint_lanes(ui, &map, index);
                    match *item {
                        Item::Tap(key) => {
                            ui.label(keys::label(key));
                            ui.label("");
                        }
                        Item::Press(key) => {
                            ui.label(keys::label(key));
                            ui.label(edge_text(press_text(), index));
                        }
                        Item::Release(key) => {
                            ui.label(keys::label(key));
                            ui.label(edge_text(release_text(), index));
                        }
                        Item::Wait(_) => {
                            let ms = item.wait_ms().unwrap_or(0);
                            ui.weak(tr!("쉼", "Wait", "待ち"));
                            let (seconds, tenths) = (ms / 1000, ms % 1000 / 100);
                            ui.label(tr!("{seconds}.{tenths}초", "{seconds}.{tenths} s", "{seconds}.{tenths} 秒"));
                        }
                    }
                    ui.end_row();
                }
            });
        });
    }

    /// 고른 칸의 내용과 고치는 단추들.
    fn editor(&mut self, ui: &mut egui::Ui, notes: &mut Notes) {
        let Some(slot) = self.selected else {
            ui.label(tr!("왼쪽에서 칸을 고르세요.", "Pick a slot on the left.", "左でスロットを選んでください。"));
            return;
        };
        if self.selected_is_read_only() {
            if let Some(decoded) = self.new_format_slot(slot) {
                self.read_only_view(ui, slot, &decoded);
                return;
            }
        }
        let budget = self.row_budget(&self.rows, self.resume, self.continues);
        ui.horizontal(|ui| {
            ui.strong(self.slot_title(slot));
            let (rows, max, more) = (budget.rows, budget.max_rows, budget.max_rows.saturating_sub(budget.rows));
            ui.label(tr!(
                "{rows}/{max}줄 · 눌렀다 떼는 키 {more}줄 더 넣을 수 있음",
                "{rows}/{max} rows · {more} more press-and-release rows fit",
                "{rows}/{max} 行 · 押して離すキーをあと {more} 行"
            ))
            .on_hover_text(budget.detail(self.kind));
        });
        // 반영하지 못한 이유는 늘 같은 자리(두 줄)에 둔다. 경고가 생기거나 사라져도 아래 단추와 표가 움직이지 않는다.
        let error_text = self.row_error.as_ref().map(|error| {
            egui::RichText::new(tr!(
                "이 내용은 아직 반영되지 않았습니다: {error}",
                "These rows are not applied yet: {error}",
                "この内容はまだ反映されていません: {error}"
            ))
            .color(ui.visuals().error_fg_color)
            .strong()
        });
        common::message_area(ui, 2, error_text);

        ui.horizontal(|ui| {
            let has_row = !self.selection.is_empty();
            if ui.add_enabled(has_row, egui::Button::new(tr!("위로", "Up", "上へ"))).clicked() {
                self.move_selected_rows(true);
            }
            if ui.add_enabled(has_row, egui::Button::new(tr!("아래로", "Down", "下へ"))).clicked() {
                self.move_selected_rows(false);
            }
            let count = self.selection.len();
            let delete = if count > 1 {
                tr!("행 삭제 ({count})", "Delete rows ({count})", "行を削除 ({count})")
            } else {
                tr!("행 삭제", "Delete row", "行を削除")
            };
            if ui.add_enabled(has_row, egui::Button::new(delete)).clicked() {
                self.delete_selected_rows();
            }
            ui.separator();
            if ui.button(clear_macro_text()).clicked() {
                self.clear_slot();
            }
            if ui.button(discard_text()).on_hover_text(discard_hint()).clicked() {
                self.revert_slot();
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr!("글자", "Text", "文字"));
            ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(180.0));
            if ui.add_enabled(!self.text.is_empty(), egui::Button::new(tr!("글자 넣기", "Insert text", "文字を入れる"))).clicked() {
                let text = std::mem::take(&mut self.text);
                if let Err(error) = self.insert_text(&text) {
                    notes.push((tr!("글자를 넣지 못했습니다: {error}", "Could not insert the text: {error}", "文字を入れられませんでした: {error}"), true));
                    self.text = text;
                }
            }
        });
        ui.add_space(4.0);

        // 이어 쓰기를 쓸 수 있는 키보드면 "앞 칸에 이어서" 줄의 자리를 늘 잡아 둔다. 켜고 끌 때 표가 움직이지 않는다.
        if self.can_chain() || self.resume {
            let previous = self.slot_title(slot.saturating_sub(1));
            common::reserved(ui, self.resume, |ui| ui.horizontal(|ui| {
                ui.colored_label(
                    ui.visuals().hyperlink_color,
                    tr!(
                        "앞 칸({previous})에 이어서 재생됩니다. 이 칸의 키로는 재생하지 않습니다.",
                        "Plays as the continuation of {previous}. This slot's own key does not play it.",
                        "{previous} の続きとして再生されます。このスロットのキーでは再生しません。"
                    ),
                );
                if ui.small_button(tr!("빼기", "Remove", "外す")).clicked() {
                    self.set_resume(false);
                }
            }));
        }

        let with_delay = self.kind == MacroKind::Custom;
        let mut clicked_row = None;
        let mut cycled_row = None;
        let mut delay_changed = false;
        let mut wait_changed = false;
        let edges: Vec<Edge> = self
            .rows
            .iter()
            .map(|row| match *row {
                Row::Key(Action::Press { key, .. }) => Edge::Press(key),
                Row::Key(Action::Release { key, .. }) => Edge::Release(key),
                _ => Edge::Other,
            })
            .collect();
        let map = holds::build(&edges);
        // 머리 줄은 늘 둔다. 첫 줄을 넣을 때 표가 한 줄 밀리지 않도록.
        let has_header = true;
        // 표의 줄 번호에는 머리 줄이 들어 있으므로 그만큼 밀어서 맞춘다.
        // 고른 줄은 바탕을 고르기 색으로 칠한다. 눌림 구간의 색보다 앞선다.
        let selected_fill = ui.visuals().selection.bg_fill.gamma_multiply(0.45);
        let row_colors: Vec<Option<egui::Color32>> = std::iter::repeat_n(None, usize::from(has_header))
            .chain(map.tints.iter().enumerate().map(|(index, tint)| {
                if self.selection.binary_search(&index).is_ok() {
                    Some(selected_fill)
                } else {
                    *tint
                }
            }))
            .collect();
        let modifiers = ui.input(|input| input.modifiers);
        let previous_rects = std::mem::take(&mut self.row_rects);
        let mut new_rects: Vec<egui::Rect> = Vec::with_capacity(self.rows.len());
        egui::ScrollArea::vertical().id_salt("macro-rows").auto_shrink(false).show(ui, |ui| {
            // 사용법은 비어 있을 때도 같은 글을 둔다. 글이 바뀌어 줄 수가 달라지면 표가 움직인다.
            {
                ui.weak(tr!(
                    "줄을 누르면 고릅니다. Shift 는 범위, Ctrl 은 하나씩 더 고릅니다. 동작 칸을 누르면 누름, 뗌, 눌렀다 뗌 순서로 바뀝니다. 조합 키는 누름과 뗌 두 줄로 나뉘고, 나뉜 줄을 다시 누르면 한 줄로 합쳐집니다.",
                    "Click a row to select it; Shift selects a range, Ctrl adds rows one by one. Click the action cell to cycle Press, Release, and press-and-release. A modifier splits into a Press row and a Release row; clicking either merges them back.",
                    "行を押すと選びます。Shift で範囲、Ctrl で 1 行ずつ追加します。動作のセルを押すと、押す → 離す → 押して離す の順に変わります。修飾キーは押す行と離す行の 2 行に分かれ、分かれた行をもう一度押すと 1 行に戻ります。"
                ));
            }
            let grid = egui::Grid::new("macro-rows-grid")
                .num_columns(5)
                .spacing([16.0, 4.0])
                .with_row_color(move |row, _| row_colors.get(row).copied().flatten());
            let grid_area = grid.show(ui, |ui| {
                if has_header {
                    ui.label("");
                    ui.label("");
                    ui.weak(tr!("키 이름", "Key", "キー"));
                    ui.weak(tr!("동작 (기본: 눌렀다 뗌)", "Action (default: press and release)", "動作 (既定: 押して離す)"));
                    if with_delay {
                        ui.weak(tr!("쉬는 시간 (0.1초 단위)", "Delay (in 0.1 s)", "待ち時間 (0.1 秒単位)"));
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
                // 줄의 어느 곳을 눌러도 그 줄을 고른다. 동작 칸과 시간 칸은 제 일을 한다.
                //
                // 줄 전체 자리(칸 사이 빈 곳 포함)를 먼저 눌림 영역으로 두고, 칸들을 그 위에 그린다.
                // egui 는 나중에 둔 위젯이 위에 있어서, 동작 칸·시간 칸은 제 클릭을 받고 빈 곳의
                // 클릭은 줄 영역이 받는다. 줄 자리는 지난 화면에서 잰 것을 쓴다.
                let cell = |ui: &mut egui::Ui, text: egui::WidgetText| {
                    ui.add(egui::Label::new(text).sense(egui::Sense::click()).selectable(false))
                };
                // 줄 사이 간격(4)의 절반만큼 위아래로 넓혀 줄과 줄 사이에 빈틈이 없게 한다.
                let row_rect = |ui: &egui::Ui, bounds: egui::Rect| {
                    egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), (bounds.top() - 2.0)..=(bounds.bottom() + 2.0))
                };
                for (index, row) in self.rows.iter_mut().enumerate() {
                    let mut row_clicked = previous_rects.get(index).is_some_and(|rect| {
                        ui.interact(*rect, egui::Id::unique(("macro-row", index)), egui::Sense::click()).clicked()
                    });
                    let number = cell(ui, egui::RichText::new(format!("{}", index + 1)).weak().into());
                    let lanes = holds::paint_lanes(ui, &map, index);
                    row_clicked |= number.clicked() || lanes.clicked();
                    let mut bounds = number.rect.union(lanes.rect);
                    let action = match row {
                        Row::Key(action) => action,
                        Row::Wait(count) => {
                            let label = cell(ui, tr!("쉼", "Wait", "待ち").into());
                            row_clicked |= label.clicked();
                            bounds = bounds.union(label.rect);
                            let seconds = ui.add(
                                egui::DragValue::new(count)
                                    .range(1..=600)
                                    .speed(0.2)
                                    .custom_formatter(|units, _| wait_text(units as u16))
                                    .custom_parser(|text| {
                                        let number: String =
                                            text.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
                                        number.parse::<f64>().ok().map(|seconds| (seconds * 2.0).round())
                                    }),
                            );
                            wait_changed |= seconds.changed();
                            bounds = bounds.union(seconds.rect);
                            row_clicked |= cell(ui, "".into()).clicked();
                            if row_clicked {
                                clicked_row = Some(index);
                            }
                            new_rects.push(row_rect(ui, bounds));
                            ui.end_row();
                            continue;
                        }
                    };
                    let name = cell(ui, keys::label(action_key(action)).into());
                    row_clicked |= name.clicked();
                    bounds = bounds.union(name.rect);
                    // 눌렀다 뗌은 글자 없이 비워 두지만, 같은 자리를 눌러 바꿀 수 있다.
                    // 테두리는 마우스를 올렸을 때만 보인다. 누름과 뗌은 그 키의 막대 색으로 쓴다.
                    // 조합 키의 눌렀다 뗌 칸은 비어 보이면 누를 수 있다는 것을 모르므로 흐린 글로 알린다.
                    let mut text = match *action {
                        Action::Tap { key, .. } if is_modifier(key) => egui::RichText::new(tr!(
                            "클릭 시 분리",
                            "Click to split",
                            "クリックで分割"
                        ))
                        .weak(),
                        _ => egui::RichText::new(action_kind(action)),
                    };
                    if let Some(color) = map.edge_colors[index] {
                        text = text.color(color).strong();
                    }
                    let kind = egui::Button::new(text)
                        .frame_when_inactive(false)
                        .min_size(egui::vec2(ACTION_CELL_WIDTH, 0.0));
                    let hint = match *action {
                        Action::Tap { key, .. } if is_modifier(key) => tr!(
                            "누르면 누름과 뗌 두 줄로 나뉩니다. 사이에 넣을 키를 이어서 고르세요",
                            "Click to split into a Press row and a Release row, then pick the keys to go between them",
                            "押すと 押す行と離す行の 2 行に分かれます。間に入れるキーを続けて選んでください"
                        ),
                        Action::Press { key, .. } | Action::Release { key, .. } if is_modifier(key) => tr!(
                            "누르면 짝인 누름 줄과 뗌 줄을 다시 눌렀다 떼는 한 줄로 합칩니다",
                            "Click to merge this Press/Release pair back into one press-and-release row",
                            "押すと 対になる押す行と離す行を、押して離す 1 行に戻します"
                        ),
                        _ => tr!(
                            "누르면 누름 → 뗌 → 눌렀다 뗌 순서로 바뀝니다",
                            "Click to cycle Press → Release → press-and-release",
                            "押すと 押す → 離す → 押して離す の順に変わります"
                        ),
                    };
                    let kind = ui.add(kind).on_hover_text(hint);
                    if kind.clicked() {
                        cycled_row = Some(index);
                    }
                    bounds = bounds.union(kind.rect);
                    if with_delay {
                        let delay_cell = ui.horizontal(|ui| {
                            let delay = action_delay(action);
                            let response = ui.add(egui::DragValue::new(delay).range(0..=DELAY_MAX).speed(0.1));
                            delay_changed |= response.changed();
                            if *delay > 0 {
                                let (seconds, tenths) = (*delay / 10, *delay % 10);
                                ui.weak(tr!("{seconds}.{tenths}초", "{seconds}.{tenths} s", "{seconds}.{tenths} 秒"));
                            }
                        });
                        bounds = bounds.union(delay_cell.response.rect);
                    } else {
                        row_clicked |= cell(ui, "".into()).clicked();
                    }
                    if row_clicked {
                        clicked_row = Some(index);
                    }
                    new_rects.push(row_rect(ui, bounds));
                    ui.end_row();
                }
            });
            // 고른 줄에는 테두리를 두른다. 눌림 구간의 바탕색과 겹쳐도 골랐는지 알아볼 수 있게.
            // 가로는 줄 바탕색이 칠해지는 표의 폭에 맞춘다.
            let outline = egui::Stroke::new(1.5, ui.visuals().selection.stroke.color);
            let columns = grid_area.response.rect.x_range();
            for &index in &self.selection {
                if let Some(rect) = new_rects.get(index) {
                    let rect = egui::Rect::from_x_y_ranges(columns, rect.y_range());
                    ui.painter().rect_stroke(rect.shrink(0.5), 2.0, outline, egui::StrokeKind::Inside);
                }
            }
            // 빈 칸이라는 안내는 줄이 들어갈 자리(머리 줄 아래)에 둔다. 첫 줄이 들어가면 그 자리를 줄이 차지한다.
            if self.rows.is_empty() {
                ui.weak(tr!(
                    "비어 있습니다. 오른쪽에서 키를 고르거나 글자를 넣으세요.",
                    "Empty. Pick a key on the right or insert text.",
                    "空です。右でキーを選ぶか文字を入れてください。"
                ));
            }
            if self.continues {
                let next = self.slot_title(slot + 1);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.colored_label(
                        ui.visuals().hyperlink_color,
                        tr!(
                            "이 칸이 끝나면 다음 칸({next})을 이어서 재생합니다.",
                            "After this slot, {next} plays too.",
                            "このスロットの後に {next} も再生します。"
                        ),
                    );
                    if ui.small_button(tr!("빼기", "Remove", "外す")).clicked() {
                        self.set_continues(false);
                    }
                });
                if !self.slot_resumes(slot + 1) {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr!(
                            "{next} 이(가) \"앞 칸에서 이어서 시작\"이 아니어서 여기서 멈춥니다.",
                            "{next} is not set to \"Resume from previous\", so playback stops here.",
                            "{next} が「前のスロットから続ける」ではないため、ここで止まります。"
                        ),
                    );
                }
            }
        });
        self.row_rects = new_rects;
        if wait_changed {
            self.commit();
        }
        if let Some(row) = clicked_row {
            // 고른 줄을 다시 누르면 고르기를 푼다. 그러면 새 동작이 맨 뒤에 들어간다.
            self.click_row(row, modifiers.shift, modifiers.command || modifiers.ctrl);
        }
        if let Some(row) = cycled_row {
            self.cycle_action(row);
        }
        if delay_changed {
            self.commit();
        }
    }
}

fn clear_macro_text() -> String {
    tr!("모든 행 삭제", "Delete all rows", "すべての行を削除")
}

fn discard_text() -> String {
    tr!("수정 사항 폐기", "Discard changes", "変更を破棄")
}

fn discard_hint() -> String {
    tr!(
        "이 매크로를 키보드에 있는 내용으로 되돌립니다.",
        "Restores this macro to what is on the keyboard.",
        "このマクロをキーボードにある内容に戻します。"
    )
}

fn held_error_text(error: &quick::HeldError) -> String {
    match error {
        quick::HeldError::PressedTwice(key) => {
            let name = keys::label(*key);
            tr!("{name} 이(가) 이미 눌려 있습니다.", "{name} is already pressed.", "{name} はすでに押されています。")
        }
        quick::HeldError::NotPressed(key) => {
            let name = keys::label(*key);
            tr!("{name} 을(를) 누르지 않았는데 뗍니다.", "{name} is released without being pressed.", "{name} を押していないのに離します。")
        }
        quick::HeldError::HeldAtEnd(held) => {
            let names = held.iter().map(|key| keys::label(*key)).collect::<Vec<_>>().join(", ");
            tr!(
                "{names} 이(가) 눌린 채 끝납니다. 떼는 줄을 넣거나 다음 칸으로 이어지게 하세요.",
                "{names} is still pressed at the end. Add a release row or continue to the next slot.",
                "{names} が押されたまま終わります。離す行を入れるか、次のスロットに続けてください。"
            )
        }
    }
}

fn encode_error_text(error: &quick::EncodeError) -> String {
    match error {
        quick::EncodeError::TooLong { needed, max } => tr!(
            "{needed}바이트가 필요한데 칸은 {max}바이트입니다. 넘치는 부분은 다음 칸으로 이어 쓰세요.",
            "Needs {needed} bytes but a slot holds {max}. Continue the rest in the next slot.",
            "{needed} バイト必要ですが、スロットは {max} バイトです。残りは次のスロットに続けてください。"
        ),
        quick::EncodeError::SplitNonModifier(key) => {
            let name = keys::label(*key);
            tr!(
                "{name} 은(는) 조합 키가 아니어서, 쉼이나 이어 쓰기가 있는 칸에서는 누름과 뗌으로 나눌 수 없습니다.",
                "{name} is not a modifier, so it cannot be split into press and release in a slot with waits or chaining.",
                "{name} は修飾キーではないため、待ちや続き書きのあるスロットでは押す・離すに分けられません。"
            )
        }
        quick::EncodeError::EmptyWait => tr!("쉼은 0.5초 이상이어야 합니다.", "A wait must be at least 0.5 s.", "待ちは 0.5 秒以上にしてください。"),
        quick::EncodeError::BadKey(key) => tr!(
            "매크로에 쓸 수 없는 키 번호입니다: {key}",
            "Key number {key} cannot be used in a macro.",
            "マクロに使えないキー番号です: {key}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bm_core::layout::QUICK_MACRO_SIZE;

    fn tab(kind: MacroKind) -> MacroTab {
        let mut tab = MacroTab::new(kind);
        let size = tab.data_len();
        tab.set_device(None, Some(vec![0; size]));
        tab
    }

    /// 예전 12칸 배치의 영역. 1번 칸은 30키(두 칸 필요), 2번 칸은 2키.
    fn old_layout_region() -> Vec<u8> {
        let mut region = vec![0u8; custom_layout::REGION_SIZE];
        let long: Vec<macros::MacroStep> = (0..30u8)
            .flat_map(|i| [macros::MacroStep::press(4 + i % 26), macros::MacroStep::release(4 + i % 26)])
            .collect();
        let short = [macros::MacroStep::press(7), macros::MacroStep::release(7)];
        let v1 = custom_layout::V1;
        region[..v1.size].copy_from_slice(&macros::encode(MacroKind::Custom, &long, v1.size).unwrap());
        region[v1.size..2 * v1.size].copy_from_slice(&macros::encode(MacroKind::Custom, &short, v1.size).unwrap());
        region
    }

    #[test]
    fn a_2_1_0_keyboard_with_old_layout_macros_offers_conversion() {
        let mut tab = MacroTab::new(MacroKind::Custom);
        tab.set_custom_layout(custom_layout::V2);
        tab.set_device(None, Some(old_layout_region()));
        assert_eq!(tab.slot_count(), 20);
        assert!(tab.needs_conversion());

        let mut notes = Vec::new();
        tab.convert_to_v2(&mut notes);
        assert!(!tab.needs_conversion());
        assert_eq!(tab.take_key_moves(), Some(vec![(190, 191), (191, 0)]));
        assert!(notes.iter().all(|(_, is_error)| !is_error));
        assert!(custom_layout::has_v2_marker(&tab.upload_data()));
        assert!(tab.changed_slots().iter().all(|&slot| slot < 20));
        // 2번 매크로는 3번 칸(CST Mac3)에 있다.
        assert!(tab.select(2));
        assert_eq!(labels(&tab), ["D"]);
    }

    #[test]
    fn a_2_1_0_keyboard_with_no_macros_needs_no_conversion_but_uploads_the_marker() {
        let mut tab = MacroTab::new(MacroKind::Custom);
        tab.set_custom_layout(custom_layout::V2);
        tab.set_device(None, Some(vec![0xFF; custom_layout::REGION_SIZE]));
        assert!(!tab.needs_conversion());
        assert!(custom_layout::has_v2_marker(&tab.upload_data()));
        // 12칸 배치 키보드에는 표시를 적지 않는다.
        let old = tab_with_layout(custom_layout::V1);
        assert!(!custom_layout::has_v2_marker(&old.upload_data()));
    }

    #[test]
    fn a_2_1_0_keyboard_with_old_quick_macros_offers_conversion_to_16_slots() {
        // 예전 12칸 × 76바이트: 1번 칸은 70키(새 칸 두 개), 2번 칸은 1키.
        let mut region = vec![0u8; quick_layout::REGION_SIZE];
        region[0] = quick::HEAD_START;
        for i in 0..70 {
            region[1 + i] = 4 + (i % 26) as u8;
        }
        region[76..78].copy_from_slice(&[quick::HEAD_START, 7]);
        let mut tab = MacroTab::new(MacroKind::Quick);
        tab.set_new_format(true);
        tab.set_quick_layout(quick_layout::V2);
        tab.set_device(None, Some(region));
        assert_eq!((tab.slot_count(), tab.slot_size()), (16, 56));
        assert!(tab.needs_conversion());

        let mut notes = Vec::new();
        tab.convert_to_v2(&mut notes);
        assert!(!tab.needs_conversion());
        assert_eq!(tab.take_key_moves(), Some(vec![(202, 203), (203, 0)]));
        assert!(quick_layout::has_v2_marker(&tab.upload_data()));
        // 2번 매크로는 3번 칸에 있다. 고쳐서 다시 적어도 56바이트 칸이다.
        assert!(tab.select(2));
        assert_eq!(labels(&tab), ["D"]);
        tab.insert_key(5);
        assert!(tab.row_error.is_none(), "{:?}", tab.row_error);
        assert_eq!(&tab.slot_bytes(2)[..3], &[quick::HEAD_START, 7, 5]);
        assert_eq!(tab.slot_bytes(2).len(), 56);
    }

    fn tab_with_layout(layout: CustomLayout) -> MacroTab {
        let mut tab = MacroTab::new(MacroKind::Custom);
        tab.set_custom_layout(layout);
        tab.set_device(None, Some(vec![0; custom_layout::REGION_SIZE]));
        tab
    }

    fn labels(tab: &MacroTab) -> Vec<String> {
        tab.rows.iter().map(|row| row.to_string()).collect()
    }

    fn quick_tab_new_format() -> MacroTab {
        let mut tab = tab(MacroKind::Quick);
        tab.set_new_format(true);
        tab
    }

    #[test]
    fn selecting_a_slot_does_not_touch_its_bytes() {
        let mut tab = MacroTab::new(MacroKind::Custom);
        // 끝 표시 뒤에 예전 내용이 남아 있는 칸. 고르기만 해서는 그대로여야 한다.
        let mut data = vec![0u8; bm_core::layout::CUSTOM_MACRO_SIZE * bm_core::layout::CUSTOM_MACRO_COUNT];
        data[..6].copy_from_slice(&[4, 0x80, 4, 0, 0, 0]);
        data[40] = 0x55;
        tab.set_device(None, Some(data.clone()));

        assert!(tab.select(0));

        assert_eq!(labels(&tab), ["A"]);
        assert_eq!(tab.buffer.edited, data);
        assert!(!tab.has_edits());
    }

    #[test]
    fn keys_are_added_one_after_another_even_when_they_repeat() {
        let mut tab = tab(MacroKind::Quick);
        tab.select(2);

        tab.insert_key(4);
        tab.insert_key(4);
        tab.insert_key(5);

        assert_eq!(labels(&tab), ["A", "A", "B"]);
        assert_eq!(tab.slot_bytes(2)[..7], [4, 4, 4, 4, 5, 5, 0]);
        assert_eq!(tab.buffer.changed_chunks(QUICK_MACRO_SIZE), [2]);
    }

    #[test]
    fn a_new_key_goes_right_after_the_selected_row() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("ac").unwrap();
        tab.select_only(0);

        tab.insert_key(5);

        assert_eq!(labels(&tab), ["A", "B", "C"]);
        assert_eq!(tab.selection, [1]);
    }

    #[test]
    fn deleting_then_adding_keeps_the_position() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abc").unwrap();
        tab.select_only(1);

        tab.delete_selected_rows();
        tab.insert_key(7);

        // B 를 지운 자리의 다음 줄(C) 뒤에 들어간다.
        assert_eq!(labels(&tab), ["A", "C", "D"]);
    }

    #[test]
    fn rows_move_up_and_down() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abc").unwrap();
        tab.select_only(2);

        tab.move_selected_rows(true);
        assert_eq!(labels(&tab), ["A", "C", "B"]);
        tab.move_selected_rows(true);
        tab.move_selected_rows(true); // 맨 위에서는 더 올라가지 않는다
        assert_eq!(labels(&tab), ["C", "A", "B"]);
        tab.move_selected_rows(false);
        assert_eq!(labels(&tab), ["A", "C", "B"]);
    }

    #[test]
    fn shift_selects_a_range_and_ctrl_toggles_single_rows() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abcdef").unwrap();

        tab.click_row(1, false, false);
        tab.click_row(3, true, false);
        assert_eq!(tab.selection, [1, 2, 3]);
        tab.click_row(5, false, true);
        assert_eq!(tab.selection, [1, 2, 3, 5]);
        tab.click_row(2, false, true);
        assert_eq!(tab.selection, [1, 3, 5]);
        // 그냥 누르면 그 줄만, 한 번 더 누르면 고르기를 푼다.
        tab.click_row(4, false, false);
        assert_eq!(tab.selection, [4]);
        tab.click_row(4, false, false);
        assert!(tab.selection.is_empty());
    }

    /// 편집 화면을 egui 로 한 화면 그린다. 창 없이 돈다.
    fn draw(ctx: &egui::Context, tab: &mut MacroTab, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            events,
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            let mut notes = Vec::new();
            tab.editor(ui, &mut notes);
        });
        output.drop_without_applying_deltas();
    }

    /// 그 자리를 마우스로 한 번 누른다.
    fn click_at(ctx: &egui::Context, tab: &mut MacroTab, pos: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        draw(ctx, tab, vec![egui::Event::PointerMoved(pos)]);
        draw(ctx, tab, vec![button(true)]);
        draw(ctx, tab, vec![button(false)]);
    }

    #[test]
    fn clicking_empty_space_in_a_row_selects_that_row() {
        let ctx = egui::Context::default();
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abc").unwrap();
        tab.clear_selection();
        draw(&ctx, &mut tab, Vec::new());
        draw(&ctx, &mut tab, Vec::new());
        assert_eq!(tab.row_rects.len(), 3);

        // 마지막 칸보다 오른쪽의 빈 곳. 위젯이 없는 자리다.
        let rect = tab.row_rects[1];
        click_at(&ctx, &mut tab, egui::pos2(rect.right() - 4.0, rect.center().y));
        assert_eq!(tab.selection, [1]);

        // 줄과 줄 사이 경계 바로 위쪽도 위 줄로 잡힌다.
        let rect = tab.row_rects[2];
        click_at(&ctx, &mut tab, egui::pos2(rect.right() - 4.0, rect.top() + 1.0));
        assert_eq!(tab.selection, [2]);
    }

    /// 화면을 두 번 그려(줄 자리는 지난 화면에서 재므로) 첫 줄의 위쪽 끝을 돌려준다.
    fn first_row_top(ctx: &egui::Context, tab: &mut MacroTab) -> f32 {
        draw(ctx, tab, Vec::new());
        draw(ctx, tab, Vec::new());
        tab.row_rects[0].top()
    }

    #[test]
    fn rows_stay_put_when_a_warning_or_banner_comes_and_goes() {
        let ctx = egui::Context::default();
        let mut tab = custom_tab_with_chain();
        tab.select(1);
        tab.insert_text("abc").unwrap();
        let before = first_row_top(&ctx, &mut tab);

        // 반영하지 못하는 내용(A 누름만 있음)이 되면 경고가 생긴다.
        tab.cycle_action(0);
        assert!(tab.row_error.is_some());
        assert_eq!(first_row_top(&ctx, &mut tab), before, "경고가 생기자 줄이 밀렸다");

        // 고치면 경고가 사라진다.
        tab.cycle_action(0);
        tab.cycle_action(0);
        assert!(tab.row_error.is_none());
        assert_eq!(first_row_top(&ctx, &mut tab), before, "경고가 사라지자 줄이 올라왔다");

        // "앞 칸에서 이어서 시작"을 켜고 꺼도 그대로다.
        tab.set_resume(true);
        assert_eq!(first_row_top(&ctx, &mut tab), before, "이어짐 줄이 생기자 줄이 밀렸다");
        tab.set_resume(false);
        assert_eq!(first_row_top(&ctx, &mut tab), before);
    }

    #[test]
    fn the_first_row_lands_where_the_empty_hint_was_without_moving_the_header() {
        let ctx = egui::Context::default();
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        draw(&ctx, &mut tab, Vec::new());
        tab.insert_key(4);
        let first = first_row_top(&ctx, &mut tab);
        tab.insert_key(5);
        assert_eq!(first_row_top(&ctx, &mut tab), first);
    }

    #[test]
    fn the_action_cell_still_gets_its_own_click() {
        let ctx = egui::Context::default();
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abc").unwrap();
        draw(&ctx, &mut tab, Vec::new());
        draw(&ctx, &mut tab, Vec::new());

        // 줄을 왼쪽부터 훑으며 누른다. 동작 칸 자리에서는 줄 고르기가 아니라 누름으로 바뀌어야 한다.
        let rect = tab.row_rects[1];
        let mut x = rect.left() + 2.0;
        while x < rect.right() && matches!(tab.rows[1], Row::Key(Action::Tap { .. })) {
            click_at(&ctx, &mut tab, egui::pos2(x, rect.center().y));
            x += 6.0;
        }
        assert!(matches!(tab.rows[1], Row::Key(Action::Press { .. })), "동작 칸이 클릭을 받지 못했다");
    }

    #[test]
    fn selected_rows_move_and_delete_together() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abcdef").unwrap();
        tab.click_row(1, false, false);
        tab.click_row(3, false, true); // B, D

        tab.move_selected_rows(false);
        assert_eq!(labels(&tab), ["A", "C", "B", "E", "D", "F"]);
        assert_eq!(tab.selection, [2, 4]);
        tab.move_selected_rows(true);
        tab.move_selected_rows(true);
        assert_eq!(labels(&tab), ["B", "A", "D", "C", "E", "F"]);
        tab.move_selected_rows(true); // B 가 맨 위라 더 올라가지 않는다
        assert_eq!(labels(&tab), ["B", "A", "D", "C", "E", "F"]);

        tab.delete_selected_rows();
        assert_eq!(labels(&tab), ["A", "C", "E", "F"]);
        assert_eq!(tab.selection, [0]);
    }

    #[test]
    fn a_key_left_held_is_not_written_and_blocks_leaving_the_slot() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_key(4);
        assert!(tab.row_error.is_none());
        let last_valid = tab.slot_bytes(0).to_vec();

        // 동작 칸을 한 번 누르면 누름이 된다. 뗌이 없어 반영하지 않고, 바이트는 마지막으로 맞았던 그대로다.
        tab.cycle_action(0);

        assert!(tab.row_error.is_some());
        assert_eq!(tab.slot_bytes(0), last_valid);
        assert!(!tab.select(1));
        assert!(tab.has_edits());

        // 뗌 줄을 더하면 형식이 맞아 반영된다.
        tab.insert_key(4);
        tab.cycle_action(1);
        tab.cycle_action(1);
        assert_eq!(labels(&tab).len(), 2);
        assert!(tab.row_error.is_none());
        assert_ne!(tab.slot_bytes(0)[0], 0);
        assert!(tab.select(1));
    }

    #[test]
    fn the_action_cell_cycles_and_keeps_key_and_delay() {
        let tap = Action::Tap { key: 4, delay: 3 };

        let press = next_action(tap);
        let release = next_action(press);

        assert_eq!(press, Action::Press { key: 4, delay: 3 });
        assert_eq!(release, Action::Release { key: 4, delay: 3 });
        assert_eq!(next_action(release), tap);
    }

    #[test]
    fn a_modifier_tap_splits_into_press_and_release() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_key(keys::LSHIFT);
        let Row::Key(action) = &mut tab.rows[0] else { panic!("키 줄이어야 한다") };
        *action_delay(action) = 7;

        tab.cycle_action(0);

        // 쉬는 시간은 뗌 쪽에 남고, 누름 줄이 골라져 있어 다음 키는 그 사이에 들어간다.
        assert_eq!(
            tab.rows,
            [
                Row::Key(Action::Press { key: keys::LSHIFT, delay: 0 }),
                Row::Key(Action::Release { key: keys::LSHIFT, delay: 7 }),
            ]
        );
        assert_eq!(tab.selection, [0]);
        assert!(tab.row_error.is_none());
        tab.insert_key(4);
        assert_eq!(labels(&tab), ["LShift [down]", "A", "LShift [up] +0.7s"]);

        // 나뉜 누름 줄을 다시 누르면 짝과 한 줄로 합친다. 쉬는 시간은 뗌 쪽 것, 사이의 키는 뒤에 남는다.
        tab.cycle_action(0);
        assert_eq!(labels(&tab), ["LShift +0.7s", "A"]);
        assert_eq!(tab.selection, [0]);
        assert!(tab.row_error.is_none());
    }

    #[test]
    fn a_split_modifier_merges_from_its_release_row_too() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_key(keys::LSHIFT);
        tab.cycle_action(0); // Shift 누름, Shift 뗌
        tab.insert_key(6); // 사이에 C
        assert_eq!(labels(&tab), ["LShift [down]", "C", "LShift [up]"]);

        tab.cycle_action(2);
        assert_eq!(labels(&tab), ["LShift", "C"]);
        assert_eq!(tab.selection, [0]);
    }

    #[test]
    fn merging_skips_an_inner_pair_of_the_same_modifier() {
        let mut tab = tab(MacroKind::Custom);
        let (down, up) = (
            Row::Key(Action::Press { key: keys::LSHIFT, delay: 0 }),
            Row::Key(Action::Release { key: keys::LSHIFT, delay: 0 }),
        );
        tab.rows = vec![down.clone(), down.clone(), up.clone(), up.clone()];
        assert_eq!(find_partner(&tab.rows, 0, keys::LSHIFT, true), Some(3));
        assert_eq!(find_partner(&tab.rows, 2, keys::LSHIFT, false), Some(1));
        // 짝이 없는 누름은 그 줄만 눌렀다 떼는 줄이 된다.
        tab.rows = vec![down];
        assert_eq!(tab.merge_modifier(0), 0);
        assert_eq!(tab.rows, [Row::Key(Action::Tap { key: keys::LSHIFT, delay: 0 })]);
    }

    #[test]
    fn other_keys_still_cycle_in_place() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_key(4);
        tab.cycle_action(0);
        assert_eq!(tab.rows, [Row::Key(Action::Press { key: 4, delay: 0 })]);
    }

    fn custom_tab_with_chain() -> MacroTab {
        let mut tab = tab(MacroKind::Custom);
        tab.set_new_format(true);
        tab
    }

    #[test]
    fn custom_macros_chain_two_slots_with_a_held_modifier() {
        let mut tab = custom_tab_with_chain();
        tab.select(0);
        tab.insert_key(keys::LSHIFT);
        tab.cycle_action(0);
        tab.select_only(1);
        tab.delete_selected_rows(); // Shift 누름만 남긴다
        tab.insert_key(4);
        assert!(tab.row_error.is_some(), "이어지지 않으면 눌린 채 끝나서 안 된다");
        tab.set_continues(true);
        assert!(tab.row_error.is_none(), "{:?}", tab.row_error);
        assert_eq!(tab.slot_bytes(0)[..8], [keys::LSHIFT, 0x80, 4, 0x80, 4, 0, quick::NEXT, 0]);

        tab.select(1);
        tab.set_resume(true);
        tab.insert_key(keys::LSHIFT);
        tab.cycle_action(0);
        tab.select_only(0);
        tab.delete_selected_rows(); // Shift 뗌만 남긴다
        assert!(tab.row_error.is_none(), "{:?}", tab.row_error);
        assert_eq!(tab.slot_bytes(1)[..6], [quick::HEAD_CONTINUE, 0, keys::LSHIFT, 0, 0, 0]);

        // 다시 고르면 앞 칸에서 눌린 키를 셈에 넣어 뗌으로 읽는다.
        tab.select(0);
        assert!(tab.continues && !tab.resume);
        tab.select(1);
        assert!(tab.resume && !tab.continues);
        assert_eq!(tab.rows, [Row::Key(Action::Release { key: keys::LSHIFT, delay: 0 })]);
        assert!(tab.slot_resumes(1));
        assert!(macros::uses_custom_chain(&tab.buffer.edited));
    }

    #[test]
    fn custom_chain_needs_new_firmware_and_stays_inside_the_slots() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(3);
        tab.insert_key(4);
        tab.set_continues(true);
        assert!(!tab.continues, "2.0.0 보다 낮은 펌웨어면 켜지 않는다");

        let mut tab = custom_tab_with_chain();
        tab.select(0);
        tab.insert_key(4);
        tab.set_resume(true);
        assert!(tab.row_error.is_some());
        tab.set_resume(false);
        tab.select(11);
        tab.insert_key(4);
        tab.set_continues(true);
        assert!(tab.row_error.is_some());
    }

    #[test]
    fn picked_keys_always_go_in_as_taps() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);

        tab.insert_key(keys::LSHIFT);

        assert_eq!(tab.rows, [Row::Key(Action::Tap { key: keys::LSHIFT, delay: 0 })]);
    }

    #[test]
    fn too_many_keys_are_refused_with_a_reason() {
        let mut tab = tab(MacroKind::Quick);
        tab.select(0);

        // 한 칸은 76바이트, 눌렀다 뗌 하나가 2바이트다.
        let result = tab.insert_text(&"a".repeat(39));

        assert!(result.is_ok());
        assert!(tab.row_error.is_some());
        assert!(tab.slot_bytes(0).iter().all(|&byte| byte == 0));
    }

    #[test]
    fn reverting_a_slot_brings_back_the_keyboard_content() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(3);
        tab.insert_text("hello").unwrap();
        assert!(tab.has_edits());

        tab.revert_slot();

        assert!(!tab.has_edits());
        assert!(tab.rows.is_empty());
    }

    #[test]
    fn delay_is_kept_for_custom_macros() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_key(4);
        let Row::Key(action) = &mut tab.rows[0] else { panic!("키 줄이어야 한다") };
        *action_delay(action) = 15;
        tab.commit();

        // 누름(0x80 은 누름 표시), 그다음 1.5초 쉬는 뗌
        assert_eq!(tab.slot_bytes(0)[..5], [4, 0x80, 4, 15, 0]);
        tab.reload_rows();
        assert_eq!(labels(&tab), ["A +1.5s"]);
    }

    #[test]
    fn new_format_slots_are_read_only_but_can_be_cleared() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * QUICK_MACRO_COUNT];
        data[QUICK_MACRO_SIZE * 2..QUICK_MACRO_SIZE * 2 + 4].copy_from_slice(&[quick::HEAD_START, 4, 0xC1, 5]);
        let mut tab = MacroTab::new(MacroKind::Quick);
        tab.set_device(None, Some(data.clone()));
        tab.select(2);

        assert!(tab.selected_is_read_only());
        tab.insert_key(6);
        assert_eq!(tab.buffer.edited, data);

        tab.clear_slot();
        assert!(!tab.selected_is_read_only());
        assert!(tab.slot_bytes(2).iter().all(|&byte| byte == 0));
        assert_eq!(tab.buffer.changed_chunks(QUICK_MACRO_SIZE), [2]);
    }

    #[test]
    fn new_format_slots_are_editable_when_the_firmware_knows_the_format() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * QUICK_MACRO_COUNT];
        data[QUICK_MACRO_SIZE * 2..QUICK_MACRO_SIZE * 2 + 4].copy_from_slice(&[quick::HEAD_START, 4, 0xC1, 5]);
        let mut tab = MacroTab::new(MacroKind::Quick);
        tab.set_new_format(true);
        tab.set_device(None, Some(data));
        tab.select(2);

        assert!(!tab.selected_is_read_only());
        assert_eq!(tab.rows, [Row::Key(Action::Tap { key: 4, delay: 0 }), Row::Wait(2), Row::Key(Action::Tap { key: 5, delay: 0 })]);
        tab.insert_key(6);
        assert_eq!(tab.slot_bytes(2)[..6], [quick::HEAD_START, 4, 0xC1, 5, 6, 0]);
    }

    #[test]
    fn waits_go_in_and_grow_by_half_a_second() {
        let mut tab = quick_tab_new_format();
        tab.select(0);
        tab.insert_key(4);
        tab.insert_wait();
        tab.insert_wait();
        tab.insert_key(5);

        assert_eq!(labels(&tab), ["A", "wait 2", "B"]);
        assert_eq!(tab.slot_bytes(0)[..5], [quick::HEAD_START, 4, 0xC1, 5, 0]);
    }

    #[test]
    fn resume_and_continue_chain_two_slots() {
        let mut tab = quick_tab_new_format();
        tab.select(0);
        tab.insert_key(keys::LSHIFT);
        tab.cycle_action(0); // 누름과 뗌 두 줄로 나뉜다. 뗌은 다음 칸에서 하도록 지운다.
        tab.select_only(1);
        tab.delete_selected_rows();
        assert!(tab.row_error.is_some(), "이어지지 않으면 눌린 채 끝나서 안 된다");
        tab.set_continues(true);
        assert!(tab.row_error.is_none());
        assert_eq!(tab.slot_bytes(0)[..4], [quick::HEAD_START, keys::LSHIFT, quick::NEXT, 0]);

        tab.select(1);
        tab.set_resume(true);
        tab.insert_key(keys::LSHIFT);
        tab.cycle_action(0);
        tab.select_only(0);
        tab.delete_selected_rows(); // 누름 줄을 지우고 뗌만 남긴다
        assert!(tab.row_error.is_none(), "{:?}", tab.row_error);
        assert_eq!(tab.slot_bytes(1)[..3], [quick::HEAD_CONTINUE, keys::LSHIFT, 0]);

        // 다시 고르면 앞 칸에서 눌린 키를 셈에 넣어 뗌으로 읽는다.
        tab.select(0);
        tab.select(1);
        assert_eq!(tab.rows, [Row::Key(Action::Release { key: keys::LSHIFT, delay: 0 })]);
        assert!(tab.resume);
    }

    #[test]
    fn the_first_and_last_slots_cannot_chain_outwards() {
        let mut tab = quick_tab_new_format();
        tab.select(0);
        tab.insert_key(4);
        tab.set_resume(true);
        assert!(tab.row_error.is_some());
        tab.set_resume(false);
        tab.select(11);
        tab.insert_key(4);
        tab.set_continues(true);
        assert!(tab.row_error.is_some());
    }

    #[test]
    fn split_normal_keys_fall_back_to_the_old_format_only_without_extras() {
        let mut tab = quick_tab_new_format();
        tab.select(0);
        tab.insert_key(4);
        tab.cycle_action(0); // A 누름
        tab.insert_key(4);
        tab.cycle_action(1);
        tab.cycle_action(1); // A 뗌
        assert!(tab.row_error.is_none());
        assert_ne!(tab.slot_bytes(0)[0], quick::HEAD_START, "예전 형식으로 적는다");

        tab.insert_wait();
        assert!(tab.row_error.is_some(), "쉼이 있으면 새 형식이어야 하는데 A 를 나눌 수 없다");
    }

    #[test]
    fn clearing_a_new_format_slot_empties_it() {
        let mut tab = quick_tab_new_format();
        tab.select(3);
        tab.insert_key(4);
        tab.set_continues(true);
        tab.clear_slot();
        assert!(!tab.continues);
        assert!(tab.slot_bytes(3).iter().all(|&byte| byte == 0));
    }

    #[test]
    fn custom_macros_are_never_read_only() {
        let mut tab = tab(MacroKind::Custom);
        tab.buffer.edited[0] = quick::HEAD_START;
        tab.select(0);
        assert!(!tab.selected_is_read_only());
    }

    #[test]
    fn upload_jobs_go_to_the_right_place() {
        assert!(matches!(
            tab(MacroKind::Custom).upload_job("p"),
            Job::UploadFlash { region: Region::CustomMacro, data, .. } if data.len() == 2016
        ));
        assert!(matches!(
            tab(MacroKind::Quick).upload_job("p"),
            Job::UploadQuickMacros { data, .. } if data.len() == 912
        ));
    }
}

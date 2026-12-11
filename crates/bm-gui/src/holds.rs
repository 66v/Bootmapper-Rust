//! 매크로 줄에서 키가 눌려 있는 구간을 색으로 보여 준다.
//!
//! 누름 줄부터 같은 키의 뗌 줄까지가 그 키가 눌려 있는 구간이다. 키마다 색을 하나 정하고,
//! 줄 왼쪽에 그 색의 세로 막대(레인)를 누름 줄에서 뗌 줄까지 이어 그린다. 두 키가 겹쳐
//! 눌려 있으면 막대가 나란히 서므로, 어느 키가 언제 눌리고 떼지는지 한눈에 보인다.
//! 줄 배경도 칠한다. 키 하나가 눌린 줄은 그 키의 색, 둘 이상이 겹친 줄은 그 색들을 섞은
//! 색이다.
//!
//! 예전 클라이언트는 눌려 있는 줄을 붉은색 한 가지로 칠했다. 키가 둘 이상 겹치면 어느 키인지
//! 알 수 없어서 키마다 색을 나눴다.

use eframe::egui::{self, Color32};

/// 줄 하나가 키를 누르는지, 떼는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Press(u8),
    Release(u8),
    /// 눌렀다 뗌, 쉼처럼 눌린 상태를 바꾸지 않는 줄.
    Other,
}

/// 막대가 그 줄에서 어떻게 지나가는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    /// 누름 줄. 줄 가운데에서 시작해 아래로 이어진다.
    Start,
    /// 눌린 채 지나가는 줄.
    Middle,
    /// 뗌 줄. 위에서 내려와 줄 가운데에서 끝난다.
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub lane: usize,
    pub color: Color32,
    pub segment: Segment,
}

/// 줄마다 그릴 막대와 배경색.
#[derive(Debug, Default)]
pub struct HoldMap {
    /// 동시에 쓰는 레인의 최대 수. 막대 칸의 너비가 된다.
    pub lanes: usize,
    pub rows: Vec<Vec<Bar>>,
    pub tints: Vec<Option<Color32>>,
    /// 줄마다, 그 줄이 누르거나 떼는 키의 색. 동작 칸의 글자를 같은 색으로 쓴다.
    pub edge_colors: Vec<Option<Color32>>,
}

/// 키마다 돌아가며 쓰는 색. 밝은 화면과 어두운 화면에서 모두 구별되는 것으로 골랐다.
const PALETTE: [Color32; 6] = [
    Color32::from_rgb(0x3B, 0x82, 0xF6), // 파랑
    Color32::from_rgb(0xF5, 0x9E, 0x0B), // 주황
    Color32::from_rgb(0x10, 0xB9, 0x81), // 초록
    Color32::from_rgb(0xA8, 0x55, 0xF7), // 보라
    Color32::from_rgb(0xEC, 0x48, 0x99), // 분홍
    Color32::from_rgb(0x06, 0xB6, 0xD4), // 하늘
];

/// 레인 하나의 너비와 그 안의 막대 너비.
const LANE_WIDTH: f32 = 7.0;
const BAR_WIDTH: f32 = 4.0;

/// 키가 하나 눌린 줄의 배경 진하기, 둘 이상 겹친 줄의 배경 진하기.
const TINT_ONE: f32 = 0.16;
const TINT_MANY: f32 = 0.28;

/// 줄들의 누름과 뗌을 보고 막대와 배경색을 정한다.
///
/// 뗌이 없이 끝나는 누름은 마지막 줄까지 막대를 잇는다. 누름이 없는 뗌과, 이미 눌린 키를
/// 다시 누르는 줄은 구간을 바꾸지 않는다.
pub fn build(edges: &[Edge]) -> HoldMap {
    let mut map = HoldMap {
        lanes: 0,
        rows: vec![Vec::new(); edges.len()],
        tints: vec![None; edges.len()],
        edge_colors: vec![None; edges.len()],
    };
    // 지금 눌려 있는 키: (키, 레인, 색)
    let mut held: Vec<(u8, usize, Color32)> = Vec::new();
    // 키마다 처음 눌린 차례로 색을 정한다. 같은 키는 다시 눌려도 같은 색이다.
    let mut key_colors: Vec<(u8, Color32)> = Vec::new();

    for (row, edge) in edges.iter().enumerate() {
        let mut bars = Vec::new();
        match *edge {
            Edge::Press(key) if !held.iter().any(|(held_key, _, _)| *held_key == key) => {
                let color = match key_colors.iter().find(|(known, _)| *known == key) {
                    Some((_, color)) => *color,
                    None => {
                        let color = PALETTE[key_colors.len() % PALETTE.len()];
                        key_colors.push((key, color));
                        color
                    }
                };
                let lane = (0..).find(|lane| !held.iter().any(|(_, used, _)| used == lane)).unwrap_or(0);
                for (_, held_lane, held_color) in &held {
                    bars.push(Bar { lane: *held_lane, color: *held_color, segment: Segment::Middle });
                }
                bars.push(Bar { lane, color, segment: Segment::Start });
                held.push((key, lane, color));
                map.edge_colors[row] = Some(color);
            }
            Edge::Release(key) if held.iter().any(|(held_key, _, _)| *held_key == key) => {
                for (held_key, lane, color) in &held {
                    let segment = if *held_key == key { Segment::End } else { Segment::Middle };
                    bars.push(Bar { lane: *lane, color: *color, segment });
                }
                let position = held.iter().position(|(held_key, _, _)| *held_key == key).unwrap_or(0);
                map.edge_colors[row] = Some(held[position].2);
                held.remove(position);
            }
            _ => {
                for (_, lane, color) in &held {
                    bars.push(Bar { lane: *lane, color: *color, segment: Segment::Middle });
                }
            }
        }
        map.lanes = map.lanes.max(bars.iter().map(|bar| bar.lane + 1).max().unwrap_or(0));
        map.tints[row] = tint(&bars);
        map.rows[row] = bars;
    }
    map
}

/// 그 줄에서 눌려 있는 키들의 색으로 배경색을 만든다.
fn tint(bars: &[Bar]) -> Option<Color32> {
    match bars {
        [] => None,
        [bar] => Some(bar.color.gamma_multiply(TINT_ONE)),
        many => {
            let count = many.len() as u32;
            let sum = |channel: fn(&Color32) -> u8| {
                (many.iter().map(|bar| u32::from(channel(&bar.color))).sum::<u32>() / count) as u8
            };
            let mixed = Color32::from_rgb(sum(Color32::r), sum(Color32::g), sum(Color32::b));
            Some(mixed.gamma_multiply(TINT_MANY))
        }
    }
}

/// 표의 한 칸에 그 줄의 막대들을 그린다. 막대 칸은 줄마다 같은 너비를 차지한다.
/// 돌려주는 값은 막대 자리의 응답이다. 누르면 그 줄을 고르는 데 쓴다.
pub fn paint_lanes(ui: &mut egui::Ui, map: &HoldMap, row: usize) -> egui::Response {
    let width = LANE_WIDTH * map.lanes as f32;
    let height = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let Some(bars) = map.rows.get(row) else {
        return response;
    };
    // 줄 사이 간격까지 칠해야 위아래 줄의 막대가 끊기지 않고 이어진다.
    let gap = ui.spacing().item_spacing.y.max(4.0) / 2.0 + 1.0;
    for bar in bars {
        let left = rect.left() + LANE_WIDTH * bar.lane as f32 + (LANE_WIDTH - BAR_WIDTH) / 2.0;
        let (top, bottom) = match bar.segment {
            Segment::Start => (rect.center().y, rect.bottom() + gap),
            Segment::Middle => (rect.top() - gap, rect.bottom() + gap),
            Segment::End => (rect.top() - gap, rect.center().y),
        };
        let bar_rect = egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(left + BAR_WIDTH, bottom));
        ui.painter().rect_filled(bar_rect, 1.0, bar.color);
        // 누름과 뗌 자리에는 둥근 점을 찍어 구간의 끝을 알린다.
        if bar.segment != Segment::Middle {
            ui.painter().circle_filled(egui::pos2(left + BAR_WIDTH / 2.0, rect.center().y), BAR_WIDTH * 0.9, bar.color);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: u8 = 104;
    const CTRL: u8 = 103;
    const A: u8 = 4;

    fn segments(map: &HoldMap, row: usize) -> Vec<(usize, Segment)> {
        map.rows[row].iter().map(|bar| (bar.lane, bar.segment)).collect()
    }

    #[test]
    fn a_single_hold_runs_from_press_to_release() {
        let map = build(&[Edge::Press(SHIFT), Edge::Other, Edge::Release(SHIFT), Edge::Other]);

        assert_eq!(map.lanes, 1);
        assert_eq!(segments(&map, 0), [(0, Segment::Start)]);
        assert_eq!(segments(&map, 1), [(0, Segment::Middle)]);
        assert_eq!(segments(&map, 2), [(0, Segment::End)]);
        assert!(segments(&map, 3).is_empty());
        assert!(map.tints[..3].iter().all(Option::is_some));
        assert_eq!(map.tints[3], None);
        assert_eq!(map.edge_colors[0], map.edge_colors[2]);
    }

    #[test]
    fn overlapping_holds_get_their_own_lane_and_color() {
        // Ctrl 누름, Shift 누름, A, Shift 뗌, Ctrl 뗌
        let map = build(&[
            Edge::Press(CTRL),
            Edge::Press(SHIFT),
            Edge::Other,
            Edge::Release(SHIFT),
            Edge::Release(CTRL),
        ]);

        assert_eq!(map.lanes, 2);
        assert_eq!(segments(&map, 2), [(0, Segment::Middle), (1, Segment::Middle)]);
        assert_eq!(segments(&map, 3), [(0, Segment::Middle), (1, Segment::End)]);
        assert_eq!(segments(&map, 4), [(0, Segment::End)]);
        assert_ne!(map.edge_colors[0], map.edge_colors[1]);
        // 둘이 겹친 줄은 하나만 눌린 줄과 다른 색이다.
        assert_ne!(map.tints[2], map.tints[0]);
        assert_ne!(map.tints[2], map.tints[4]);
    }

    #[test]
    fn a_freed_lane_is_used_again() {
        let map = build(&[
            Edge::Press(CTRL),
            Edge::Release(CTRL),
            Edge::Press(SHIFT),
            Edge::Release(SHIFT),
        ]);

        assert_eq!(map.lanes, 1);
        assert_eq!(segments(&map, 2), [(0, Segment::Start)]);
        // 키가 다르면 같은 레인이어도 색이 다르다.
        assert_ne!(map.edge_colors[0], map.edge_colors[2]);
    }

    #[test]
    fn the_same_key_keeps_its_color() {
        let map = build(&[
            Edge::Press(SHIFT),
            Edge::Release(SHIFT),
            Edge::Press(CTRL),
            Edge::Release(CTRL),
            Edge::Press(SHIFT),
            Edge::Release(SHIFT),
        ]);

        assert_eq!(map.edge_colors[0], map.edge_colors[4]);
    }

    #[test]
    fn a_press_without_release_runs_to_the_last_row() {
        let map = build(&[Edge::Press(SHIFT), Edge::Other, Edge::Other]);

        assert_eq!(segments(&map, 2), [(0, Segment::Middle)]);
    }

    #[test]
    fn stray_releases_and_repeated_presses_do_not_open_new_holds() {
        let map = build(&[Edge::Release(A), Edge::Press(SHIFT), Edge::Press(SHIFT), Edge::Release(SHIFT)]);

        assert!(segments(&map, 0).is_empty());
        assert_eq!(map.edge_colors[0], None);
        assert_eq!(map.lanes, 1);
        assert_eq!(segments(&map, 2), [(0, Segment::Middle)]);
        assert_eq!(map.edge_colors[2], None);
        assert_eq!(segments(&map, 3), [(0, Segment::End)]);
    }
}

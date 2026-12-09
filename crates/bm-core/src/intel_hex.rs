//! Intel HEX 읽기와 쓰기.
//!
//! 예전 클라이언트는 줄바꿈이 CRLF 인 파일만 읽었고 체크섬과 주소를 보지 않았다.
//! 여기서는 줄바꿈 종류에 관계없이 읽고, 레코드마다 길이와 체크섬을 검사하고,
//! 데이터를 레코드에 적힌 주소에 놓는다.

use std::fmt;

/// 연속한 주소에 놓인 데이터 한 덩어리.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub address: u32,
    pub data: Vec<u8>,
}

impl Segment {
    /// 이 덩어리가 끝난 바로 다음 주소.
    pub fn end(&self) -> u32 {
        self.address + self.data.len() as u32
    }
}

/// HEX 파일을 읽지 못한 이유. `line` 은 1부터 센다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HexError {
    /// 줄이 `:` 로 시작하지 않는다.
    MissingColon { line: usize },
    /// 16진수가 아닌 글자가 있거나 글자 수가 홀수다.
    InvalidDigit { line: usize },
    /// 레코드가 최소 길이(5바이트)보다 짧다.
    TooShort { line: usize },
    /// 길이 칸의 값과 실제 데이터 길이가 다르다.
    LengthMismatch { line: usize },
    /// 체크섬이 맞지 않는다.
    BadChecksum { line: usize },
    /// 지원하지 않는 레코드 종류다.
    UnknownRecordType { line: usize, record_type: u8 },
    /// 서로 다른 레코드가 같은 주소에 데이터를 놓는다.
    Overlap { address: u32 },
}

impl fmt::Display for HexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HexError::MissingColon { line } => write!(f, "{line}번째 줄이 ':' 로 시작하지 않습니다"),
            HexError::InvalidDigit { line } => write!(f, "{line}번째 줄에 16진수가 아닌 글자가 있습니다"),
            HexError::TooShort { line } => write!(f, "{line}번째 줄이 너무 짧습니다"),
            HexError::LengthMismatch { line } => write!(f, "{line}번째 줄의 길이 값이 데이터와 다릅니다"),
            HexError::BadChecksum { line } => write!(f, "{line}번째 줄의 체크섬이 맞지 않습니다"),
            HexError::UnknownRecordType { line, record_type } => {
                write!(f, "{line}번째 줄의 레코드 종류 {record_type:02X} 는 지원하지 않습니다")
            }
            HexError::Overlap { address } => write!(f, "주소 0x{address:04X} 에 데이터가 겹칩니다"),
        }
    }
}

impl std::error::Error for HexError {}

const RECORD_DATA: u8 = 0x00;
const RECORD_EOF: u8 = 0x01;
const RECORD_EXTENDED_SEGMENT: u8 = 0x02;
const RECORD_START_SEGMENT: u8 = 0x03;
const RECORD_EXTENDED_LINEAR: u8 = 0x04;
const RECORD_START_LINEAR: u8 = 0x05;

fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => None,
    }
}

fn decode_bytes(text: &str, line: usize) -> Result<Vec<u8>, HexError> {
    let digits = text.as_bytes();
    if digits.len() % 2 != 0 {
        return Err(HexError::InvalidDigit { line });
    }
    digits
        .chunks(2)
        .map(|pair| match (hex_value(pair[0]), hex_value(pair[1])) {
            (Some(high), Some(low)) => Ok(high << 4 | low),
            _ => Err(HexError::InvalidDigit { line }),
        })
        .collect()
}

/// HEX 글을 읽어 주소 순으로 정렬한 덩어리 목록을 돌려준다. 맞닿은 레코드는 하나로 합친다.
///
/// 끝 레코드(`:00000001FF`)가 없어도 읽는다. 예전 클라이언트가 저장한 파일에는 없다.
pub fn parse(text: &str) -> Result<Vec<Segment>, HexError> {
    let mut base: u32 = 0;
    let mut records: Vec<Segment> = Vec::new();

    for (index, raw_line) in text.lines().enumerate() {
        let line = index + 1;
        // lines() 는 "\n" 과 "\r\n" 을 처리한다. "\r" 만 쓰는 파일은 아래에서 따로 나눈다.
        for part in raw_line.split('\r') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let Some(body) = part.strip_prefix(':') else {
                return Err(HexError::MissingColon { line });
            };
            let bytes = decode_bytes(body, line)?;
            if bytes.len() < 5 {
                return Err(HexError::TooShort { line });
            }
            let count = bytes[0] as usize;
            if bytes.len() != count + 5 {
                return Err(HexError::LengthMismatch { line });
            }
            let sum = bytes.iter().fold(0u8, |acc, &byte| acc.wrapping_add(byte));
            if sum != 0 {
                return Err(HexError::BadChecksum { line });
            }

            let offset = u32::from(bytes[1]) << 8 | u32::from(bytes[2]);
            let record_type = bytes[3];
            let data = &bytes[4..4 + count];

            match record_type {
                RECORD_DATA => {
                    if !data.is_empty() {
                        records.push(Segment { address: base + offset, data: data.to_vec() });
                    }
                }
                RECORD_EOF => return merge(records),
                RECORD_EXTENDED_SEGMENT | RECORD_EXTENDED_LINEAR => {
                    if count != 2 {
                        return Err(HexError::LengthMismatch { line });
                    }
                    let value = u32::from(data[0]) << 8 | u32::from(data[1]);
                    base = if record_type == RECORD_EXTENDED_SEGMENT { value << 4 } else { value << 16 };
                }
                // 실행 시작 주소. 데이터가 아니므로 넘어간다.
                RECORD_START_SEGMENT | RECORD_START_LINEAR => {}
                other => return Err(HexError::UnknownRecordType { line, record_type: other }),
            }
        }
    }

    merge(records)
}

fn merge(mut records: Vec<Segment>) -> Result<Vec<Segment>, HexError> {
    records.sort_by_key(|record| record.address);

    let mut segments: Vec<Segment> = Vec::new();
    for record in records {
        match segments.last_mut() {
            Some(last) if record.address < last.end() => {
                return Err(HexError::Overlap { address: record.address });
            }
            Some(last) if record.address == last.end() => last.data.extend(record.data),
            _ => segments.push(record),
        }
    }
    Ok(segments)
}

/// 데이터 한 덩어리를 HEX 글로 만든다. 한 줄에 16바이트씩, 줄바꿈은 CRLF 다.
///
/// `with_eof` 가 참이면 끝 레코드를 붙인다. 64KB 를 넘는 주소는 확장 주소 레코드로 적는다.
pub fn serialize(address: u32, data: &[u8], with_eof: bool) -> String {
    let mut text = String::new();
    let mut current_upper: u32 = 0;

    for (index, chunk) in data.chunks(16).enumerate() {
        let chunk_address = address + (index * 16) as u32;
        let upper = chunk_address >> 16;
        if upper != current_upper {
            push_record(&mut text, 0, RECORD_EXTENDED_LINEAR, &[(upper >> 8) as u8, upper as u8]);
            current_upper = upper;
        }
        push_record(&mut text, chunk_address as u16, RECORD_DATA, chunk);
    }
    if with_eof {
        push_record(&mut text, 0, RECORD_EOF, &[]);
    }
    text
}

fn push_record(text: &mut String, offset: u16, record_type: u8, data: &[u8]) {
    let mut bytes = vec![data.len() as u8, (offset >> 8) as u8, offset as u8, record_type];
    bytes.extend_from_slice(data);
    let sum = bytes.iter().fold(0u8, |acc, &byte| acc.wrapping_add(byte));
    bytes.push(sum.wrapping_neg());

    text.push(':');
    for byte in bytes {
        text.push_str(&format!("{byte:02X}"));
    }
    text.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_records_and_merges_adjacent_ones() {
        let text = ":0400100001020304E2\r\n:020014000506DF\r\n:00000001FF\r\n";
        let segments = parse(text).unwrap();

        assert_eq!(segments, [Segment { address: 0x10, data: vec![1, 2, 3, 4, 5, 6] }]);
    }

    #[test]
    fn accepts_lf_cr_and_missing_eof() {
        let expected = [Segment { address: 0x10, data: vec![1, 2, 3, 4, 5, 6] }];

        assert_eq!(parse(":0400100001020304E2\n:020014000506DF\n").unwrap(), expected);
        assert_eq!(parse(":0400100001020304E2\r:020014000506DF").unwrap(), expected);
    }

    #[test]
    fn places_data_by_address_not_by_file_order() {
        let text = ":020014000506DF\n:0400100001020304E2\n";

        assert_eq!(parse(text).unwrap(), [Segment { address: 0x10, data: vec![1, 2, 3, 4, 5, 6] }]);
    }

    #[test]
    fn keeps_separate_regions_apart() {
        let text = ":0100100001EE\n:0100200002DD\n";
        let segments = parse(text).unwrap();

        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].address, 0x10);
        assert_eq!(segments[1].address, 0x20);
    }

    #[test]
    fn applies_extended_address_records() {
        // 확장 선형 주소 0x0001 뒤의 0x0010 은 0x10010 이다.
        let linear = ":020000040001F9\n:0100100001EE\n";
        assert_eq!(parse(linear).unwrap()[0].address, 0x1_0010);

        // 확장 세그먼트 주소 0x1000 은 0x10000 을 더한다.
        let segment = ":020000021000EC\n:0100100001EE\n";
        assert_eq!(parse(segment).unwrap()[0].address, 0x1_0010);
    }

    #[test]
    fn rejects_damaged_files() {
        assert_eq!(parse("0100100001EE"), Err(HexError::MissingColon { line: 1 }));
        assert_eq!(parse(":0100100001EF"), Err(HexError::BadChecksum { line: 1 }));
        assert_eq!(parse(":0200100001EE"), Err(HexError::LengthMismatch { line: 1 }));
        assert_eq!(parse(":01001000ZZEE"), Err(HexError::InvalidDigit { line: 1 }));
        assert_eq!(parse(":0100"), Err(HexError::TooShort { line: 1 }));
        assert_eq!(
            parse(":0100100001EE\n:0100100002ED\n"),
            Err(HexError::Overlap { address: 0x10 })
        );
    }

    #[test]
    fn serialize_matches_known_records() {
        let text = serialize(0x10, &[1, 2, 3, 4], true);

        assert_eq!(text, ":0400100001020304E2\r\n:00000001FF\r\n");
    }

    #[test]
    fn serialize_splits_lines_and_round_trips() {
        let data: Vec<u8> = (0..40).collect();
        let text = serialize(0x6600, &data, false);

        assert_eq!(text.lines().count(), 3);
        assert!(text.starts_with(":10660000"));
        assert_eq!(parse(&text).unwrap(), [Segment { address: 0x6600, data }]);
    }

    #[test]
    fn serialize_emits_extended_address_above_64k() {
        let data = vec![0xAA; 32];
        let text = serialize(0xFFF0, &data, false);
        let segments = parse(&text).unwrap();

        assert_eq!(segments, [Segment { address: 0xFFF0, data }]);
        assert!(text.contains(":020000040001F9"));
    }
}

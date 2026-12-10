//! `dlltool.exe` 를 대신하는 작은 프로그램.
//!
//! Windows 의 GNU 툴체인(`x86_64-pc-windows-gnu`)에서 rustc 는 DLL 함수를 부르는 코드를 만들 때
//! `dlltool` 로 임포트 라이브러리를 만든다. rustup 이 함께 주는 `dlltool.exe` 는 GNU 어셈블러
//! (`as.exe`)가 있어야 동작하는데, 어셈블러는 함께 주지 않는다. 그래서 MinGW 를 따로 깔지 않으면
//! 화면 라이브러리의 의존성이 빌드되지 않는다.
//!
//! 이 프로그램은 rustc 가 넘기는 `dlltool` 인자를 받아 같은 모양의 임포트 라이브러리를 직접 쓴다.
//! 다른 프로그램을 부르지 않는다. 64비트 x86 만 다룬다.
//!
//! rustc 가 넘기는 인자:
//!   -d <def 파일> -D <DLL 이름> -l <만들 라이브러리> -m <기계 종류> -f <어셈블러 옵션>
//!   --no-leading-underscore --temp-prefix <임시 파일 접두어>
//!
//! # 만드는 라이브러리의 모양
//!
//! binutils 의 `dlltool` 과 같은 구성이다. 라이브러리 하나에 오브젝트가 세 종류 들어간다.
//!
//! - 머리(`…h.o`): 임포트 디스크립터 하나. 이 DLL 의 함수 주소 표가 어디서 시작하는지 가리킨다.
//! - 함수(`…s00000.o` …): 함수마다 하나. 주소 표의 한 칸과 함수 이름을 담는다.
//! - 꼬리(`…t.o`): 주소 표의 끝을 알리는 0 과 DLL 이름.
//!
//! GNU 링커는 `.idata` 구역을 **파일 이름 순서로** 늘어놓는다. 그래서 이름이 `h` < `s` < `t`
//! 순서가 되게 지어야 머리, 함수들, 꼬리 순서로 놓인다. 여러 크레이트가 같은 DLL 의
//! 라이브러리를 따로 만들므로, 이름 앞에 라이브러리마다 다른 접두어를 붙여 서로 섞이지 않게 한다.
//! (LLVM 이 만드는 임포트 라이브러리는 이 순서를 지키지 않아서, 같은 DLL 의 라이브러리가
//! 둘 이상이면 GNU 링커로 링크한 프로그램이 시작하자마자 죽는다.)

use std::process::ExitCode;

const MACHINE_AMD64: u16 = 0x8664;
/// 이미지 시작부터의 32비트 주소로 고친다.
const REL_ADDR32NB: u16 = 3;
/// 다음 명령부터의 32비트 거리로 고친다.
const REL_REL32: u16 = 4;

const CLASS_EXTERNAL: u8 = 2;
const CLASS_STATIC: u8 = 3;

const DATA: u32 = 0x0000_0040 | 0x4000_0000 | 0x8000_0000; // 초기화된 데이터, 읽기, 쓰기
const CODE: u32 = 0x0000_0020 | 0x2000_0000 | 0x4000_0000; // 코드, 실행, 읽기
const ALIGN_2: u32 = 0x0020_0000;
const ALIGN_4: u32 = 0x0030_0000;
const ALIGN_8: u32 = 0x0040_0000;
const ALIGN_16: u32 = 0x0050_0000;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("dlltool-shim: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut def = None;
    let mut dll = None;
    let mut output = None;
    let mut machine = None;

    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or(format!("{argument} 뒤에 값이 없습니다"));
        match argument.as_str() {
            "-d" => def = Some(value()?),
            "-D" => dll = Some(value()?),
            "-l" => output = Some(value()?),
            "-m" => machine = Some(value()?),
            // 어셈블러 옵션과 임시 파일 접두어는 쓰지 않는다.
            "-f" | "--temp-prefix" => {
                value()?;
            }
            "--no-leading-underscore" => {}
            other => return Err(format!("모르는 인자입니다: {other}")),
        }
    }
    let def = def.ok_or("-d 가 없습니다")?;
    let dll = dll.ok_or("-D 가 없습니다")?;
    let output = output.ok_or("-l 이 없습니다")?;
    if machine.as_deref() != Some("i386:x86-64") {
        return Err(format!("64비트 x86 만 지원합니다. 받은 값: {machine:?}"));
    }

    let text = std::fs::read_to_string(&def).map_err(|error| format!("{def}: {error}"))?;
    let exports = parse_def(&text)?;
    let library = build_library(&dll, &exports, &prefix_for(&output, &dll));
    std::fs::write(&output, library).map_err(|error| format!("{output}: {error}"))
}

/// DLL 에서 가져올 함수 하나.
#[derive(Debug, Clone, PartialEq)]
enum Export {
    Name(String),
    Ordinal { name: String, ordinal: u16 },
}

impl Export {
    fn name(&self) -> &str {
        match self {
            Export::Name(name) | Export::Ordinal { name, .. } => name,
        }
    }
}

/// rustc 가 쓴 def 파일을 읽는다. `EXPORTS` 뒤에 한 줄에 하나씩 `이름` 또는 `이름 @번호 NONAME` 이 온다.
fn parse_def(text: &str) -> Result<Vec<Export>, String> {
    let mut exports = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(first) = words.next() else {
            continue;
        };
        if first == "EXPORTS" || first == "LIBRARY" || first.starts_with(';') {
            continue;
        }
        let name = first.trim_matches('"').to_string();
        match words.next() {
            None => exports.push(Export::Name(name)),
            Some(word) if word.starts_with('@') => {
                let ordinal = word[1..]
                    .parse()
                    .map_err(|_| format!("def 파일의 번호를 읽지 못했습니다: {line}"))?;
                exports.push(Export::Ordinal { name, ordinal });
            }
            Some(_) => return Err(format!("def 파일의 줄을 읽지 못했습니다: {line}")),
        }
    }
    Ok(exports)
}

/// 라이브러리마다 다른 일곱 글자 접두어. 만들 파일의 경로와 DLL 이름에서 만든다.
///
/// 오브젝트 이름은 열다섯 글자를 넘지 않아야 아카이브에 그대로 적을 수 있다.
/// 접두어 7 + 종류 1 + 번호 5 + `.o` 2 = 15 글자다.
fn prefix_for(output: &str, dll: &str) -> String {
    // FNV-1a 64비트
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in output.bytes().chain([0]).chain(dll.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    (0..7)
        .map(|_| {
            let digit = digits[(hash % 36) as usize] as char;
            hash /= 36;
            digit
        })
        .collect()
}

struct Relocation {
    offset: u32,
    symbol: u32,
    kind: u16,
}

struct Section {
    name: &'static str,
    characteristics: u32,
    data: Vec<u8>,
    relocations: Vec<Relocation>,
}

struct Symbol {
    name: String,
    /// 1부터 세는 구역 번호. 0 이면 다른 오브젝트에 있는 심벌이다.
    section: i16,
    class: u8,
    is_function: bool,
}

/// COFF 오브젝트 파일 하나를 만든다. 심벌은 모두 구역의 맨 앞을 가리킨다.
fn object(sections: &[Section], symbols: &[Symbol]) -> Vec<u8> {
    const HEADER: usize = 20;
    const SECTION_HEADER: usize = 40;
    const RELOCATION: usize = 10;

    // 구역 데이터와 재배치 표가 놓일 자리를 먼저 정한다.
    let mut cursor = HEADER + sections.len() * SECTION_HEADER;
    let mut places = Vec::new();
    for section in sections {
        let data_at = if section.data.is_empty() { 0 } else { cursor };
        cursor += section.data.len();
        let relocations_at = if section.relocations.is_empty() { 0 } else { cursor };
        cursor += section.relocations.len() * RELOCATION;
        places.push((data_at, relocations_at));
    }
    let symbols_at = cursor;

    let mut file = Vec::new();
    file.extend(MACHINE_AMD64.to_le_bytes());
    file.extend((sections.len() as u16).to_le_bytes());
    file.extend(0u32.to_le_bytes()); // 만든 시각
    file.extend((symbols_at as u32).to_le_bytes());
    file.extend((symbols.len() as u32).to_le_bytes());
    file.extend(0u16.to_le_bytes()); // 선택 헤더 없음
    file.extend(0u16.to_le_bytes()); // 특성

    for (section, (data_at, relocations_at)) in sections.iter().zip(&places) {
        let mut name = [0u8; 8];
        name[..section.name.len()].copy_from_slice(section.name.as_bytes());
        file.extend(name);
        file.extend(0u32.to_le_bytes()); // 가상 크기
        file.extend(0u32.to_le_bytes()); // 가상 주소
        file.extend((section.data.len() as u32).to_le_bytes());
        file.extend((*data_at as u32).to_le_bytes());
        file.extend((*relocations_at as u32).to_le_bytes());
        file.extend(0u32.to_le_bytes()); // 줄 번호 표
        file.extend((section.relocations.len() as u16).to_le_bytes());
        file.extend(0u16.to_le_bytes()); // 줄 번호 수
        file.extend(section.characteristics.to_le_bytes());
    }
    for section in sections {
        file.extend(&section.data);
        for relocation in &section.relocations {
            file.extend(relocation.offset.to_le_bytes());
            file.extend(relocation.symbol.to_le_bytes());
            file.extend(relocation.kind.to_le_bytes());
        }
    }

    // 여덟 글자를 넘는 이름은 뒤의 문자열 표에 두고 그 위치를 적는다.
    let mut strings: Vec<u8> = Vec::new();
    for symbol in symbols {
        let mut name = [0u8; 8];
        if symbol.name.len() <= 8 {
            name[..symbol.name.len()].copy_from_slice(symbol.name.as_bytes());
        } else {
            let at = 4 + strings.len() as u32;
            name[4..].copy_from_slice(&at.to_le_bytes());
            strings.extend(symbol.name.as_bytes());
            strings.push(0);
        }
        file.extend(name);
        file.extend(0u32.to_le_bytes()); // 구역 안에서의 위치
        file.extend(symbol.section.to_le_bytes());
        file.extend(if symbol.is_function { 0x20u16 } else { 0 }.to_le_bytes());
        file.push(symbol.class);
        file.push(0); // 덧붙은 항목 없음
    }
    file.extend((4 + strings.len() as u32).to_le_bytes());
    file.extend(strings);
    file
}

fn external(name: impl Into<String>, section: i16) -> Symbol {
    Symbol { name: name.into(), section, class: CLASS_EXTERNAL, is_function: false }
}

fn section_symbol(name: &str, section: i16) -> Symbol {
    Symbol { name: name.to_string(), section, class: CLASS_STATIC, is_function: false }
}

fn data_section(name: &'static str, align: u32, data: Vec<u8>, relocations: Vec<Relocation>) -> Section {
    Section { name, characteristics: DATA | align, data, relocations }
}

/// 머리 오브젝트. 임포트 디스크립터와, 두 주소 표의 시작을 알리는 빈 구역이 있다.
fn head_object(head: &str, dll_name_symbol: &str) -> Vec<u8> {
    let relocation = |offset, symbol| Relocation { offset, symbol, kind: REL_ADDR32NB };
    let sections = [
        // 원래 표의 주소, 시각, 넘겨주기 사슬, DLL 이름의 주소, 주소 표의 주소
        data_section(".idata$2", ALIGN_4, vec![0; 20], vec![relocation(0, 1), relocation(12, 3), relocation(16, 2)]),
        data_section(".idata$5", ALIGN_8, Vec::new(), Vec::new()),
        data_section(".idata$4", ALIGN_8, Vec::new(), Vec::new()),
    ];
    let symbols = [
        external(head, 1),
        section_symbol(".idata$4", 3),
        section_symbol(".idata$5", 2),
        external(dll_name_symbol, 0),
    ];
    object(&sections, &symbols)
}

/// 함수 하나의 오브젝트. 주소 표의 한 칸(`__imp_이름`)과, 그 칸으로 건너뛰는 코드(`이름`)가 있다.
fn function_object(export: &Export, hint: u16, head: &str) -> Vec<u8> {
    let relocation = |symbol| vec![Relocation { offset: 0, symbol, kind: REL_ADDR32NB }];
    // jmp *__imp_이름(%rip) 과 자리를 채우는 nop 둘
    let jump = vec![0xFF, 0x25, 0, 0, 0, 0, 0x90, 0x90];
    let jump_relocation = vec![Relocation { offset: 2, symbol: 1, kind: REL_REL32 }];
    let name = export.name();

    let (entry, entry_relocation, hint_name) = match export {
        Export::Name(_) => {
            let mut hint_name = hint.to_le_bytes().to_vec();
            hint_name.extend(name.as_bytes());
            hint_name.push(0);
            if hint_name.len() % 2 == 1 {
                hint_name.push(0);
            }
            (vec![0u8; 8], true, hint_name)
        }
        // 번호로 가져올 때는 가장 높은 비트를 켜고 번호를 넣는다. 이름은 두지 않는다.
        Export::Ordinal { ordinal, .. } => {
            ((0x8000_0000_0000_0000u64 | u64::from(*ordinal)).to_le_bytes().to_vec(), false, Vec::new())
        }
    };
    let entry_relocations = || if entry_relocation { relocation(2) } else { Vec::new() };

    let sections = [
        Section { name: ".text", characteristics: CODE | ALIGN_16, data: jump, relocations: jump_relocation },
        // 머리 오브젝트를 끌어오기 위한 참조
        data_section(".idata$7", ALIGN_4, vec![0; 4], relocation(3)),
        data_section(".idata$5", ALIGN_8, entry.clone(), entry_relocations()),
        data_section(".idata$4", ALIGN_8, entry, entry_relocations()),
        data_section(".idata$6", ALIGN_2, hint_name, Vec::new()),
    ];
    let symbols = [
        Symbol { name: name.to_string(), section: 1, class: CLASS_EXTERNAL, is_function: true },
        external(format!("__imp_{name}"), 3),
        section_symbol(".idata$6", 5),
        external(head, 0),
    ];
    object(&sections, &symbols)
}

/// 꼬리 오브젝트. 두 주소 표의 끝을 알리는 0 과 DLL 이름이 있다.
fn tail_object(dll: &str, dll_name_symbol: &str) -> Vec<u8> {
    let mut name = dll.as_bytes().to_vec();
    name.push(0);
    let sections = [
        data_section(".idata$4", ALIGN_8, vec![0; 8], Vec::new()),
        data_section(".idata$5", ALIGN_8, vec![0; 8], Vec::new()),
        data_section(".idata$7", ALIGN_4, name, Vec::new()),
    ];
    object(&sections, &[external(dll_name_symbol, 3)])
}

/// 아카이브에 넣을 오브젝트 하나와, 그 안에서 밖으로 내놓는 심벌들.
struct Member {
    name: String,
    data: Vec<u8>,
    symbols: Vec<String>,
}

fn build_library(dll: &str, exports: &[Export], prefix: &str) -> Vec<u8> {
    let head = format!("_head_{prefix}");
    let dll_name_symbol = format!("__{prefix}_iname");

    let mut members = vec![Member {
        name: format!("{prefix}h.o"),
        data: head_object(&head, &dll_name_symbol),
        symbols: vec![head.clone()],
    }];
    for (index, export) in exports.iter().enumerate() {
        members.push(Member {
            name: format!("{prefix}s{index:05}.o"),
            data: function_object(export, index as u16, &head),
            symbols: vec![export.name().to_string(), format!("__imp_{}", export.name())],
        });
    }
    members.push(Member {
        name: format!("{prefix}t.o"),
        data: tail_object(dll, &dll_name_symbol),
        symbols: vec![dll_name_symbol.clone()],
    });
    archive(&members)
}

fn member_header(name: &str, size: usize) -> Vec<u8> {
    // 이름 16, 시각 12, 소유자 6, 그룹 6, 권한 8, 크기 10, 끝 표시 2
    format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{size:<10}`\n", 0, 0, 0, 644).into_bytes()
}

/// GNU `ar` 형식의 아카이브를 만든다. 맨 앞에 심벌 표를 둔다.
fn archive(members: &[Member]) -> Vec<u8> {
    const MAGIC: &[u8] = b"!<arch>\n";
    const HEADER: usize = 60;

    let symbol_count: usize = members.iter().map(|member| member.symbols.len()).sum();
    let names_size: usize =
        members.iter().flat_map(|member| &member.symbols).map(|symbol| symbol.len() + 1).sum();
    let table_size = 4 + symbol_count * 4 + names_size;
    let padded = |size: usize| size + size % 2;

    // 각 오브젝트의 헤더가 놓일 위치
    let mut offset = MAGIC.len() + HEADER + padded(table_size);
    let mut offsets = Vec::new();
    for member in members {
        offsets.push(offset as u32);
        offset += HEADER + padded(member.data.len());
    }

    let mut file = MAGIC.to_vec();
    file.extend(member_header("/", table_size));
    file.extend((symbol_count as u32).to_be_bytes());
    for (member, offset) in members.iter().zip(&offsets) {
        for _ in &member.symbols {
            file.extend(offset.to_be_bytes());
        }
    }
    for symbol in members.iter().flat_map(|member| &member.symbols) {
        file.extend(symbol.as_bytes());
        file.push(0);
    }
    if table_size % 2 == 1 {
        file.push(b'\n');
    }
    for member in members {
        file.extend(member_header(&format!("{}/", member.name), member.data.len()));
        file.extend(&member.data);
        if member.data.len() % 2 == 1 {
            file.push(b'\n');
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn def_file_lines() {
        let exports = parse_def("EXPORTS\n    GetTickCount\n    \"Quoted\"\n    ByNumber @12 NONAME\n\n").unwrap();

        assert_eq!(
            exports,
            [
                Export::Name("GetTickCount".into()),
                Export::Name("Quoted".into()),
                Export::Ordinal { name: "ByNumber".into(), ordinal: 12 },
            ]
        );
    }

    #[test]
    fn member_names_fit_and_sort_head_functions_tail() {
        let prefix = prefix_for("C:/some/dir/kernel32.dll_imports.lib", "kernel32.dll");
        assert_eq!(prefix.len(), 7);

        let mut names = vec![format!("{prefix}t.o"), format!("{prefix}s00001.o"), format!("{prefix}h.o"), format!("{prefix}s00000.o")];
        names.sort();
        assert!(names[0].ends_with("h.o"));
        assert!(names[3].ends_with("t.o"));
        assert!(names.iter().all(|name| name.len() <= 15));
    }

    #[test]
    fn different_libraries_get_different_prefixes() {
        assert_ne!(
            prefix_for("C:/a/kernel32.dll_imports.lib", "kernel32.dll"),
            prefix_for("C:/b/kernel32.dll_imports.lib", "kernel32.dll")
        );
    }

    #[test]
    fn archive_symbol_table_points_at_member_headers() {
        let library = build_library("kernel32.dll", &[Export::Name("GetTickCount".into())], "abcdefg");

        assert_eq!(&library[..8], b"!<arch>\n");
        let count = u32::from_be_bytes(library[68..72].try_into().unwrap()) as usize;
        // 머리 1 + 함수 2(이름, __imp_이름) + 꼬리 1
        assert_eq!(count, 4);
        for index in 0..count {
            let at = 72 + index * 4;
            let offset = u32::from_be_bytes(library[at..at + 4].try_into().unwrap()) as usize;
            assert_eq!(&library[offset..offset + 7], b"abcdefg");
            assert_eq!(&library[offset + 58..offset + 60], b"`\n");
        }
    }

    #[test]
    fn object_header_counts() {
        let bytes = function_object(&Export::Name("GetTickCount".into()), 0, "_head_abcdefg");

        assert_eq!(u16::from_le_bytes([bytes[0], bytes[1]]), MACHINE_AMD64);
        assert_eq!(u16::from_le_bytes([bytes[2], bytes[3]]), 5); // 구역 수
        assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), 4); // 심벌 수
    }
}

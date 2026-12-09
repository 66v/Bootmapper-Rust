# bootmapper-rs

ps2avrGB 키보드 펌웨어([ps2avrU](https://github.com/showjean/ps2avrU))용 설정 프로그램을 Rust로 다시 만드는 프로젝트입니다.
원래 클라이언트인 Bootmapper Client는 Adobe AIR(플래시)로 만들어져 더 이상 유지하기 어렵습니다.

## 구성

| 크레이트 | 역할 |
|---|---|
| `crates/bm-core` | 펌웨어와 주고받는 값의 뜻과 형식, 기판별 크기와 주소, Intel HEX, 읽기 동작. 장치에 접근하지 않아 키보드 없이 시험할 수 있습니다. |
| `crates/bm-hid` | HID Feature 리포트 통신. 지금은 Windows만 지원합니다. |
| `crates/bm-cli` | 명령줄 도구 `bm`. |

## 빌드와 실행

Rust 1.75 이상이 필요합니다. Windows에서는 GNU 툴체인(`x86_64-pc-windows-gnu`)으로 빌드할 수 있어 Visual Studio가 필요하지 않습니다.

```
cargo build
cargo test
cargo run -p bm-cli -- list
cargo run -p bm-cli -- info
```

| 명령 | 하는 일 |
|---|---|
| `bm list` | 연결된 키보드와 펌웨어 버전을 번호와 함께 보여 줍니다. |
| `bm info` | 펌웨어 버전과 설정 정보를 보여 줍니다. |
| `bm read keymap` | 키맵 4개 레이어를 보여 줍니다. |
| `bm read macro` | 커스텀 매크로 12칸을 보여 줍니다. |
| `bm read qmacro` | 퀵 매크로 12칸을 보여 줍니다. |
| `bm read dualaction` | 듀얼 액션 표를 보여 줍니다. |
| `bm compare keymap 파일.hex` | 키보드의 값과 저장해 둔 파일을 비교합니다. `macro`, `dualaction`도 같은 방식입니다. |
| `bm compare qmacro 파일.json` | 퀵 매크로를 저장해 둔 파일과 비교합니다. |

모든 명령은 읽기만 하고 키보드의 설정을 바꾸지 않습니다.

키보드가 여러 대 연결돼 있으면 `bm list`가 보여 주는 번호를 `-d`로 고릅니다. 번호 없이 실행하면 어느 키보드도 열지 않습니다.

```
bm list
bm -d 1 read keymap
```

## 통신할 때 지켜야 하는 것

이 펌웨어는 HID Feature 리포트를 표준과 다르게 씁니다.

- 읽기 요청의 길이가 명령 번호입니다. 길이 100은 설정 정보, 101은 부트매퍼 모드 켜기/끄기입니다.
- 쓰기 데이터는 8바이트마다 따로 해석합니다. 뒤에 0이 채워져 가면 부트로더 진입 명령으로 읽힙니다.

그래서 범용 HID 라이브러리를 쓰지 않고 OS API를 직접 부릅니다. 자세한 내용은 `crates/bm-core/src/protocol.rs`에 있습니다.

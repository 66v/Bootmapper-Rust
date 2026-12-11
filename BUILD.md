# Bootmapper-Rust 빌드 환경 만들기

다른 Windows PC에서 이 저장소의 소스만 받아 `bootmapper.exe`(화면 프로그램)와 `bm.exe`(명령줄 도구)를 빌드하고 실행하는 방법입니다.
처음 하는 사람도 따라 할 수 있도록 설치부터 확인까지 순서대로 적었습니다.

> 지금은 Windows만 지원합니다. macOS 통신 부분은 아직 만들지 않았습니다.

## 한눈에 보기

| 순서 | 할 일 | 한 번만 하면 되나 |
|---|---|---|
| 1 | Git for Windows 설치 (2.29 이상) | 예 |
| 2 | Rust 설치 (GNU 툴체인) | 예 |
| 3 | 소스 받기 (`git clone`) | 예 |
| 4 | `build-gnu.cmd` 실행 → 실행 파일 두 개 | 고칠 때마다 |
| 5 | `test-gnu.cmd`로 시험 | 고칠 때마다 |
| 6 | 실행해서 키보드 확인 | 고칠 때마다 |
| 7 | `dist.cmd`로 배포 파일 만들기 | 릴리스할 때 |

확인한 환경은 Windows 11, Git 2.47, Rust 1.100.1(`stable-x86_64-pc-windows-gnu`)입니다.
Visual Studio는 설치하지 않은 PC입니다.

## 1. Git for Windows (2.29 이상)

<https://git-scm.com/download/win>에서 받아 설치합니다. 설치 옵션은 기본값 그대로 두면 됩니다.

**이 저장소는 SHA-256 형식입니다.** 커밋 번호가 64자리이고, SHA-256을 지원하는 git 2.29 이상이 있어야 받을 수 있습니다. 버전은 이렇게 확인합니다.

```cmd
git --version
```

git 명령은 문제가 없지만, git을 내장한 일부 도구(오래된 GUI 클라이언트, 일부 IDE의 git 기능)는 SHA-256 저장소를 열지 못할 수 있습니다. 그럴 때는 명령줄 git을 쓰세요.

## 2. Rust 설치 (GNU 툴체인)

### 왜 GNU 툴체인인가

Windows용 Rust에는 툴체인이 두 가지 있습니다.

| 툴체인 | 링크에 쓰는 것 | 필요한 설치 |
|---|---|---|
| `x86_64-pc-windows-gnu` (이 문서) | Rust가 함께 주는 MinGW 링커 | 없음 |
| `x86_64-pc-windows-msvc` (rustup 기본값) | Visual Studio의 `link.exe` | Visual Studio Build Tools의 "C++를 사용한 데스크톱 개발" (수 GB) |

이 프로젝트는 C 코드를 컴파일하는 라이브러리를 쓰지 않아서 Visual Studio 없이 GNU 툴체인으로 빌드됩니다. 원래 PC도 이 방법으로 빌드했습니다.

### 설치

1. <https://rustup.rs>에서 `rustup-init.exe`(64비트)를 받습니다.
2. cmd 창에서 받은 폴더로 가서 아래처럼 실행합니다. 받은 폴더가 `D:\Downloads`라면 이렇습니다.

    ```cmd
    cd /d D:\Downloads
    ```

    ```cmd
    rustup-init.exe --default-host x86_64-pc-windows-gnu --default-toolchain stable --profile minimal -y
    ```

    - `--default-host x86_64-pc-windows-gnu`: GNU 툴체인을 기본으로 씁니다. 이 옵션이 없으면 MSVC 툴체인을 고르고 Visual Studio를 설치하라고 묻습니다.
    - `--profile minimal`: rustc, cargo, 표준 라이브러리, MinGW 링커만 설치합니다. 빌드에는 이것으로 충분합니다. 코드 정리 도구(rustfmt, clippy)가 필요하면 나중에 `rustup component add rustfmt clippy`로 더합니다.
    - Rust는 `%USERPROFILE%\.cargo`, `%USERPROFILE%\.rustup`에 설치되고 사용자 PATH에 `%USERPROFILE%\.cargo\bin`이 더해집니다.

3. **새 cmd 창을 열고** 확인합니다. PATH 변경은 새로 연 창부터 적용됩니다.

    ```cmd
    rustc -V
    ```

    ```cmd
    rustup show active-toolchain
    ```

    두 번째 명령의 결과가 `stable-x86_64-pc-windows-gnu (default)`이면 맞습니다.

필요한 Rust 버전은 명령줄 도구가 1.75 이상, 화면 프로그램이 1.95 이상입니다. 위처럼 stable을 설치하면 충족합니다.

> PATH를 건드리고 싶지 않다면 설치할 때 `--no-modify-path`를 더해도 됩니다. 아래 `.cmd` 스크립트들은 cargo가 PATH에 없으면 `%USERPROFILE%\.cargo\bin`에서 찾아 씁니다. 원래 PC가 이렇게 설치돼 있습니다.

## 3. 소스 받기

공백과 한글이 없는 폴더에 받기를 권합니다. 아래 예는 `C:\work\Bootmapper-Rust`입니다.

```cmd
git clone https://github.com/66v/Bootmapper-Rust.git C:\work\Bootmapper-Rust
```

저장소가 비공개라면 접근 권한이 있는 GitHub 계정으로 로그인해야 받을 수 있습니다.

## 4. 빌드

cmd 창에서 `build-gnu.cmd`를 실행합니다. 어느 폴더에서 실행해도 됩니다.

```cmd
C:\work\Bootmapper-Rust\build-gnu.cmd
```

- **처음 빌드할 때는 인터넷이 필요합니다.** cargo가 crates.io에서 라이브러리를 받습니다. 회사망에서 프록시가 필요하면 `set HTTPS_PROXY=http://<프록시 주소>:<포트>`를 먼저 실행합니다.
- 처음에는 라이브러리를 모두 컴파일하므로 시간이 걸립니다. 원래 PC에서 새로 받은 소스를 빌드하는 데 약 2분 걸렸습니다(라이브러리 내려받는 시간은 빼고). 다음부터는 바뀐 부분만 다시 빌드합니다.

끝나면 실행 파일이 여기에 생깁니다.

| 파일 | 내용 |
|---|---|
| `target\release\bootmapper.exe` | 화면 프로그램 |
| `target\release\bm.exe` | 명령줄 도구 |

두 파일 모두 Windows에 들어 있는 DLL만 씁니다. 다른 PC에 이 파일만 복사해도 실행됩니다.

`build-gnu.cmd` 뒤에 붙인 인자는 `cargo build`로 넘어갑니다. 예: 명령줄 도구만 빌드하려면 `build-gnu.cmd -p bm-cli`

### build-gnu.cmd가 하는 일

화면 프로그램이 쓰는 라이브러리(egui 등)는 빌드할 때 `dlltool.exe`로 DLL 임포트 라이브러리를 만듭니다. 그런데 rustup이 GNU 툴체인과 함께 주는 `dlltool.exe`는 GNU 어셈블러(`as.exe`)가 있어야 동작하고, 어셈블러는 함께 주지 않습니다. 그래서 그냥 `cargo build`를 하면 화면 프로그램 빌드가 실패합니다.

`build-gnu.cmd`는 이 문제를 이렇게 피합니다.

1. cargo가 PATH에 없으면 `%USERPROFILE%\.cargo\bin`을 PATH에 더합니다.
2. 같은 일을 하는 작은 프로그램 `tools\dlltool-shim`을 먼저 빌드합니다.
3. 빌드하는 동안만 그 프로그램을 PATH 맨 앞에 두고 `cargo build --release`를 실행합니다.

따로 설치할 것은 없고 사용자의 PATH도 바꾸지 않습니다.

> LLVM의 `llvm-dlltool`을 `dlltool` 대신 쓰는 방법은 쓰지 마세요. 그렇게 만든 임포트 라이브러리는 GNU 링커와 맞지 않아, 빌드는 되는데 실행하자마자 죽는 프로그램이 만들어졌습니다. 자세한 이유는 `tools\dlltool-shim\src\main.rs` 맨 위 주석에 있습니다. MinGW나 MSYS2를 따로 설치해 binutils의 `dlltool`을 쓰는 방법은 확인하지 않았습니다.

## 5. 시험

```cmd
C:\work\Bootmapper-Rust\test-gnu.cmd
```

`test-gnu.cmd`는 `build-gnu.cmd`처럼 `dlltool-shim`을 PATH에 두고 `cargo test`를 실행합니다. 화면 프로그램 크레이트의 시험도 같은 라이브러리를 링크하기 때문입니다. 시험은 키보드 없이 돌아갑니다.

시험은 debug로 따로 빌드하므로 처음에는 1~2분 더 걸립니다. 모두 통과하면 크레이트마다 `test result: ok.`가 나옵니다(지금은 169개). 인자는 `cargo test`로 넘어갑니다. 예: `test-gnu.cmd -p bm-core`

## 6. 실행해서 확인

키보드를 연결하고 실행합니다.

```cmd
C:\work\Bootmapper-Rust\target\release\bm.exe list
```

`0: ps2avrGB 1.6.0`처럼 연결된 키보드와 펌웨어 버전이 나오면 통신이 되는 것입니다. 드라이버는 필요 없습니다(HID 장치로 인식됩니다).

```cmd
C:\work\Bootmapper-Rust\target\release\bootmapper.exe
```

화면 오른쪽 아래 구석에 버전(`v1.0.0`)이 보입니다. 각 탭과 명령의 사용법은 [README.md](README.md)에 있습니다.

### 화면을 그림으로 남기기 (개발용)

환경 변수 `BM_GUI_SCREENSHOT`에 PNG 경로를 주고 실행하면, 키보드 설정을 다 읽은 뒤 화면을 그 파일로 저장하고 끝납니다. 손으로 누르지 않고 화면을 확인할 때 씁니다. 키보드가 연결돼 있어야 합니다.

```cmd
set BM_GUI_SCREENSHOT=C:\work\shot.png
```

```cmd
set BM_GUI_TAB=keymap
```

```cmd
C:\work\Bootmapper-Rust\target\release\bootmapper.exe
```

창 크기(`BM_GUI_SIZE`)나 편집한 상태를 꾸미는 변수(`BM_GUI_DEMO_*`)도 있습니다. 목록은 `crates\bm-gui\src\screenshot.rs` 맨 위 주석에 있습니다. 끝나면 `set BM_GUI_SCREENSHOT=`로 지웁니다. 지우지 않으면 그 창에서 실행할 때마다 그림만 찍고 끝납니다.

## 7. 배포 파일 만들기

```cmd
C:\work\Bootmapper-Rust\dist.cmd
```

빌드한 뒤 실행 파일 두 개와 `README.md`, `CHANGELOG.md`, `LICENSE`를 `dist\bootmapper-<버전>-windows-x64\`에 모으고, 같은 내용을 zip으로도 만듭니다. 버전은 `bm.exe --version`에서 읽습니다. 릴리스 순서와 버전 규칙은 README의 "릴리스" 절에 있습니다.

## 8. 자주 겪는 문제

| 증상 | 원인과 해결 |
|---|---|
| `git clone`이 `mismatched algorithms` 또는 `unknown repository extension` 오류로 실패 | git이 SHA-256을 지원하지 않는 옛 버전입니다. Git for Windows를 최신으로 올립니다. |
| `'cargo'은(는) 내부 또는 외부 명령...이 아닙니다` | Rust 설치 뒤 새 cmd 창을 열지 않았거나, `--no-modify-path`로 설치한 경우입니다. `.cmd` 스크립트는 그래도 동작합니다. 직접 cargo를 쓰려면 `set PATH=%USERPROFILE%\.cargo\bin;%PATH%`를 먼저 실행합니다. |
| `cargo build`가 `dlltool` 관련 오류로 실패 | `build-gnu.cmd`, `test-gnu.cmd` 대신 cargo를 바로 실행한 경우입니다. 스크립트를 쓰거나, `set PATH=C:\work\Bootmapper-Rust\tools\dlltool-shim\target\release;%PATH%` 뒤에 실행합니다. 그 폴더가 없으면 `build-gnu.cmd`를 한 번 실행해 만듭니다. |
| `error: linker 'link.exe' not found` | 기본 툴체인이 MSVC입니다. `rustup default stable-x86_64-pc-windows-gnu`로 바꿉니다. |
| `failed to remove file ...\target\release\bootmapper.exe` 또는 액세스 거부 | 그 `bootmapper.exe`가 실행 중이라 덮어쓰지 못합니다. 창을 닫고 다시 빌드합니다. 평소에는 `dist` 폴더의 사본을 실행하면 이 문제가 없습니다. |
| crates.io에서 받지 못함 | 인터넷 연결이나 프록시 문제입니다. `HTTPS_PROXY`를 설정하거나 사내망 밖에서 처음 한 번 빌드합니다. 한 번 받은 라이브러리는 `%USERPROFILE%\.cargo\registry`에 남습니다. |
| 보안 프로그램이 시험 실행 파일을 막음 | 원래 PC에서는 `cargo test --release`가 만든 시험 실행 파일이 "액세스가 거부되었습니다 (os error 5)"로 막혔습니다. 보안 프로그램 때문으로 보입니다. 시험은 release를 빼고 `test-gnu.cmd`(debug)로 돌립니다. |

## 9. Visual Studio가 있는 PC라면 (확인하지 않음)

Visual Studio Build Tools의 "C++를 사용한 데스크톱 개발"이 설치돼 있다면 MSVC 툴체인으로도 빌드할 수 있을 것입니다. 이때는 `dlltool-shim`이 필요 없습니다.

```cmd
cargo build --release --manifest-path C:\work\Bootmapper-Rust\Cargo.toml
```

```cmd
cargo test --manifest-path C:\work\Bootmapper-Rust\Cargo.toml
```

다만 이 프로젝트는 MSVC 툴체인으로 빌드해 보지 않았습니다. 문제가 생기면 2절의 GNU 툴체인 방법을 쓰세요. `dist.cmd`는 `build-gnu.cmd`를 부르므로 GNU 툴체인이 있어야 합니다.

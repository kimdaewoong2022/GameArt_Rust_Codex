# GameArt Studio

[0.5.5 변경 사항](CHANGELOG.md) · [장치별 확인 결과](docs/gpu-compatibility.md) · [기여 및 오류 제보](CONTRIBUTING.md) · [보안 문제 제보](SECURITY.md)

GitHub에는 소스와 빌드에 필요한 자료를 공개한다. 프로젝트 자체 코드와 문서는 [MIT 라이선스](LICENSE)를 따르며 [외부 구성요소와 모델의 이용 조건](docs/licenses.md)은 각각 확인한다. 실행 파일과 모델 가중치는 제공하지 않는다.

[모델 없이 빌드하기](#새-windows-pc에서-모델-없이-시작하기) · [필수 모델 3개 직접 다운로드](docs/runtime.md#필수-모델-3개) · [프롬프트 자동 편집기](#프롬프트-자동-편집기) · [GPU 점검과 오류 복구](#gpu-점검과-오류-복구) · [저메모리 모드](#저메모리-모드와-장치별-지원-범위) · [검증 절차](#검증)

한국어로 캐릭터와 배경을 기획하고 Windows PC에서 FLUX.2 Klein 4B Distilled로 생성하는 Rust 데스크톱 앱이다. 프로젝트별로 스타일, 시드, 기준본, 검수와 권리 판정을 관리하고, 채택본을 PNG·무손실 WebP와 게임용 manifest로 내보낸다. [진행표](docs/progress.md)와 [실기기 종합 시험](docs/rehearsal.md)에 검증 범위와 남은 출시 조건을 기록했다.

## 게임 제작에서의 장점과 한계

여러 NPC의 대화용 초상화나 캐릭터 시트를 반복해서 만드는 1인 개발자와 소규모 팀에 특히 유용하다.

- [프롬프트 자동 편집기](#프롬프트-자동-편집기)에서 한국어로 캐릭터와 배경을 기획하고 이미지 생성용 영문 프롬프트를 만든다.
- 정면 전신 한 장으로 **3면도와 표정 3종**을 만들고, 기초 검사를 통과하지 못한 컷만 한 번 더 생성한다.
- [동일 인물 유지](docs/character-identity.md)에서 새 의상을 채택한 뒤 같은 옷으로 포즈를 추가한다. 채택한 포즈에서 얼굴 표정만 바꿀 수 있다.
- [표정만 변경](docs/character-gear.md)을 사용하면 얼굴 편집 영역 밖의 머리카락과 의상을 기준본 그대로 유지할 수 있다.
- 기준본과 재생성 결과를 겹쳐 비교하고, 채택 이력과 사용 권한을 확인한 뒤 [게임용 파일](docs/delivery.md)을 내보낼 수 있다.

### 0.5.2 실제 생성 예시

| 기준본 · 정면 · 측면 · 후면 | 미소 · 놀람 · 찡그림 |
|:---:|:---:|
| ![방패 경비병의 기준본과 3면도](docs/images/shield-guard-views.jpg) | ![은발과 갑옷을 유지한 방패 경비병의 표정 3종](docs/images/shield-guard-expressions.jpg) |
| ![수정 지팡이를 든 마법사의 기준본과 3면도](docs/images/crystal-mage-views.jpg) | ![보라색 후드를 유지한 마법사의 표정 3종](docs/images/crystal-mage-expressions.jpg) |
| ![측면에서 도끼날이 검처럼 바뀐 도끼병의 기준본과 3면도](docs/images/axe-warrior-views.jpg) | ![도끼병의 미소, 놀람, 찡그림](docs/images/axe-warrior-expressions.jpg) |

마지막 줄의 도끼병은 측면을 다시 생성해도 도끼날이 검처럼 길게 그려졌다. 기초 검사를 통과한 컷도 방패 문양이나 가방 잠금장치 같은 세부 요소는 사람이 확인해야 한다.

[0.5.2 실기 시험](docs/progress.md)에서 캐릭터 8종을 각각 6컷씩 제작했다. 48컷 중 44컷이 첫 검사를 통과했고, 측면·후면 4컷을 다시 만든 뒤 총 **47컷(97.9%)이 기초 검사를 통과**했다. 실제 게임에 채택한 비율은 측정하지 않았다.

캐릭터당 자동 처리 시간은 재생성을 포함해 **평균 45.1초**였다. 초기 환경 점검과 사람의 검수·수정 시간은 제외했다. 같은 모델을 ComfyUI에서 직접 사용할 때와 비교한 시간·비용 절감률은 측정하지 않았다.

## 새 Windows PC에서 모델 없이 시작하기

Windows 11 x64를 기준으로 한다. Git, Visual Studio C++ 빌드 도구의 **C++를 사용한 데스크톱 개발**과 Windows SDK, WebView2 Runtime, Rust MSVC(rustup), Node.js와 npm을 준비한다. [Rust 설정](rust-toolchain.toml)은 stable과 rustfmt·Clippy를 사용한다. 검증 조합은 Rust 1.100.1, [Node.js 26.14.0](.node-version), npm 11.21.3이다. 첫 빌드에는 의존성을 받을 인터넷 연결이 필요하다.

저장소를 복제하고 루트에서 PowerShell을 연다. 이 단계에는 Python·GPU·ComfyUI·가중치가 필요 없다.

~~~powershell
npm --prefix apps/desktop ci
npm --prefix apps/desktop run build
cargo build --release --locked -p gameart --features custom-protocol
cargo run --locked -p gameart-engine --example smoke -- --simulate
.\target\release\gameart.exe
~~~

콘솔에 `character`와 `background`가 각각 `simulated`로 표시되면 모의 시험 성공이다. 앱에서 새 프로젝트를 만들고 **시뮬레이션**으로 작업 대기열을 확인한다. 모델과 서버가 없는 경우 환경 점검의 실제 생성 항목은 미준비 상태로 남는다. 모의 작업은 이미지를 생성하지 않는다.

- `CARGO_TARGET_DIR`을 별도로 설정했다면 그 폴더의 `release\gameart.exe`를 실행한다. [간편 실행기](Start-GameArt.cmd)는 이 환경 변수를 우선하며 기본값은 `target\release\gameart.exe`다. 실행 파일이 없거나 버전이 다르면 중단한다. 전용 ComfyUI가 설치돼 있으면 [저장한 서버 설정](docs/runtime.md#실행과-종료)을 따른다. 앱 종료 후 직접 시작한 서버는 별도 콘솔에서 Ctrl+C로 종료한다.
- 개발 모드는 `npm --prefix apps/desktop run tauri -- dev`로 시작한다. 디버그 빌드는 `%LOCALAPPDATA%\studio.gameart.klein.dev`, 릴리스 빌드는 `%LOCALAPPDATA%\studio.gameart.klein`에 저장한다. 이전 개발본과 릴리스본이 공유하던 자료는 기존 경로에 유지된다. 서로 다른 소스 버전으로 같은 프로젝트를 열기 전에는 [백업](docs/delivery.md)을 보관한다.
- 실제 이미지를 만들 때는 [모델과 ComfyUI 준비](docs/runtime.md)를 진행한다. 로컬 서버에는 `127.0.0.1`로만 접속한다. 기준 GPU는 RTX 5070 Ti 16GB이며 다른 장치별 지원 범위는 [공개 계획](docs/external-distribution.md)에서 확인한다.

## GPU 점검과 오류 복구

**0.5.5로 업데이트하기 전** 실행 중인 작업을 마치고 기존 앱의 **백업·복원**에서 프로젝트 전체를 백업한다. 설정 파일도 따로 보관한다. 지원하는 구형 DB는 사본을 남긴 뒤 v8로 변환한다. 같은 DB 버전에서도 구버전 앱은 새 설정과 작업을 잘못 읽을 수 있다. 기존 앱을 종료한 뒤 새 버전으로 열고, 이전 버전으로 돌아갈 때는 업데이트 전 백업과 설정을 사용한다.

실제 생성에는 공유·전용 서버 모두 **ComfyUI 0.49.0**이 필요하다. [다운로드 전 확인](docs/runtime.md#다운로드-전-확인)에서 기존 서버나 Python을 먼저 확인한다. 다운로드한 파일 검사에는 `-VerifyOnly`, 설치된 하위 폴더와 SHA-256 검사에는 `-VerifyInstalled`를 사용한다.

설정이 손상되면 서버 연결을 보류한다. **환경 점검**에서 폴더와 포트를 확인하고 저장하면 기존 설정의 사본을 남긴다. 열 수 없는 프로젝트는 다른 프로젝트와 분리되며 **백업·복원**에서 정상 백업을 새 프로젝트로 복원할 수 있다. [오류별 복구 절차](docs/recovery.md)를 확인한다.

1. **환경 점검**에서 로컬 GPU·드라이버, RAM, 드라이브별 여유 공간과 ComfyUI가 사용하는 주 장치·PyTorch·가용 VRAM을 확인한다. 탐지되지 않은 항목은 미확인으로 표시한다. [전용 서버 GPU 선택 방법](docs/runtime.md#실행과-종료)을 참고한다.
2. **실제 생성 시험**에서 512×512 문구 생성부터 시작한다. 목표 해상도와 참조 편집은 각각 따로 선택하고 **실제 1장 시험하기**를 누른다. 호수 풍경 예시만 사용하며 ComfyUI에 입력·출력과 기록이 남는다. 모델·그래프 준비 상태와 실제 생성 결과는 구분해 표시된다.
3. **작업 대기열**이 GPU 메모리 부족으로 정지하면 실패한 단계의 안내를 따른다. **해상도 축소안 검토**에서 크기를 승인하고 재개하면 한 장을 우선 시험한다. 저장에 성공하면 같은 묶음에서 아직 시작하지 않은 호환 작업에 적용할지 선택하고 다시 재개한다. 반복 실패하면 다시 멈춘다.
4. 실제 생성 환경이 준비되지 않아도 대기 중인 시뮬레이션은 먼저 처리할 수 있다. 일시정지와 서버 이력 복구 대기는 유지된다. 접수 여부가 불명확한 작업은 [기존 서버 이력부터 확인](docs/runtime.md#생성-오류-복구)한다.

## 저메모리 모드와 장치별 지원 범위

**작업실 → 이 작업의 메모리 모드 → 저메모리**로 한 작업에 적용한다. 계속 사용하려면 **환경 점검 → 저메모리 모드를 기본으로 사용 → 저장하고 다시 점검**을 선택한다. 등록된 작업과 기존 서버의 설정은 유지된다. 전용 GPU 서버를 새로 시작할 때 적용하는 [서버 옵션과 설치 방법](docs/runtime.md#장치-선택과-저메모리-모드)도 확인한다.

| 기본 크기 | 표준 | 저메모리 |
|---|---:|---:|
| 전신·3면도 | 832×1216 | 624×912 |
| 정방형·표정 | 1024×1024 | 768×768 |
| 가로형 | 1280×720 | 960×544 |
| 편집용 참조 전처리 | 약 1MP | 약 0.5MP |

두 모드 모두 512×512 시험이 가능하다. 자동 제작 전신과 표정은 출력 픽셀 수가 각각 43.75% 줄어든다. 작은 장비와 표정은 직접 검수한다. 같은 모델을 불러오므로 최소 VRAM과 실제 메모리 절감량은 장치별 시험이 필요하다.

| Windows x64 환경 | 확인 범위와 시작 방법 |
|---|---|
| RTX 5070 Ti 16GB · Windows 11 · ComfyUI 0.49.0 | [기존 서버](docs/gpu-compatibility.md)에서 두 모드의 생성·편집을 확인했다. [저메모리 서버 실측](docs/compatibility-tests.md)에서는 1024×1024 연속 11장, 호수 예시 3장과 경비병 6장을 저장했다. 경비병 전신 3장은 검수 대상이다. |
| 다른 NVIDIA 카드·노트북·다중 GPU | CUDA 장치를 선택하고 512×512부터 시험한다. 8·12GB급은 저메모리로 시작하기를 권한다. 다른 16·24GB급도 실기 확인이 필요하다. |
| CPU | Ryzen 9 7950X3D에서 기존 PyTorch의 CPU 모드로 512×512 한 장을 확인했다. 시스템 RAM 사용량이 순간 30.8GiB에 달했다. CPU 전용 설치는 미검증이다. |
| AMD Radeon·Intel XPU | AMD 내장 그래픽은 인식과 OpenCL 기초 연산까지만 확인했다. AMD는 사용자가 준비한 로컬 서버를 연결하고 XPU는 실험용 전용 환경을 설치할 수 있다. 두 장치의 이미지 생성은 미검증이다. |
| 생성 서버 없음 | 기획, 시뮬레이션, 기존 결과 검수와 백업을 사용할 수 있다. |

[모델 없이 장치만 확인하기](docs/compatibility-tests.md#장치-확인과-선택-시험)와 [GPU 호환성 제보 방법](docs/gpu-compatibility.md#내-환경-기록하기)을 참고한다. 인식 실패나 환경 점검 결과만으로도 제보할 수 있다.

## 작업 흐름

1. 환경 점검에서 본체, 인코더, VAE의 SHA-256과 ComfyUI 그래프를 확인한다. 최초 실행에는 16 GB 이상의 파일을 읽는다. LM Studio 연결은 선택 사항이다.
2. **프로젝트 설정 → 아트 스타일 → 공통 화풍**에서 화풍을 선택하고 팔레트, 선 굵기, 묘사 밀도, 광원과 제외 요소를 저장한다. 설정한 항목은 [새 캐릭터와 배경에 함께 적용](docs/style-consistency.md)된다. **작업실**에서 소재를 직접 쓰거나 [자동 편집기](docs/prompt-editor.md)를 열고 **조합 미리보기**에서 공통 문구를 확인한다. **기획·트렌드**에서 직접 등록한 자료를 비교하거나 로컬 LLM을 선택할 수 있다.
3. 시점과 시드 조합을 펼쳐 원하는 항목만 선택한다. 초기값 **시뮬레이션**은 이미지가 생기지 않는다. 환경 검사 통과 후 **실제 생성**을 선택하면 GPU에서 순서대로 처리한다.
4. **프로젝트 설정 → 기준 화풍 이미지 → 화풍 파일 선택**에서 캐릭터 대표 그림을 등록하고 **배경 파일 선택**에서 장소 대표 그림을 추가한다. 두 장으로 새 소재를 만들 때는 **그림의 일부만 참조**를 켠다. **색상 팔레트 보정**을 켜면 강도 60%로 시작한다. 스타일 버전을 저장하면 두 작업 탭에 함께 적용된다. [사용 방법과 P0·P1·P2 비교](docs/style-consistency.md)를 참고한다. 인물의 얼굴·의상이나 장소의 배치를 유지하려면 작업실에서 [편집 대상 참조 이미지](docs/reference-images.md)를 따로 선택한다.
5. **이미지 검수**에서 확대·비교하고 채택, 수정, 반려 이력을 남긴다. **삭제**하면 휴지통으로 이동하고, **복원**하면 원본과 검수 기록을 다시 사용할 수 있다. 채택한 정면 전신에서 파생할 때는 의상 장식과 무기 형태·위치를 따로 지정한다. [표정만 변경과 후면 장비 영역 보존](docs/character-gear.md)을 사용해 기준본에서 유지할 부분을 정한다. 수정 요청에서는 지시 사항을 이어받는다.
6. 내부 시안은 검토 근거와 함께 별도 출력한다. 게임용 납품은 이미지와 모든 상위 출처에 대해 담당자가 용도와 근거를 기록하고 승인해야 한다. [권리 검토와 출력 절차](docs/delivery.md)에 마스크, 피벗, 구성 파일 및 복원 시 동작을 정리했다.
7. **백업·복원**에서 현재 프로젝트를 저장한다. 복원은 새 프로젝트를 만들고, 대기열을 정지하고, 과거 납품 승인을 보류한다.

**작업 대기열**은 기본 12건씩 표시한다. 목록 상단에서 한 페이지에 6·12·24·48건 중 몇 건을 볼지 선택하고 페이지 번호나 **이전**, **다음**으로 이동할 수 있다. 휴지통 항목은 **전체**에서 제외된다. **작업 대기열 → 휴지통**에서 눈 모양 버튼으로 이미지를 확인한 뒤 **복원 → 이미지 복원**을 누르면 대기열과 검수 목록에 다시 표시된다.

기본 데이터 경로는 `%LOCALAPPDATA%\studio.gameart.klein\projects\<프로젝트 UUID>`다. 원본은 `originals/`, 참조 사본은 `refs/`, 시안은 `exports/`에 있다. 원본과 DB를 따로 이동하지 않는다. 프로젝트와 ComfyUI 이력에는 프롬프트와 내부 자료가 남을 수 있다.

## 프롬프트 자동 편집기

**작업실 → 캐릭터 또는 배경 → 자동 편집기**를 연다. 프로젝트에 저장한 공통 화풍, 팔레트, 조명은 캐릭터와 배경에 함께 적용된다.

| 편집 방식 | 사용 방법 |
|---|---|
| **직접 조합** | 모델 없이 장르와 스타일을 고른다. 캐릭터는 역할·성격·외형·의상·장비·능력치를, 배경은 장소·시점·이동 경로·랜드마크를 조합한다. 유지할 항목은 핀으로 고정하고 **새 조합**을 누른다. |
| **로컬 LLM** | [LM Studio](docs/runtime.md#한국어-기획-모델--선택-사항)를 실행하고 원하는 장르와 세계관을 한국어로 적는다. **후보 수**에서 2·4·6·8개를 바로 선택하거나 목록에서 1~12개를 고른다. 기본값은 2개이며 먼저 완성된 후보부터 비교할 수 있다. |

예를 들어 **로컬 LLM**에 ‘유리 조각의 공명으로 사라진 연주자를 추적하는 탐정’을 입력하고 **후보 수 → 6개 → 캐릭터 후보 6개 받기**를 선택한다. 마음에 드는 후보를 고른 뒤 **직접 조합**에서 장비를 핀으로 고정하면 다음 요청에서도 그 장비를 유지할 수 있다.

영문 미리보기를 확인하고 **프롬프트 적용**을 누르면 선택한 후보 하나의 문구가 작업실에 반영된다. **조합 미리보기**에서 최종 문구를 확인한 뒤 이미지 생성을 별도로 시작한다.

프로젝트에 [기준 화풍 이미지](docs/style-consistency.md#기준-화풍-이미지-설정하기)만 등록하면 두 편집 방식을 모두 쓸 수 있다. 작업실에서 **편집 대상 참조 이미지**를 선택하면 원본에서 유지할 부분과 변경할 항목을 정하는 참조 편집 화면이 열린다.

[Qwen3 4B GPU 가속](docs/runtime.md#자동-편집기에서-기획-모델-사용하기)은 한 요청에 모델을 한 번만 불러오고 후보 생성이 끝나면 GPU 메모리를 반환한다. [자동 편집기 상세 안내](docs/prompt-editor.md)에서 능력치별 묘사와 배경 구성 예시를 확인할 수 있다.

## 기준본 한 장으로 캐릭터 제작하기 · 0.5.2

1. **작업실 → 캐릭터**에서 사용 권한이 있는 정면 전신 PNG를 등록한다. 한 명이 중앙에 서 있고 머리부터 발끝까지 보이는 세로 그림을 사용한다. 폭은 256픽셀 이상이어야 하며 배경은 단색, 장비와 가장자리 사이에는 여백이 있는 편이 좋다.
2. 참조 편집 환경 점검이 끝나면 **실제 생성**을 선택하고 시작 시드를 확인한다. **기준본 자동 제작 · 6장**을 누르면 정면·측면·후면과 미소·놀람·찡그림을 등록한다. 현재 수동 문구나 영역 설정은 적용되지 않는다.
3. **작업 대기열**에서 자동 검사 결과를 확인한다. 미달한 컷만 한 번 더 만든다. 재생성 시드는 시작 시드에 정면·측면·후면·미소·놀람·찡그림 순서로 각각 1~6을 더한다. 처음 만든 6장을 포함해 최대 12장이다. 두 번째 결과도 미달하면 **확인 필요**에서 검수한다.
4. **이미지 검수**에서 이미지를 열고 **비교할 이미지**로 기준본, 후면용 반전 참조 또는 재생성 전후 결과를 대조한다. 얼굴과 안경, 의상 문양, 장비 개수·위치, 손과 손잡이의 연결을 확인한다.
   보호 영역이 있는 결과는 **후면 장비 보호 범위 표시** 또는 **표정 편집 범위 표시**를 켜면 검수 이미지에 경계가 나타난다. 겹쳐 보기와 확대에도 적용되며 저장된 PNG에는 선이 들어가지 않는다.
   **기준본과 시작 시드**를 선택하면 같은 기준본·스타일 버전·시작 시드의 자동 제작 결과를 정면부터 표정까지 순서대로 모아 본다. 같은 조건을 여러 번 실행하면 한 목록에 나온다. **재생성 전 원본 숨기기**는 재생성 결과가 검수 목록에 있을 때만 이전 이미지를 가린다. 원본은 삭제되지 않는다.

0.5.2에서는 자동 검사가 끝날 때까지 **대기·진행**에 표시된다. **이미지 검수**에서 **기초 검사 통과 · 미검수**를 선택하면 아직 사람이 검수하지 않은 통과 결과만 보인다. **수동 검수 필요**는 미해결 항목을, **자동 재생성**은 다시 만든 이미지를 검수 여부와 관계없이 보여 준다. 휴지통에 있는 이미지는 세 필터에서 제외된다.

분석은 색과 윤곽을 이용한다. 복잡한 배경, 가려진 무기, 작은 장식이나 여러 사람이 있는 그림에서는 오인할 수 있다. 기초 검사 통과는 채택이나 납품 승인을 의미하지 않는다. 필요한 경우 [수동 보호 영역과 장비 설정](docs/character-gear.md)을 사용한다.

## 검증

### 모델과 서버 없이 확인하기

[Windows CI](.github/workflows/windows.yml)는 소스·이력 검사부터 모의 작업과 릴리스 빌드까지 수행한다. WebView2가 있으면 [임시 프로필 통합 시험](docs/rehearsal.md)도 실행한다. 아래 명령은 루트에서 개발 의존성을 준비한 뒤 실행한다. 모델 등록 시험은 작은 모형 파일을 사용하며 PowerShell 7과 하드 링크를 만들 수 있는 NTFS 드라이브가 필요하다. 하드 링크가 제한된 환경에서는 `-MockOnly`로 옵션과 모의 서버만 확인할 수 있다.

~~~powershell
node scripts/check-source.mjs
node --test scripts/check-source.test.mjs
pwsh -NoProfile -File scripts/Test-ModelSetup.ps1
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
npm --prefix apps/desktop run test:ci
npm --prefix apps/desktop run build
node scripts/license-inventory.mjs --check
~~~

Python 3이 있으면 `python -B -X utf8 scripts/test_comfy_runtime.py`로 CI와 같은 장치 모의 시험을 한다. `python`이 Windows 실행 별칭으로 연결되거나 전용 서버를 설치할 예정이라면 다음처럼 CPython 3.12 Windows x64 경로를 확인해 실행한다.

~~~powershell
$python = .\scripts\Setup-Comfy.ps1 -CheckPython
& $python -B -X utf8 scripts/test_comfy_runtime.py
~~~

`smoke`는 아래 명령으로 캐릭터와 배경을 한 건씩 시뮬레이션한다. 마지막 경로를 생략하면 종료 시 임시 프로젝트가 삭제된다. 실행 중인 앱의 데이터 폴더와 분리한다.

~~~powershell
cargo run --release --locked -p gameart-engine --example smoke -- --simulate "$PWD\.local\simulation"
~~~

공개 직전에는 `git diff --cached --name-status`와 `git diff --cached --check`로 커밋에 넣을 파일을 검토한다. 최종 커밋을 전체 이력과 함께 복제한 뒤 `node scripts/check-source.mjs --revision HEAD --history`를 실행한다. 작업 폴더, Git 인덱스, 지정한 커밋과 로컬 참조의 이력에서 위험 경로·1MB 초과 파일·일부 인증 정보 패턴을 확인한다. 작성자 정보와 공개 권한은 [기여 안내](CONTRIBUTING.md)에 따라 별도로 확인한다.

### 선택 시험 · 실제 생성

**아래 명령은 실제 서버에 작업을 제출한다.** [서버와 모델](docs/runtime.md)을 준비하고 필요한 시험 하나만 선택한다. 앱에 저장한 연결 설정을 가져오지 않는다. 예시의 `--server 8188`은 `127.0.0.1:8188`을 뜻한다. 실제 ComfyUI 0.49.0 포트와 `--models` 뒤의 로컬 모델 폴더 절대 경로를 확인한다. 서버에 입력·결과와 실행 이력이 남을 수 있다.

문구로 캐릭터와 배경 2장을 생성한다.

~~~powershell
cargo run --release --locked -p gameart-engine --example smoke -- --generate --server 8188 --models "$PWD\.runtime\ComfyUI\models" "$PWD\.local\samples"
~~~

코드로 만든 시험용 풍경을 참조해 1장을 편집한다.

~~~powershell
cargo run --release --locked -p gameart-engine --example smoke -- --edit --server 8188 --models "$PWD\.runtime\ComfyUI\models" "$PWD\.local\edit"
~~~

가로와 세로의 경계 크기에서 2장을 생성한다.

~~~powershell
cargo run --release --locked -p gameart-engine --example smoke -- --edges --server 8188 --models "$PWD\.runtime\ComfyUI\models" "$PWD\.local\edges"
~~~

다른 작업이 없는 전용 서버에서 11장 생성 시간을 측정한다. 이 명령은 서버의 모델 캐시를 자동으로 비우지 않는다.

~~~powershell
cargo run --release --locked -p gameart-engine --example benchmark -- --server 8188 --models "$PWD\.runtime\ComfyUI\models" "$PWD\.local\benchmark"
~~~

### 캐릭터 자동 제작 회귀 시험

사용 권한이 있는 정면 전신 PNG 경로를 지정한다. 기준본마다 독립된 시험 프로젝트에서 6장을 생성하고 미달한 컷을 한 번씩 재시도한다. **기준본 한 개당 최대 12장**이다.

~~~powershell
cargo run --release --locked -p gameart-engine --example automatic -- --server 8188 --models "$PWD\.runtime\ComfyUI\models" "C:\art\front.png"
~~~

시작 시드는 기본 8302이며 PowerShell에서 실행 전에 `$env:GAMEART_QA_SEED = "92741"`처럼 바꿀 수 있다. 콘솔에 표시된 `.local/automatic` 하위 실행 폴더에서 프로젝트별 JSON 보고서와 `summary.json`을 확인한다. 여섯 장의 원본과 재생성 관계, 최종 PNG의 SHA-256을 검사한다. `passed`는 기초 검사 통과 건수, `manual`은 사람이 확인해야 할 건수, `retries`는 재생성 횟수다. 시험이 정상 종료돼도 `manual`이 0보다 클 수 있다.

기준본 하나가 완료될 때마다 누적 결과가 저장된다. 마지막 캐릭터까지 완료하면 같은 폴더에 `review.html`이 자동으로 생성된다. 페이지 생성 시 저장된 기준본 PNG와 재생성 전후 결과의 SHA-256을 확인한다. 이전 기록에 해시가 없으면 확인하지 못한 이미지 수를 표시한다. 실행 도중 완료된 캐릭터만 먼저 보거나 페이지를 다시 만들려면 아래 명령에 실행 폴더 이름을 넣는다. GPU가 필요 없고 이미지 파일은 상대 경로로 연결된다.

~~~powershell
$runId = Read-Host "실행 폴더 이름(UUID)"
cargo run --locked --offline -p gameart-engine --example review_run -- $runId
~~~

페이지에서 기준본과 3면도, 표정 3종을 차례로 비교한다. **재생성 전 보기**에서 첫 결과를 확인하고 **수동 검수가 필요한 캐릭터만 표시**로 미해결 항목을 모아 볼 수 있다.

시드별 결과를 한 화면에서 비교하려면 실행 폴더 이름을 두 개 이상 지정한다. 저장된 기준본 PNG의 내용이 같은 결과끼리 묶어 `.local/automatic/compare-*.html`을 만든다. **3면도**와 **표정**을 전환할 수 있고 한 실행에서라도 수동 확인이 필요하면 비교 대상 전체가 필터에 남는다. 실행마다 적용된 프로그램 버전과 검사 기준이 다를 수 있다.

~~~powershell
$first = Read-Host "첫 실행 폴더 이름(UUID)"
$second = Read-Host "두 번째 실행 폴더 이름(UUID)"
cargo run --locked --offline -p gameart-engine --example review_run -- $first $second
~~~

## 코드와 설계

- [studio](crates/studio/src/lib.rs)는 모델 검증 규칙, 프로젝트별 SQLite, 대기열 선점, 참조 사본과 검수를 담당한다.
- [engine](crates/engine/src/lib.rs)은 가중치·서버 진단, 기획, GPU 잠금, 추론, PNG 보관과 시안·납품 출력을 담당한다.
- [desktop](apps/desktop/src)는 React·TypeScript 화면이며 [Tauri 2 명령](apps/desktop/src-tauri/src/main.rs)을 통해서만 엔진에 접근한다.
- [워크플로](workflows)는 고정된 공식 템플릿의 Distilled 경로를 [API 형식으로 변환](scripts/export-workflow.mjs)한 결과다. 모델 이름과 노드 연결을 변경했다면 해시와 실기기 호환성을 다시 확인해야 한다.
- 기준 문서는 [요구사항](docs/01_Requirements_KO.md), [설계서](docs/02_Design_KO.md), [개발 순서](docs/03_Codex_Start_KO.md)다.

# GameArt Studio

한국어로 캐릭터와 배경을 기획하고 Windows PC에서 FLUX.2 Klein 4B Distilled로 생성하는 Rust 데스크톱 앱이다. 프로젝트별로 스타일, 시드, 기준본, 검수와 권리 판정을 관리하고, 채택본을 PNG·무손실 WebP와 게임용 manifest로 내보낸다. [진행표](docs/progress.md)와 [실기기 종합 시험](docs/rehearsal.md)에 검증 범위와 남은 출시 조건을 기록했다.

## 게임 제작에서의 장점과 한계

여러 NPC의 대화용 초상화나 캐릭터 시트를 반복해서 만드는 1인 개발자와 소규모 팀에 특히 유용하다.

- 정면 전신 한 장으로 **3면도와 표정 3종**을 만들고, 기초 검사를 통과하지 못한 컷만 한 번 더 생성한다.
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

## 이 PC에서 실행

기존 앱의 작업이 끝나면 창을 닫고 [Start-GameArt.cmd](Start-GameArt.cmd)를 실행한다. 기본 포트 8188에 서버가 없으면 전용 ComfyUI를 최소화된 콘솔로 실행한 뒤 앱을 연다. 실행기는 `target\desktop-052\release\gameart.exe`를 먼저 찾고, 없으면 기존 `target\desktop-051\release`, `target\desktop-05\release`, `target\desktop-04\release`, `target\desktop-03\release`, `target\desktop\release`, `target\release` 순으로 찾는다. 서버는 앱과 독립적으로 실행된다. 전용 콘솔은 작업을 마친 후 Ctrl+C로 종료할 수 있다. 기존 프로젝트는 처음 열 때 스키마가 갱신되므로 구버전과 번갈아 열지 않는다.

1. 환경 점검에서 본체, 인코더, VAE의 SHA-256과 ComfyUI 그래프를 확인한다. 최초 실행에는 16 GB 이상의 파일을 읽는다. LM Studio 연결은 선택 사항이다.
2. 프로젝트에 화풍과 제외 요소를 저장한다. **작업실**에서 캐릭터나 배경을 선택하고 프롬프트를 쓴다. **기획·트렌드**에서 직접 등록한 자료를 비교하거나 로컬 LLM을 선택할 수 있다.
3. 시점과 시드 조합을 펼쳐 원하는 항목만 선택한다. 초기값 **시뮬레이션**은 이미지가 생기지 않는다. 환경 검사 통과 후 **실제 생성**을 선택하면 GPU에서 순서대로 처리한다.
4. 캐릭터와 배경 모두 [참조 이미지로 시작하기](docs/reference-images.md)를 지원한다. 권한을 확인한 PNG, JPEG, WebP 한 장을 편집에 쓸 수 있다.
5. **이미지 검수**에서 확대·비교하고 채택, 수정, 반려 이력을 남긴다. **삭제**하면 휴지통으로 이동하고, **복원**하면 원본과 검수 기록을 다시 사용할 수 있다. 채택한 정면 전신에서 파생할 때는 의상 장식과 무기 형태·위치를 따로 지정한다. [표정만 변경과 후면 장비 영역 보존](docs/character-gear.md)을 사용해 기준본에서 유지할 부분을 정한다. 수정 요청에서는 지시 사항을 이어받는다.
6. 내부 시안은 검토 근거와 함께 별도 출력한다. 게임용 납품은 이미지와 모든 상위 출처에 대해 담당자가 용도와 근거를 기록하고 승인해야 한다. [권리 검토와 출력 절차](docs/delivery.md)에 마스크, 피벗, 구성 파일 및 복원 시 동작을 정리했다.
7. **백업·복원**에서 현재 프로젝트를 저장한다. 복원은 새 프로젝트를 만들고, 대기열을 정지하고, 과거 납품 승인을 보류한다.

기본 데이터 경로는 `%LOCALAPPDATA%\studio.gameart.klein\projects\<프로젝트 UUID>`다. 원본은 `originals/`, 참조 사본은 `refs/`, 시안은 `exports/`에 있다. 원본과 DB를 따로 이동하지 않는다. 프로젝트와 ComfyUI 이력에는 프롬프트와 내부 자료가 남을 수 있다.

## 기준본 한 장으로 캐릭터 제작하기 · 0.5.2

1. **작업실 → 캐릭터**에서 사용 권한이 있는 정면 전신 PNG를 등록한다. 한 명이 중앙에 서 있고 머리부터 발끝까지 보이는 세로 그림을 사용한다. 폭은 256픽셀 이상이어야 하며 배경은 단색, 장비와 가장자리 사이에는 여백이 있는 편이 좋다.
2. 참조 편집 환경 점검이 끝나면 **실제 생성**을 선택하고 시작 시드를 확인한다. **기준본 자동 제작 · 6장**을 누르면 정면·측면·후면과 미소·놀람·찡그림을 등록한다. 현재 수동 문구나 영역 설정은 적용되지 않는다.
3. **작업 대기열**에서 자동 검사 결과를 확인한다. 미달한 컷만 한 번 더 만든다. 재생성 시드는 시작 시드에 정면·측면·후면·미소·놀람·찡그림 순서로 각각 1~6을 더한다. 처음 만든 6장을 포함해 최대 12장이다. 두 번째 결과도 미달하면 **확인 필요**에서 검수한다.
4. **이미지 검수**에서 이미지를 열고 **비교할 이미지**로 기준본, 후면용 반전 참조 또는 재생성 전후 결과를 대조한다. 얼굴과 안경, 의상 문양, 장비 개수·위치, 손과 손잡이의 연결을 확인한다.
   보호 영역이 있는 결과는 **후면 장비 보호 범위 표시** 또는 **표정 편집 범위 표시**를 켜면 검수 이미지에 경계가 나타난다. 겹쳐 보기와 확대에도 적용되며 저장된 PNG에는 선이 들어가지 않는다.
   **기준본과 시작 시드**를 선택하면 같은 기준본·스타일 버전·시작 시드의 자동 제작 결과를 정면부터 표정까지 순서대로 모아 본다. 같은 조건을 여러 번 실행하면 한 목록에 나온다. **재생성 전 원본 숨기기**는 재생성 결과가 검수 목록에 있을 때만 이전 이미지를 가린다. 원본은 삭제되지 않는다.

0.5.2에서는 자동 검사가 끝날 때까지 **대기·진행**에 표시된다. **이미지 검수**에서 **기초 검사 통과 · 미검수**를 선택하면 아직 사람이 검수하지 않은 통과 결과만 보인다. **수동 검수 필요**는 미해결 항목을, **자동 재생성**은 다시 만든 이미지를 검수 여부와 관계없이 보여 준다. 휴지통에 있는 이미지는 세 필터에서 제외된다.

분석은 색과 윤곽을 이용한다. 복잡한 배경, 가려진 무기, 작은 장식이나 여러 사람이 있는 그림에서는 오인할 수 있다. 기초 검사 통과는 채택이나 납품 승인을 의미하지 않는다. 필요한 경우 [수동 보호 영역과 장비 설정](docs/character-gear.md)을 사용한다.

## 새 Windows PC에서 준비

Rust MSVC와 C++ 빌드 도구, WebView2, Node.js와 npm이 필요하다. 이 PC의 검증 버전은 Rust 1.100.1, Node.js 26.14.0, npm 11.21.3이다. GPU 실행에는 Python 3.12와 NVIDIA 환경이 추가로 필요하다. [설치 절차 및 가중치 출처](docs/runtime.md)를 확인한다. 본체 파일은 다운로드 폴더나 저장소 최상위에 직접 준비한다. 모델 가중치와 앱 실행 파일은 Git에 포함하지 않는다.

~~~powershell
npm --prefix apps/desktop ci
npm --prefix apps/desktop run build
$env:CARGO_TARGET_DIR = "$PWD\target\desktop-052"
cargo build --release --locked -p gameart --features custom-protocol
# GPU를 쓸 때 한 번만 실행한다. 경로가 다르면 Python 3.12 실행 파일을 지정한다.
pwsh -File scripts/Setup-Comfy.ps1 -Python python
.\Start-GameArt.cmd
~~~

앱 개발 모드는 `npm --prefix apps/desktop run tauri -- dev`로 실행한다. GPU 없이도 프로젝트, 조합 계획, 대기열 복구를 시험할 수 있다. 로컬 ComfyUI에는 `127.0.0.1`을 통해서만 접속한다. 앱 자체는 모델이나 외부 자료를 다운로드하지 않는다.

### 설치 파일 만들기

~~~powershell
$env:CARGO_TARGET_DIR = "$PWD\target\desktop-052"
npm --prefix apps/desktop run tauri -- build --bundles nsis -- --locked
~~~

`target\desktop-052\release\bundle\nsis`에 사용자별 Windows x64 설치 파일을 만든다. 한국어와 영어를 선택할 수 있다. 앱과 [라이선스 목록](docs/licenses.md), 글꼴·워크플로 고지를 포함한다. 모델, Python, ComfyUI와 LM Studio는 별도로 준비한다. 설치본에서는 서버를 먼저 실행하고 **환경 점검**에서 실제 ComfyUI의 `models` 폴더를 지정한다. 개발 빌드와 설치본은 같은 사용자 데이터 폴더를 사용한다.

## 검증

~~~powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run test:ci
npm --prefix apps/desktop run build
node scripts/license-inventory.mjs --check
~~~

앱을 열어 둔 상태에서도 아래처럼 다른 데이터 폴더를 지정해 검사할 수 있다. 각 실행은 새 시험 프로젝트를 만든다. 실제 생성은 해당 옵션으로 명시할 때만 동작한다.

~~~powershell
cargo run --release --locked -p gameart-engine --example smoke -- --simulate "$PWD\.local\simulation"
cargo run --release --locked -p gameart-engine --example smoke -- --generate "$PWD\.local\samples"
cargo run --release --locked -p gameart-engine --example smoke -- --edit "$PWD\.local\edit"
cargo run --release --locked -p gameart-engine --example smoke -- --edges "$PWD\.local\edges"
cargo run --release --locked -p gameart-engine --example benchmark -- "$PWD\.local\benchmark"
~~~

### 캐릭터 자동 제작 회귀 시험

사용 권한이 있는 정면 전신 PNG 경로를 지정한다. 여러 파일을 지정하면 각각 독립된 시험 프로젝트에서 실행한다.

~~~powershell
cargo run --release --locked -p gameart-engine --example automatic -- "C:\art\front.png"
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

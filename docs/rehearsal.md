# 실기기 검증 기록

## 0.2.0 기준 장비와 종합 시험

2026-12-21, Windows 11, RTX 5070 Ti 16GB, ComfyUI 0.49.0에서 [고정한 세 가중치](runtime.md)와 [생성](../workflows/text_v1.manifest.json)·[참조 편집](../workflows/edit_v1.manifest.json) 그래프를 사용했다. 모든 시험은 기존 업무 프로젝트에서 분리했다. **검수자와 권리 판정은 기능 시험용 가상 데이터다.** 실제 외부 납품 승인으로 사용할 수 없다.

## 17건 종합 시나리오와 추가 생성

[시험 코드](../crates/engine/examples/scenario.rs)의 등대지기와 해안 마을을 사용했다. 전신 2번과 낮 배경 1번을 기준본으로 골랐다. 3면도는 각 방향에서 2번을 선택했다. 두 번째 실행에서 3면도 지시를 더 구체적으로 작성하고 복원 후 과거 권리 승인이 보류되는지도 검사했다.

| 구분 | 원본 크기 | 시드 | 생성 수 / 채택 수 |
|---|---|---|---:|
| 캐릭터 전신 | 832×1216 | 8101~8104 | 4 / 1 |
| 낮 배경 | 1280×720 | 8201~8202 | 2 / 1 |
| 정면·왼쪽·후면 | 832×1216 | 각 8301, 8302 | 6 / 3 |
| 미소·놀람·찡그림 | 1024×1024 | 각 8401 | 3 / 3 |
| 밤·안개 | 1280×720 | 8501, 8502 | 2 / 2 |

- 최초 17건의 엔진 시간 합계는 74.131초다. 측면과 후면에서 후드 모양과 등불 방향이 원본과 달랐다.
- 추가 17건은 72.552초다. 후드를 머리에 쓴 모습과 관찰자 기준 등불 방향을 명시하니 각 방향에서 후드가 유지됐다. 후면의 등불이 손으로 옮겨가고 인물 높이도 달라져 최종 캐릭터 시트에는 추가 수정이 필요하다.
- 은발과 코트 색을 유지하면서 표정 3종이 구분됐다. 낮과 밤, 안개에서 등대와 해안선, 길의 상대 위치는 유지됐으나 창문과 나무 등 세부 형태에는 차이가 있었다. 정확한 타일 정렬이나 동일 인물 여부를 자동 보증하지 않는다.
- 별도 극단 비율 시험에서 512×1536 캐릭터와 1536×512 배경은 각각 약 3.3초, 2.7초에 생성됐다. 부츠가 프레임 안에 남고 파노라마에 보행로가 이어졌다. 세로형에서 등불은 허리 대신 손에 그려졌다.
- 합계는 개별 작업의 엔진 시간이다. 진단, 검수, 납품 과정과 화면 조작 시간은 제외했다. VRAM은 [별도 성능 시험](queue-validation.md)에서 계측했다.

## 출력·권리·복원

두 실행에서 각각 17건이 완료되고 원본 34개의 SHA-256이 각 프로젝트의 DB와 일치했다. 미검토 상태의 출력을 차단한 다음 시험용 판정을 입력해 전신·3면도 PNG 4개, 512×512 표정 PNG 3개, 배경 WebP 3개를 출력했다. 두 ZIP 모두 CRC 검사와 내부 출력 해시 대조를 통과했다. ZIP에서 다시 읽은 12개 파일이 전달 폴더와 바이트 단위로 같았다.

허용된 공개 파일은 채택 이미지 10개와 `manifest.json`, `credits.txt`였다. PNG에는 IHDR, IDAT, IEND만, WebP에는 VP8L만 포함됐다. 생성 프롬프트, 워크플로와 검토 기록은 공개 파일에서 제외했다. 두 번째 시험 ZIP의 SHA-256은 `be1de268da28c1675360830f9e5d187213aa37e3b8157e5522d9673dae15caa0`이다. 자동 시험에서는 반투명 경계, 투명·불투명 영역, 자르기와 여백, 마스크 판정 및 EXIF 제거도 별도로 확인한다.

프로젝트마다 34개 파일을 백업하고 새 UUID 경로로 복원했다. 작업 17건과 채택본 10개의 해시·부모 연결을 대조했다. 두 번째 실행에서 복원 직후 과거 승인에 의한 재납품 차단을 확인했다. 원본 프로젝트의 전신 권리를 철회하면 캐릭터 파생본이 포함된 묶음이 차단되고 무관한 낮 배경 권리는 유지됐다.

### 재현 방법

저장소 루트의 새 PowerShell에서 한 단계씩 실행한다. **처음 두 단계는 실제 생성**이며 지정한 로컬 ComfyUI에 입력·결과와 이력이 남을 수 있다. 앱의 저장 설정은 사용하지 않는다. [서버와 모델](runtime.md)을 확인해 포트 번호와 `models` 폴더 절대 경로를 지정한다. 아래 경로는 전용 서버 기준이다.

먼저 `bases`로 전신 4장과 낮 배경 2장을 만든다.

~~~powershell
$port = Read-Host "ComfyUI 포트 번호"
$models = "$PWD\.runtime\ComfyUI\models"
cargo run --release --locked -p gameart-engine --example scenario -- bases --server $port --models $models
~~~

`.local/scenarios/<세션>/projects/<프로젝트>/originals`에서 결과를 확인한다. 같은 PowerShell에서 `derive`로 파생본 11장을 만든다. 예시는 전신 2번과 낮 배경 1번을 사용한다.

~~~powershell
$session = Read-Host "출력된 session UUID"
cargo run --release --locked -p gameart-engine --example scenario -- derive --server $port --models $models $session 2 1
~~~

마지막 `verify`는 GPU와 서버 없이 해당 시험 프로젝트에서 가상 승인·철회, 출력, 백업·복원을 검사한다. 예시는 세 방향에서 모두 2번을 선택한다.

~~~powershell
cargo run --release --locked -p gameart-engine --example scenario -- verify $session 2 2 2
~~~

## GPU 메모리 부족과 축소 재시도

테스트 서버만 PyTorch CUDA 할당량을 장치 용량의 1%로 제한했다. 1024×1024 작업에서 742MiB 할당 시 실제 `torch.OutOfMemoryError`가 발생했다. 다른 프로세스의 할당량은 바꾸지 않았다. 엔진은 `GPU_OOM`으로 분류해 대기열을 정지했다. 같은 크기로 축소 승인을 시도하자 거부했고, 명시적으로 768×768을 승인한 뒤에도 재개 전에는 실행되지 않았다.

원래의 8188 서버에서 같은 시드 706198과 원래 작업 ID를 참조하는 새 작업을 완료했다. 첫 시도 6,788ms, 재시험 5,970ms, PNG SHA-256은 두 번 모두 `59ce7aa0428b721b087270e72dd8d4995f3789083c66f8e76c577290db3197ab`였다. 원래 실패 기록은 유지됐다. 축소 시험은 정상적인 자원 제한의 서버에서 했다. 장치 전체를 고갈시키거나 제한된 서버의 동일 조건에서 축소만으로 복구되는지 시험하지는 않았다.

전용 서버가 비어 있고 다른 GPU 작업이 없을 때만 재현한다. **실제 요청은 제한 서버에 1건, 예상한 메모리 오류 후 정상 서버에 축소본 1건**이다. 결과와 실행 이력이 남을 수 있다. 측정 시 전용 서버의 유휴 모델 캐시도 해제했다. `--server`에는 **축소 재시도용 정상 서버**의 포트를 입력한다. 스크립트가 별도 프로세스에서 CUDA 할당량을 제한하고 임시 포트를 선택한다. 두 포트가 같으면 시험을 중단한다.

~~~powershell
cargo build --release --locked -p gameart-engine --example gpu_limit
$port = Read-Host "정상 ComfyUI 서버 포트 번호"
$models = "$PWD\.runtime\ComfyUI\models"
.\.runtime\venv\Scripts\python.exe scripts/test-gpu-limit.py --server $port --models $models
~~~

## Windows 화면과 설치 파일

[WebView2 통합 시험](../apps/desktop/src-tauri/src/native_test.rs)은 임시 프로필과 숨겨진 창에서 프로덕션 프런트엔드와 Tauri 명령을 연결한다. 프로젝트 생성, 스타일 v2 저장과 이력 확인, 512×512 PNG 파일 입력과 사용 허가, 대기열, 백업·복원을 확인한다. 연결할 서버가 없는 포트에서 시뮬레이션을 실행한 경우와 실제 GPU 참조 편집 중인 경우 모두 일시정지 클릭 후 재개 버튼이 나타날 때까지 31ms가 소요됐다. 검사 주기는 30ms다. 실제 생성에서는 검수 갤러리 이미지의 디코딩도 확인했다. 입력은 WebView의 File 객체를 사용했다. Windows 탐색기 대화상자 클릭이나 육안 배치 검증은 포함되지 않는다.

~~~powershell
npm --prefix apps/desktop run build
$env:GAMEART_GPU_SMOKE = "0"
$env:GAMEART_IDEAS_SMOKE = "0"
cargo test --locked --release -p gameart --features custom-protocol standalone_webview -- --ignored --nocapture
~~~

**선택 시험**으로 GPU 참조 편집을 실제로 한 건 실행할 때만 다음 블록을 사용한다. 기본 로컬 서버에 예시 입력과 결과, 이력이 남을 수 있다.

~~~powershell
if ($env:GAMEART_AUTO_PNG) { throw '자동 제작용 참조 경로가 설정되어 있습니다. 별도 PowerShell에서 진행하세요.' }
$env:GAMEART_GPU_SMOKE = "1"
try {
    cargo test --locked --release -p gameart --features custom-protocol standalone_webview -- --ignored --nocapture
} finally {
    Remove-Item Env:GAMEART_GPU_SMOKE
}
~~~

### 기준본 한 장으로 자동 제작 시험

로컬 ComfyUI와 검증된 가중치가 필요하다. 저장소 루트에서 사용 허가를 받은 단색 배경의 세로 전신 PNG를 지정한다. 아래 예제는 별도 시험용 PowerShell 세션에서 실행한다. 테스트는 임시 프로젝트에 파일을 등록하고 사용 권한 확인란을 선택한다. 실사용 프로젝트는 열지 않는다. 실제 GPU 생성은 최초 6장에 컷당 재시도 1회까지 허용한다.

~~~powershell
npm --prefix apps/desktop run build
$env:GAMEART_AUTO_PNG = (Resolve-Path -LiteralPath '.\front.png').Path
$env:GAMEART_GPU_SMOKE = "1"
try {
    cargo test --locked --release -p gameart --features custom-protocol standalone_webview -- --ignored --nocapture
} finally {
    Remove-Item Env:GAMEART_AUTO_PNG, Env:GAMEART_GPU_SMOKE
}
~~~

이 모드는 기본 일시정지·삭제·복원 시험 대신 시드 8302로 **기준본 자동 제작**을 실행한다. 작업 대기열에서 각 결과의 자동 검사가 끝날 때까지 기다리고, 검수 목록과 상세 창에서 판정과 PNG를 확인한다. 재생성된 컷이 있으면 해당 원본에서 비교 목록의 자동 재생성 결과를 선택한다. 로그의 `jobs`는 재시도를 포함한 총 작업 수이고 `retries`는 재시도 수다. `QA:PASS`는 검수 흐름이 작동했다는 뜻이다. 도안 일치와 납품 여부는 별도로 검수한다.

NSIS 설치 파일은 6,194,082바이트, SHA-256은 `1f1800b7f7cd03aa5901abf252bac2a73832df5b2bc1b8724324f453dcd6599b`였다. 7-Zip으로 압축 무결성을 확인하고 실행 파일과 문서 4개를 추출했다. 실행 파일은 Tauri의 설치 형식 표기 세 바이트만 단독 빌드와 달랐고 문서 4개는 완전히 일치했다. 서명, 별도 PC의 신규 설치·업데이트·제거 및 실제 외부 고객 자료 검수는 이번 시험에 포함하지 않았다.

## 10단계 작은 창과 응답 시간

2026-12-22에 0.5.5 기반 소스에서 [창 설정](../apps/desktop/src-tauri/tauri.conf.json)을 조정했다. 이전 최소 크기 1080×720은 1366×768 화면에서 125%로 확대하면 사용 가능한 높이를 초과했다. 기본 크기 1400×920은 유지하고 시작할 때 작업 영역에 맞춰 줄인다. 최소 클라이언트 크기는 840×400이다. [작은 화면용 스타일](../apps/desktop/src/responsive.css)에서 메뉴 간격을 줄이고, 세로 공간이 좁으면 미리보기 하단의 실행 버튼까지 스크롤할 수 있게 했다.

Windows의 실제 화면은 1920×1080, 작업 영역은 1920×1032, 시스템 배율은 100%였다. 제목 표시줄·작업 표시줄 여유를 두고 창 크기를 정한 뒤 **숨긴 WebView2 시험 프로세스에만 배율을 지정했다**. 아래 표의 CSS 크기와 배율은 앱에서 읽은 `innerWidth`, `innerHeight`와 `devicePixelRatio`다. 1366×768 실물 모니터, Windows 자체의 DPI 전환, 서로 다른 DPI의 모니터 간 창 이동은 미검증이다.

| 가정한 화면 | 요청한 창 크기 | WebView2 배율 | 관측한 CSS 크기 | 일시정지 응답 |
|---|---|---:|---|---:|
| 1366×768 | 1325×638 | 125% | 1060×511 | 32ms |
| 1366×768 | 1320×615 | 150% | 880×410 | 30ms |
| 1920×1080 | 1750×950 | 125% | 1400×760 | 31ms |
| 1920×1080 | 1875×930 | 150% | 1250×620 | 32ms |

추가로 100%에서 840×400, 880×410, 1060×510, 1250×620, 1400×760을 시험했다. 4096×2560을 요청했을 때는 실제 작업 영역에 맞춰 1896×977로 줄었다. 100% 여섯 조건의 일시정지 응답은 각각 31ms였다.

각 조건에서 [실제 화면 흐름](../apps/desktop/src-tauri/src/native_test.js)으로 임시 프로젝트를 만들고 저메모리 모의 작업 13건을 처리했다. 메뉴, 편집기, 대기열, 환경 점검, 백업·복원 등을 진행하며 패널의 가로 넘침과 스크롤 후 버튼 중앙의 클릭 가능 여부를 37차례 확인했다. 모든 조건이 통과했다. 일시정지는 클릭부터 재개 버튼이 DOM에 나타난 것을 확인하기까지 30ms 간격으로 관측한 단일 측정값이다. 실제 GPU 작업 중단 시간과 대형 프로젝트의 성능은 별도로 확인해야 한다.

### 화면 시험 재현

별도 PowerShell 창에서 저장소 루트를 연다. Windows 배율 100%에서 아래 명령으로 렌더링 배율 네 가지 조합을 시험한다. 사용 중인 작업 영역에 따라 요청 크기가 줄어들 수 있다. 시험 로그의 `viewport`와 `dpr`을 실제로 확인한 결과로 기록한다.

~~~powershell
npm --prefix apps/desktop run build
if ($LASTEXITCODE) { throw 'UI 빌드 실패' }
$env:GAMEART_GPU_SMOKE = '0'
$env:GAMEART_IDEAS_SMOKE = '0'
$previous = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
try {
    foreach ($case in '1325x638/1.25','1320x615/1.5','1750x950/1.25','1875x930/1.5') {
        $size, $scale = $case.Split('/')
        $env:GAMEART_TEST_VIEWPORT = $size
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--force-device-scale-factor=$scale"
        cargo test --release --locked -p gameart --features custom-protocol standalone_webview -- --ignored --nocapture
        if ($LASTEXITCODE) { throw "화면 시험 실패 $case" }
    }
} finally {
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $previous
    Remove-Item Env:GAMEART_TEST_VIEWPORT -ErrorAction SilentlyContinue
}
~~~

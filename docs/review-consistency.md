# 캐릭터 3면도와 표정 검수

이 문서는 0.3.0에서 추가한 참조 방법과 시험 결과를 다룬다. 0.4.0의 [의상 장식·무기·장비 보존과 네 캐릭터 검증](character-gear.md)도 함께 참고한다.

## 같은 기준본에서 만들기

1. 단색 배경에 머리부터 발끝까지 보이는 정면 전신 한 장을 채택한다. **이미지 검수 → 기준본으로 파생 제작**으로 작업실을 연다. 시점별 결과를 다음 시점의 입력으로 이어 쓰면 오류가 누적될 수 있다. 세 시점과 표정은 모두 같은 원본에서 시작한다.
2. **머리**, **모자·후드**, **의상**, **장비**, **본인 기준 좌우**를 확인한다. 후드를 썼다면 색과 착용 상태를 함께 적는다. 등불을 캐릭터의 왼쪽 벨트에 단 경우 장비에는 `brass lantern clipped to the belt`, 좌우에는 `lantern on the left hip`을 쓴다. 부모가 잠근 값은 상속된다.
3. **3면도 선택**으로 정면·왼쪽 측면·후면을 선택한다. 채택한 기준본의 출력 크기로 맞춰지며 시드 한 개로 세 시점을 먼저 비교하는 것이 좋다. **후면용 정면 참조 좌우 반전**은 정면을 기준으로 후면을 만들 때 켠다. 옆모습이나 뒷모습을 입력했다면 해제한다.
4. 같은 기준본에서 **표정 3종**을 누르면 1024×1024 미소·놀람·찡그림을 선택한다. **얼굴·어깨 영역 고정**에서 후드와 옷깃이 정사각형 안에 들어오는지 확인한다. 왼쪽 이미지를 클릭해 중심을 옮기고 크기와 위치를 조정한다. 단색 배경의 세로 전신은 실루엣으로 초기 영역을 제안한다. 제안이 없으면 직접 지정할 수 있다.
5. **실제 생성**을 실행한 후 **이미지 검수**에서 원본, 표정 참조 영역 또는 후면용 반전 참조와 비교한다. **겹쳐 보기**에서 투명도를 조절해 정수리, 눈높이, 옷깃과 허리선을 확인한다. [삭제와 복원](delivery.md#검수에서-제외한-이미지)은 검수 목록과 상세 창에서 사용할 수 있다.

## 참조 처리

기본 캐릭터 시점과 표정 프리셋에 한해 카메라 지시를 추가한다. 왼쪽 또는 오른쪽 허리에 장비가 명확히 지정되면 시점에 따라 보이는 면과 가려지는 면을 구분한다. 양쪽에 장비가 있거나 자유 형식인 경우에는 잠금 문구를 유지한다. 얼굴 영역을 고정할 때 허리 장비가 화면 안으로 따라오는 현상을 줄이기 위해 해당 허리 장비와 좌우 잠금 문구는 초상화 지시에서 제외한다. 작업 기록에는 원래 잠금값이 남는다.

후면은 정면 참조를 좌우로 뒤집고, 표정은 지정한 영역을 잘라서 ComfyUI의 참조 인코딩 단계에 전달한다. 원본 PNG와 기준본 사본은 바뀌지 않는다. 해당 작업에 사용한 좌표와 반전 여부, 그래프 해시를 보관한다. 일반 배경과 사용자 정의 시점에는 이 변환을 적용하지 않는다.

## 2026-12-21 실제 생성 비교

RTX 5070 Ti, ComfyUI 0.49.0, `flux-2-klein-4b.safetensors`에서 0.2.0(`e07191b`)과 0.3.0을 비교했다. 각각 기준본 1장과 파생본 6장을 생성했다. 같은 입력 문구와 시드를 사용했고 두 기준본 PNG의 SHA-256은 `5b24bfbca5fb5ae9bbad738391a306f76613dcf76f9454ddde067c6b8da416ba`였다. 두 버전 모두 파생 6건의 부모, 참조 및 잠금값이 일치했다.

| 확인 항목 | 0.2.0 | 0.3.0 |
|---|---|---|
| 정면·측면·후면 전신 높이 | 748 / 995 / 772px | 748 / 755 / 755px |
| 세 시점 간 최대 높이 차이 | 247px | 7px |
| 기준본 높이 730px와의 최대 차이 | 265px | 25px |
| 후면의 등불 | 화면 오른쪽 | 화면 왼쪽 벨트 |
| 미소·놀람·찡그림의 후드 시작 y | 96 / 97 / 91px | 109 / 109 / 109px |

- 기준본은 832×1216, 시드 8102다. 3면도는 같은 크기로 시드 8302를 사용했다. 표정은 시드 8401, 1024×1024다. 새 표정 참조 영역은 기준본의 왼쪽 위에서 x=256, y=270, 한 변 320px이다.
- 원본 좌상단 배경과 RGB 한 채널이라도 55보다 큰 차이를 보이는 픽셀이 8개 이상인 첫 행과 마지막 행을 찾았다. 높이는 마지막 행에서 첫 행을 빼고 1을 더한다. 이 수치는 이 시험의 단색 배경에서 크기와 여백을 비교하는 용도다.
- 육안으로 은발, 노란 후드, 녹색 코트와 장화, 왼쪽 허리의 등불을 확인했다. 표정 3장은 눈높이와 어깨 구도가 비슷했고 표정 변화가 보였다. 추가로 기준본과 후면 세 장을 생성해 모자·후드 잠금 사용 시 시드 8302, 8301, 8303에서도 등불이 모두 화면 왼쪽 벨트에 남는 것을 확인했다.
- **검증 한계**는 한 캐릭터에 대한 시험이라는 점이다. 후드 주름과 봉제선, 버클 및 단추 모양에는 여전히 차이가 있다. 서로 다른 장비가 많은 캐릭터, 손에 든 소품과 복잡한 배경은 별도 검수한다.

## 재현

[로컬 환경](runtime.md)을 준비하고 저장소 루트의 PowerShell에서 시험을 선택한다. **생성 명령은 지정한 로컬 ComfyUI에 실제 작업을 제출**하며 입력·결과와 이력이 남을 수 있다. 앱의 저장 설정은 사용하지 않는다. 포트와 `models` 폴더 절대 경로를 확인한다. 아래 경로는 전용 서버 기준이다. 실행마다 `.local/consistency`에 별도 프로젝트를 만들며 출력한 `originals` 경로에서 PNG를 열 수 있다.

~~~powershell
$port = Read-Host "ComfyUI 포트 번호"
$models = "$PWD\.runtime\ComfyUI\models"
~~~

기준본 1장, 3면도 3장, 표정 3장으로 **총 7장**을 생성하고 참조 연결을 확인한다.

~~~powershell
cargo run --locked --offline --release -p gameart-engine --example consistency -- --verify --server $port --models $models
~~~

기준본 1장과 후면 3장으로 **총 4장**만 따로 시험할 때 사용한다.

~~~powershell
cargo run --locked --offline --release -p gameart-engine --example consistency -- --rear-check --server $port --models $models
~~~

0.2.0과 비교할 때만 아래 절차로 **추가 7장**을 생성한다. 이전 엔진을 별도 폴더에 추출하고 현재 예제와 서버 인자 처리 코드를 복사한다. `--legacy-input`은 후면 반전과 표정 자르기를 생략한다. 과거의 프롬프트 처리는 이전 엔진에서 재현한다.

~~~powershell
$qa = Join-Path '.local' ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $qa
git archive --format=zip --output="$qa/old.zip" e07191b
Expand-Archive -LiteralPath "$qa/old.zip" -DestinationPath "$qa/old"
New-Item -ItemType Directory -Path "$qa/old/crates/engine/examples/support"
Copy-Item -LiteralPath crates/engine/examples/support/mod.rs, crates/engine/examples/support/server_args.rs -Destination "$qa/old/crates/engine/examples/support/"
Copy-Item crates/engine/examples/consistency.rs "$qa/old/crates/engine/examples/consistency.rs"
cargo run --locked --offline --release --manifest-path "$qa/old/Cargo.toml" -p gameart-engine --example consistency -- --legacy-input --server $port --models $models
~~~

실루엣을 재려면 아래 경로를 생성 시 출력된 폴더로 바꾼다. 각 파일의 이름은 생성 로그의 작업 ID다.

~~~powershell
$images = (Get-ChildItem -LiteralPath '<originals 폴더>' -Filter '*.png').FullName
cargo run --locked --offline --release -p gameart-engine --example consistency -- --measure @images
~~~

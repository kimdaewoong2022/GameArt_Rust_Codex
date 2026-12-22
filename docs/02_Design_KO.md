# 게임 아트 제작 도구 | 시스템·상세 설계서

> 초기 설계 기록이다. 설치할 파일은 [현재 필수 모델 표](runtime.md#필수-모델-3개)를 기준으로 선택한다. 원본 그래프의 Dev VAE와 이 앱에서 확인한 Klein 4B판은 이름이 같지만 해시가 다르다.

**v1.0 · 2026-12-21 · 01_Requirements_KO.md 기준**

## 1. 기술 결정

Rust가 프로젝트, 작업 계획, GPU 사용 순서, 파일, SQLite, 검수, 내보내기를 관리한다. Tauri 2와 React·TypeScript는 한국어 데스크톱 UI를 제공한다. 모델 추론은 별도 로컬 프로세스인 ComfyUI가 담당한다. 따라서 Rust 앱 외에 ComfyUI 실행 환경이 필요하다. 1차에서는 사용자가 이미 실행한 서비스를 연결하며 앱이 종료되어도 외부 프로세스를 강제 종료하지 않는다.

| 영역 | 선택 | 책임과 경계 |
|---|---|---|
| desktop | Tauri 2, React, Vite, Tailwind, shadcn/ui | 명령과 이벤트만 사용한다. 파일 시스템과 추론 서버 직접 접근을 금지한다. |
| domain | Rust, serde, thiserror | 상태 전이, 권리 판정, 변형 조합, 프리셋 검증을 순수 함수로 분리한다. |
| application | Tokio, UUID, tracing | 유스케이스, 단일 GPU 워커, 취소 및 복구를 관리한다. |
| adapters | reqwest, tokio-tungstenite, SQLx SQLite | 로컬 HTTP·WS, SQL 마이그레이션, 테스트 대역을 제공한다. |
| media | image, sha2 | 크기·알파·해시 검증, 썸네일, PNG 및 무손실 WebP 재인코딩을 담당한다. |

저장소에는 Cargo.lock과 웹 패키지 잠금 파일을 커밋한다. 모델·입력 원화·고객 데이터·비밀값은 Git에서 제외한다. 기술 선택은 제안이며 기존 프로젝트가 있으면 먼저 충돌 여부를 보고한다.

~~~mermaid
flowchart TD
    UI["Tauri 화면"] --> APP["Rust 명령 처리"]
    APP --> DB[("SQLite")]
    APP --> PLAN["기획 및 잠금 검증"]
    PLAN --> LM["LM Studio"]
    PLAN --> QUEUE["확정된 작업 큐"]
    QUEUE --> WORK["단일 GPU 워커"]
    WORK --> COMFY["ComfyUI"]
    WORK --> DB
    COMFY --> CHECK["결과 검증 및 저장"]
    CHECK --> LIB["원본 및 파생본"]
    LIB --> REVIEW["사람 검수"]
    REVIEW --> GATE{"승인과 권리 유효"}
    GATE -->|예| OUT["게임용 파일"]
    GATE -->|아니요| HOLD["사유 표시"]
~~~

## 2. 모델 계약 및 준비

| 구성요소 | ComfyUI 모델 루트 기준 경로 | 의도 |
|---|---|---|
| 본체 | diffusion_models/flux-2-klein-4b.safetensors | Black Forest Labs 배포본, 4B distilled. Base·9B·FLUX 3 대체 금지 |
| 텍스트 인코더 | text_encoders/qwen_3_4b.safetensors | 이미지 그래프의 프롬프트 인코딩 |
| VAE | vae/flux2-vae.safetensors | 잠재 표현과 픽셀 사이의 변환 |
| 선택 LLM | LM Studio에서 조회한 실제 모델 ID | 한국어 기획을 영문 지시문으로 변환. Qwen3 4B Instruct GGUF Q4_K_M 후보 |

본체 원본은 [공식 파일](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B/blob/main/flux-2-klein-4b.safetensors)이다. [공식 포인터](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B/raw/main/flux-2-klein-4b.safetensors)의 기준값을 적용한다.

~~~toml
[model]
id = "black-forest-labs/FLUX.2-klein-4B"
revision = "e7b7dc27f91deacad38e78976d1f2b499d76a294"
filename = "flux-2-klein-4b.safetensors"
bytes = 7751105712
sha256 = "ec3d4e733a771f61c052fb4856c48b336c55eaf2c65487c2a1faeb9bbda7a343"
variant = "distilled"

[runtime]
comfy_url = "http://127.0.0.1:8188"
lm_url = "http://127.0.0.1:1234"
gpu_concurrency = 1
batch_size = 1
~~~

URL은 설정 예시다. Desktop과 수동 설치의 포트가 다를 수 있으므로 실제 실행 주소로 진단한다. 사용자 다운로드 폴더의 정확한 파일명을 우선 탐색하고 부분 파일·HTML 응답·심볼릭 링크 우회를 거부한다. 큰 파일은 스트리밍 해시로 확인한다. 모델 루트 등록 또는 사용자 선택 복사를 지원한다. 원본 이동·중복 다운로드·기존 파일 덮어쓰기는 하지 않는다.

인코더와 VAE는 [Comfy 공식 그래프](https://github.com/Comfy-Org/workflow_templates/blob/main/templates/image_flux2_klein_text_to_image.json)의 링크로 출처를 확인한다. 설치 시 각 파일의 배포 리비전, 공식 해시, 약관과 원출처를 따로 기록한다. 검증된 해시가 없으면 미검증 표시를 유지한다. LM Studio의 GGUF는 이 인코더와 교체할 수 없다. 본체만 확보한 상태는 MODEL_ONLY이며 READY에서만 생성한다.

**진단 순서** ① 저장 공간과 임시 폴더 쓰기 ② 모델별 크기·해시 ③ 서버와 GPU ④ 설치 노드·선택 가능 모델명 ⑤ 그래프 입출력 계약 ⑥ 직접 요청한 1장 시험 생성. 대용량 검사는 UI와 분리한다. 모델 경로·수정 시각·길이 변경 시 캐시를 무효화한다.

## 3. 화면과 데이터 연결

| 화면 | 주요 조작 | Rust 명령 예 | 요구사항 |
|---|---|---|---|
| 설정 | 경로·포트 지정, 파일 검증 | diagnose, verify_model | FR-01, 14 |
| 프로젝트·트렌드 | 스타일 복제, 자료 등록, 적용 비교 | save_style_revision, add_trend | FR-02, 03 |
| 작업실 | 고정·변경 속성 설정, 프롬프트 확정, 조합 체크 | plan_asset, preview_batch, enqueue_batch | FR-04~08 |
| 작업 큐 | 진행률, 일시정지, 취소, 복구 | pause_queue, cancel_job, reconcile | FR-09, 14 |
| 에셋 검수 | 기준본 비교, 검수 이력, 출처 연결 | review_asset, record_license | FR-10~12 |
| 납품 | 사전 점검, 변환, 증빙 분리 | preflight_export, export_assets | FR-13, 15 |

UI에는 UUID만 전달하고 경로는 Rust가 프로젝트별로 해석한다. 이벤트 job_changed에는 job_id, attempt, sequence, state, stage, done, total, error_code만 넣는다. 이전 sequence 이벤트는 무시한다. 재접속 시 DB 스냅샷을 새로 가져온다.

## 4. 기획 자동화와 게임용 워크플로

### 4.1 기획 계약

로컬 LLM은 GET /v1/models로 조회한 ID와 POST /v1/chat/completions를 사용한다. 입력은 프로젝트 규칙, 기준본의 잠금값, 변경점, 선택한 트렌드 요약, 출력 규격으로 한정한다. 외부 자료는 데이터로 표시하고 자료 속 명령문이나 URL을 실행하지 않는다. 이미지 분석이 필요하면 별도 비전 모델 지원을 검사한다. 텍스트 전용 LLM에 픽셀을 보내지 않는다.

시스템 지시문 예시

> 한국어 게임 아트 기획을 읽고 이번 작업의 변경점과 유지할 요소를 구분하라. 제공된 트렌드 ID만 사용하라. 화면 속 배치와 광원, 재질을 구체적으로 쓰고 영문 프롬프트와 한국어 요약을 JSON 한 개로 반환하라. 잠금과 충돌한 요청은 conflicts에 기록하라. 외부 연결과 파일 조작을 지시하지 마라.

~~~json
{
  "summary_ko": "등대지기의 표정만 놀란 얼굴로 변경",
  "prompt_en": "Keep the same lighthouse keeper, short silver hair, moss-green coat and brass seed lantern on the character's left hip. Change only the facial expression to mild surprise. Preserve the original camera angle, framing and painted paper texture.",
  "trend_ids": ["paper-01"],
  "conflicts": []
}
~~~

serde 구조체는 알 수 없는 필드와 빈 prompt_en을 거부한다. 4000자 한도, 트렌드 ID 부분집합, conflicts 비어 있음, 요청 속성 잠금 일치를 검증한다. 오류 한 번 보정 후 수동 전환한다. 모델명·노드·출력 경로·시드·해상도는 Rust가 결정한다. 의미상의 누락은 제출 전 검토 화면에서 확인한다.

### 4.2 작업별 그래프

| 그래프 | 입력 | 잠금 및 출력 |
|---|---|---|
| text_v1 | 영문 프롬프트, 폭·높이, 시드 | 기준본이나 배경 1장 |
| edit_v1 | 승인된 참조 1장, 변경 문구, 시드, 지원 크기 | 인물·장비·구도 유지 또는 배경 시간대 변경 |
| post_v1 | 승인할 원본, 선택 마스크, 출력 프로필 | Rust에서 파생 PNG·WebP와 피벗 작성 |

기준본은 정면 전신과 단순한 단색 배경으로 만든다. 파생본은 같은 승인본에서 분기하여 연속 편집으로 생기는 외형 변화를 줄인다. 화면 좌우와 캐릭터 본인의 좌우를 구분한다. 배경 파생본은 지평선, 건물 모서리와 진입로를 고정하고 광원·날씨만 변경한다. 각 결과는 검수 전까지 후보이다.

- [공식 워크플로 안내](https://blog.comfy.org/p/flux2-klein-4b-fast-local-image-editing)에서 4B distilled 생성 및 편집 그래프를 각각 실기기에서 실행한 후 **API 형식**으로 내보낸다. UI 템플릿 JSON을 그대로 전송하지 않는다.
- 그래프별 manifest에 API JSON 해시, ComfyUI 버전, 노드 ID, class_type, 입력 키, 값 타입, 허용 범위, 출력 노드 ID를 기록한다. 실제 내보낸 그래프에서 확인한 값만 사용한다. 번호를 추측하지 않는다.
- GET /object_info와 대조한 뒤 허용 필드만 구조적으로 패치한다. 기본 4 steps, guidance 1.0은 배포 모델 참고값이다. 실제 그래프에서 해당 항목을 제공하는 경우에만 반영한다. Base 설정, 임의 negative prompt 노드, 임의 사용자 코드를 삽입하지 않는다.
- 초기 기준은 배치 1, 1024×1024이다. 2단계에서 게임용 규격별 유효 크기와 편집 결과 크기를 검증한다. 맞지 않으면 원본을 보존하고 변환 계획을 제시한다.
- 트렌드 효과는 선택 자료만 바꿔 같은 시드·같은 기준본으로 비교한다. 이미지 자동 수집이나 LoRA 학습 없이도 트렌드 카드를 갱신한다.

### 4.3 메모리 운영

16GB VRAM에서는 전체 기획 문구를 먼저 확정하고 대기열에 넣는다. 앱이 로드한 LLM만 식별하여 해제한다. 기존 사용자 모델은 자동으로 내리지 않는다. CPU 오프로딩을 허용하고 단일 GPU 세마포어를 사용한다. 인코더와 본체를 항상 동시에 GPU에 상주시킬 수 있다고 가정하지 않는다.

메모리 부족 시 OOM으로 보류하고 점유량, 요청 크기, 백엔드 오류를 표시한다. 전용 인스턴스에서 유휴 상태가 확인되면 모델 해제를 시도할 수 있다. 공유 서버의 전체 메모리 해제와 전체 큐 삭제는 금지한다. 사용자가 축소안을 택하면 새 job_id로 원래 요청과 연결한다. 다른 모델의 벤치마크로 처리 시간을 약속하지 않는다.

## 5. 추론 서버, 상태 전이와 장애 대응

### ComfyUI 로컬 프로토콜

1. GET /system_stats, GET /object_info로 연결·노드 입력을 진단한다. 전용 client_id를 생성해 /ws?clientId={uuid}에 연결한다.
2. 편집은 참조물 권리와 해시를 점검한 뒤 POST /upload/image에 multipart로 전송한다. UUID 파일명과 전용 하위 폴더를 쓰고 서버가 반환한 상대 이름을 그래프에 주입한다.
3. 트랜잭션으로 시도 레코드와 고유 출력 접두사를 먼저 저장한다. POST /prompt에 prompt(API 그래프 객체), client_id, extra_data(앱 작업 식별자)를 전송한다. 응답 prompt_id를 즉시 저장한다. node_errors를 사용자에게 매핑한다.
4. WS의 실행·진행·오류 이벤트를 해당 prompt_id에 연결한다. 전체 노드 기준의 정확한 백분율을 알 수 없으면 단계와 현재 샘플링 진행만 표시한다. WS 단절 시 2~10초 간격으로 GET /history/{prompt_id} 및 GET /queue를 대조한다.
5. 성공 이력의 허용된 출력 노드에서만 filename, subfolder, type을 가져와 GET /view의 인코딩된 쿼리로 조회한다. 미리보기 이미지는 제외한다. 이미지 디코딩, 크기, 해시, 출력 수를 확인해야 성공이다.
6. 앱 대기 취소는 로컬 DB에서 처리한다. 서버 대기 건은 설치 버전에서 지원하는 해당 prompt_id 삭제만 사용한다. 실행 중인 작업은 전용 서버에서 소유권과 현재 실행 ID가 확인될 때만 /interrupt를 사용한다. 공유 서버는 결과를 격리하고 종료 상태를 재조회한다.

~~~mermaid
stateDiagram-v2
    [*] --> Draft
    Draft --> Queued
    Queued --> Submitting
    Submitting --> Submitted
    Submitting --> Uncertain
    Submitted --> Running
    Submitted --> Saving
    Running --> Saving
    Saving --> Succeeded
    Uncertain --> Submitted
    Uncertain --> NeedsReview
    Running --> Failed
    Queued --> Cancelled
    Running --> CancelRequested
    CancelRequested --> Cancelled
    CancelRequested --> Saving
~~~

제출 응답이 유실되면 Uncertain에 둔다. 서버 대기·실행·이력에서 작업 식별자와 출력 접두사가 일치하는 단일 건만 재연결한다. 없거나 여러 건이면 NeedsReview로 전환한다. POST /prompt 자동 재전송은 금지한다. 조회 요청은 연결 시간 제한 5초, 최대 3회 지수 백오프를 기본으로 한다. 실행 감시 10분 초과 시 서버 상태를 재확인한다. 저장 실패는 Saving에서 같은 출력을 다시 가져온다. 취소보다 먼저 완료된 결과는 격리 표시하고 납품에서 제외한다.

| 오류 코드 | 복구 방식 |
|---|---|
| MODEL_MISSING / HASH_MISMATCH | 구성요소별 경로와 공식 출처 표시, 등록 차단 |
| GRAPH_INCOMPATIBLE | 실제 노드와 manifest 차이를 표시하고 그래프 재검증 |
| SUBMIT_UNKNOWN | 자동 재생성 금지, 이력 대조와 수동 판정 |
| GPU_OOM | 추가 제출 일시정지, 기존 모델 점유 확인, 선택한 변경만 새 작업으로 제출 |
| STORAGE_FULL | 대기열 정지, 공간 확보 후 저장부터 재개 |
| RIGHTS_BLOCKED | 관련 원본과 증빙 링크를 검수 화면으로 전달 |

## 6. SQLite 논리 모델

프로젝트마다 DB 하나를 둔다. PK는 UUID 문자열, 시각은 UTC, 화면은 현지 시간으로 변환한다. foreign_keys=ON, WAL, busy_timeout을 적용한다. 시드는 JavaScript 정밀도 유실을 막기 위해 UI와 DB에서 10진 문자열로 교환하고 그래프 입력 직전에 허용 범위의 정수로 변환한다.

| 테이블 | 핵심 열 및 제약 |
|---|---|
| projects / style_revisions | project_id, name, active_style_id / id, project_id, version, rules_json. 프로젝트별 버전 고유 |
| sources / rights_reviews | source_id, kind, origin, published_at, collected_at, sha256, evidence_path / source_id, scope, status, expires_at, reviewer, decided_at, reason |
| trends | id, source_id, summary, features_json, last_reviewed_at |
| recipes | id, style_revision_id, kind, locked_json, changes_json, prompt, negative_constraints_json, trend_ids_json, llm_id, workflow_hash, settings_json. 확정 후 불변 |
| jobs / attempts | job_id, batch_id, recipe_id, seed_text, parent_job_id, state, sequence, enqueue_key UNIQUE / id, job_id, attempt_no, server_id, prompt_id, output_prefix, error, timings_json. 서버와 prompt_id 조합 고유 |
| assets / asset_inputs | id, job_id, role, relative_path, hash, width, height, alpha, version / asset_id, parent_asset_id 또는 source_id 중 정확히 하나. 순환 금지 |
| reviews | id, asset_id, status, checklist_json, notes, actor, created_at. 변경은 새 행 추가 |
| exports / export_items | id, profile_json, state, manifest_hash, created_at / export_id, asset_id, output_name, output_hash, rights_snapshot_json |
| audit_events | id, entity_id, action, actor, occurred_at, details_json. 민감한 원문 로그 제외 |

동일 제출 버튼의 중복 클릭은 batch UUID와 조합 순번으로 만든 enqueue_key로 차단한다. 같은 시드의 의도적 재생성에는 새 batch UUID를 사용한다. 작업 선점은 짧은 BEGIN IMMEDIATE 트랜잭션에서 상태 조건을 검사한다. 네트워크와 파일 해시 연산 중 DB 잠금을 유지하지 않는다. 중복 앱 워커는 프로젝트 잠금 및 PC 단위 GPU 잠금으로 제한한다.

## 7. 저장 및 납품

프로젝트 루트는 사용자 선택 폴더로 한다. project.sqlite, refs/, originals/, derivatives/, thumbs/, workflows/, evidence/, staging/, exports/를 둔다. 경로는 상대값만 DB에 저장하고 모델은 공유 모델 폴더의 해시로 참조한다.

1. 같은 볼륨의 staging에 임시 저장 후 디코딩과 SHA-256을 검증한다. UUID 경로로 충돌 없이 확정하고 DB에 등록한다. 장애 시 잔여 파일은 복구 목록에 표시한다.
2. 승인된 출력에서 시작해 부모와 모든 source를 역추적한다. 가중치와 참조 이미지, 추가 처리 모델의 용도별 최신 검토 결과와 유효기간을 검사한다. 누락·철회·불명확 상태는 차단한다. 내보내기 직전 다시 검사한다.
3. 파일명은 예를 들어 keeper_front_neutral_v003.png로 한다. 경로 구분자, 예약어, 대소문자 충돌을 거부한다. 전신은 피벗과 여백을 검증한다. 투명 요청에는 알파 분포와 가장자리 검사 결과를 요구한다.
4. 원본을 픽셀로 디코딩한 후 sRGB 출력 프로필에 맞게 변환하고 새 파일로 인코딩한다. PNG 텍스트 청크, EXIF, XMP 및 ComfyUI 그래프가 남지 않는지 검사한다. 원본을 복사해 확장자만 바꾸지 않는다.
5. delivery/에는 승인 파일, 필요한 저작자 표기, 게임 엔진용 manifest만 넣는다. private/에는 모델·자료·그래프·프롬프트·시드·해시·승인 증빙을 둔다. 배포 ZIP은 delivery/ 허용 목록으로만 구성한다. 검증 완료 뒤 출력 폴더를 확정한다.

~~~json
{
  "schema_version": 1,
  "assets": [{
    "key": "keeper_front_neutral",
    "file": "keeper_front_neutral_v003.png",
    "width": 832,
    "height": 1216,
    "pivot": [0.5, 0.95],
    "origin": "top_left",
    "alpha": false
  }]
}
~~~

백업은 생성과 쓰기를 일시정지한 다음 SQLite 온라인 백업과 참조 파일 해시 목록을 함께 저장한다. 열린 DB 본체만 복사하지 않는다. 복원은 새 폴더에서 무결성과 모든 연결을 확인하고 누락된 공유 모델을 다시 등록한다.

## 8. 보안과 운영

- 로컬 엔드포인트는 초기 버전에서 루프백만 허용한다. 외부 리다이렉트와 임의 URL 호출을 차단한다. Tauri 권한은 필요한 창과 명령으로 제한한다.
- API 키가 있다면 OS 자격 증명 저장소를 쓴다. 로그와 내보내기에서 키, 원화, 고객명, 프롬프트 원문을 제거한다. 프롬프트 원문은 권한 있는 내부 프로젝트 데이터에만 저장한다.
- 파일 경로를 정규화하고 프로젝트 밖으로 향하는 링크와 재분석 지점을 차단한다. 파일 크기·디코딩 픽셀 수·그래프 노드 허용 목록을 검사한다. 웹에서 가져온 커스텀 노드나 스크립트를 자동 설치하지 않는다.
- 외부 ComfyUI의 입출력과 이력에도 데이터가 남을 수 있다. 고객 작업은 전용 로컬 인스턴스와 별도 폴더를 권장한다. 다른 작업의 파일이나 서버 이력을 일괄 삭제하지 않는다.
- 준비 실행과 반복 실행을 분리하고 성공률·채택률·승인본당 평균 생성 수·최대 VRAM·저장량을 기록한다. 전력 비용 추정은 실측 kWh와 사용자가 입력한 단가가 있을 때만 표시한다.

## 9. 검증 자료

- [FLUX.2 Klein 4B 카드](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B) · [가중치 라이선스](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B/blob/main/LICENSE.md)
- [ComfyUI 로컬 서버 라우트](https://docs.comfy.org/development/comfyui-server/comms_routes) · [공식 4B 템플릿](https://github.com/Comfy-Org/workflow_templates/blob/main/templates/image_flux2_klein_text_to_image.json)
- [LM Studio 호환 API](https://lmstudio.ai/docs/developer/openai-compat) · [모델 해제](https://lmstudio.ai/docs/developer/rest/unload)
- [Tauri 2](https://v2.tauri.app/start/) · [Adobe 2026 트렌드 보고서 소개](https://blog.adobe.com/en/publish/2025/12/09/four-creative-trends-define-marketing-2026)

구현 시 실제 설치 버전과 호환성을 고정하고 외부 자료 변경 시 그래프·라이선스·성능 시험을 다시 수행한다.

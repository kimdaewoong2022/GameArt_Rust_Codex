# GameArt Studio 기여 안내

모델이나 GPU 없이도 빌드 오류를 재현하고, 화면과 대기열을 개선하고, 문서를 고칠 수 있습니다. 이 저장소에는 소스와 빌드·시험에 필요한 자료를 올립니다. 실행 파일과 모델 가중치는 포함하지 않습니다.

## 어디에 제보할까요?

| 내용 | 작성할 곳 |
|---|---|
| 빌드 실패, 화면 오류, 대기열·저장·복원 문제 | Issues에서 [일반 오류](.github/ISSUE_TEMPLATE/bug_report.yml) 양식을 선택하세요. |
| 그래픽카드·CPU별 성공 또는 실패, 메모리 부족, 드라이버 호환성 | [장치별 확인 방법](docs/gpu-compatibility.md)을 읽고 [GPU 호환성](.github/ISSUE_TEMPLATE/gpu_compatibility.yml) 양식을 선택하세요. 미시험 항목은 그대로 남겨도 됩니다. |
| 다른 프로젝트의 파일 노출, 권한 우회, 인증 정보 유출 등 | 공개 이슈나 PR을 만들기 전에 [비공개 제보 안내](SECURITY.md)를 확인하세요. |

먼저 제목과 오류 코드로 기존 이슈를 찾아보세요. 같은 문제라면 새로 확인한 버전이나 재현 조건을 덧붙여 주세요. 제목, 본문, 첨부 파일 모두 공개될 수 있습니다. 원문 프롬프트, 원화·사진, 프로젝트 DB, 백업, 전체 로그, 개인 경로와 인증 정보는 제외하세요.

## 모델 없이 변경 사항 확인하기

1. [README의 Windows 준비 절차](README.md#새-windows-pc에서-모델-없이-시작하기)에 따라 로컬 복제본을 준비합니다. 기준은 Windows 11 x64와 Rust MSVC입니다. Node 버전은 [.node-version](.node-version), npm 버전은 [package.json](apps/desktop/package.json)에서 확인할 수 있습니다.
2. 변경 목적 하나에 맞춰 브랜치를 만듭니다. 데이터 관련 작업은 임시 프로젝트를 사용하세요. 개발용 앱과 릴리스 앱의 저장소가 분리되어 있어도 이전 작업에 사용할 데이터는 먼저 [백업](docs/delivery.md)하세요.
3. PowerShell에서 저장소 루트를 열고 변경 범위에 맞는 검사를 실행합니다. 처음에는 의존성을 받기 위해 인터넷 연결이 필요합니다.

~~~powershell
npm --prefix apps/desktop ci
npm --prefix apps/desktop run test:ci
npm --prefix apps/desktop run build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --locked -p gameart-engine --example smoke -- --simulate
~~~

마지막 명령은 임시 프로젝트에서 캐릭터와 배경을 한 건씩 처리합니다. 두 결과에 모두 `simulated`가 표시되면 성공입니다. 이미지가 생성되지 않으며 테스트용 데이터 경로를 따로 지정할 필요도 없습니다.

| 변경한 부분 | 추가로 확인할 항목 |
|---|---|
| 대기열·DB | [저장소 시험](crates/studio/tests)에서 실패와 재시작을 재현하세요. 이전 프로젝트의 작업 ID·검수 이력 유지, 중복 제출 방지, 백업 복원을 확인하세요. |
| 서버 연결·장치 선택 | Python 3에서 `python -B -X utf8 scripts/test_comfy_runtime.py`로 모의 장치를 시험합니다. 확인한 장치와 모의 시험 범위를 구분하세요. |
| 모델 등록·워크플로 | PowerShell 7과 NTFS에서 `pwsh -NoProfile -File scripts/Test-ModelSetup.ps1`로 작은 임시 파일을 검사합니다. [모델 목록](scripts/models.json)과 [다운로드 안내](docs/runtime.md), 해당 [그래프와 해시](workflows)를 함께 대조하세요. |
| 소스 검사 | `node --test scripts/check-source.test.mjs`로 임시 저장소에서 검사 규칙을 확인하세요. |
| 의존성 | 변경한 잠금 파일과 [외부 고지](docs/licenses.md)를 검토하고 `node scripts/license-inventory.mjs --check`를 실행하세요. |

전체 검사 순서는 [Windows CI](.github/workflows/windows.yml)를 참고하세요. 실제 서버에 작업을 보내는 시험은 선택 사항입니다. 실기 결과가 없을 때는 PR에 미시험이라고 표시하세요.

## PR을 보내기 전에

- 변경 전의 증상과 재현 순서, 수정 후의 결과를 적습니다. 오류 수정에는 같은 상황을 검증하는 작은 시험을 추가하세요.
- 실행한 검사와 생략한 검사를 구분합니다. 저장 형식이 바뀐다면 이전 버전 자료를 어떻게 읽고 복구하는지도 적습니다.
- 프로젝트 자체 코드와 문서에는 [MIT 라이선스](LICENSE)가 적용됩니다. 외부 자료는 출처와 이용 조건을 확인하고 필요한 고지를 유지하세요. 모델은 원 배포처 링크와 검증 정보만 안내합니다.
- `git status --short`, `git diff --cached`, `node scripts/check-source.mjs`로 공개할 내용을 살펴보세요. 새 파일, 커밋 메시지, 작성자 정보도 직접 확인하세요. 자동 검사로 개인정보와 사용 권한을 모두 판별할 수는 없습니다.

**PR 설명 예시**

축소 시험이 일반 추론 오류로 끝난 뒤 다음 작업이 원래 크기로 실행되는 문제를 수정했습니다. 임시 프로젝트에서 오류를 주입하고 앱을 다시 열어 후속 작업의 시도 횟수가 0인지 확인했습니다. 실제 GPU 시험은 생략했습니다.

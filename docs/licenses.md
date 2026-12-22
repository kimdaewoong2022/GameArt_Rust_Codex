# 외부 구성요소와 라이선스

GameArt Studio 자체 코드와 문서에는 [MIT 라이선스](../LICENSE)를 적용한다. 복사본이나 상당 부분을 배포할 때 저작권 및 허가문을 유지한다. 아래 외부 코드·글꼴·워크플로와 별도로 다운로드하는 가중치는 각각의 이용 조건을 따른다. 사용자 프로젝트·원화·생성 결과의 권리는 개별 검토한다.

2026-12-21에 확인한 Windows 제작 환경의 목록이다. 앱 의존성과 별도로 설치하는 추론 환경을 구분했다. 모델, 캐릭터 원화, 참고 이미지의 사용 근거는 프로젝트별로 추가 확인한다.

| 범위 | 목록과 근거 | 확인 방법 |
|---|---|---|
| Rust 앱과 빌드 도구 | [Cargo 310건](app-licenses.md) | Cargo.lock으로 고정하고 Windows x64 MSVC 및 Tauri custom-protocol 기능을 적용한 의존성 그래프다. 워크스페이스 자체의 세 패키지는 제외했다. 빌드·시험용 항목도 들어 있다. |
| 웹 UI와 도구 | [npm 243건](app-licenses.md) | package-lock.json의 루트 이외 설치 경로를 모두 포함했다. 개발 전용 210건과 다른 플랫폼의 선택 의존성도 표시한다. 실제 앱 번들에 포함되는 파일은 별도로 대조한다. |
| 전용 서버 | [ComfyUI 0.49.0](https://github.com/Comfy-Org/ComfyUI/blob/v0.49.0/LICENSE), [Python 패키지 88건](comfy-licenses.md) | [버전 고정 목록](../scripts/comfy-constraints.txt)을 설치된 패키지와 대조했다. 짧은 라이선스 표기를 우선 사용하고, 없거나 전문이 들어 있으면 배포 메타데이터의 라이선스 분류자를 사용했다. |
| 글꼴 | [Pretendard 1.3.9의 OFL-1.1 고지](notices/Pretendard.txt) | npm 패키지의 dist/LICENSE.txt에서 확인했다. |
| 그래프 | [Comfy Org의 MIT 고지](notices/Comfy-Org-workflows.txt)와 [원본 라이선스](https://github.com/Comfy-Org/workflow_templates/blob/0805a5fd8701985515e2893b040d670e897ebdcd/LICENSE) | 공식 템플릿에서 작업에 사용할 API 노드와 입력을 추출했다. [텍스트 생성](../workflows/text_v1.manifest.json), [표준 참조 편집](../workflows/edit_v1.manifest.json), [저메모리 참조 편집](../workflows/edit_low_memory_v1.manifest.json)에 각각 출처와 해시를 기록했다. 저메모리 버전은 같은 편집 템플릿에서 참조 전처리 크기를 0.5MP로 조정했다. |
| 이미지 모델 | [Black Forest Labs Klein 4B](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B), [Comfy-Org 재패키징](https://huggingface.co/Comfy-Org/Flux-2-Klein-4B) | [가중치별 위치, 리비전, SHA-256과 선택 근거](runtime.md)를 확인한다. 인코더와 VAE도 별개 파일로 관리한다. |

## 문서용 이미지

[README](../README.md)의 JPEG 예시와 검증 문서에 포함된 생성 이미지는 기능과 한계를 설명하기 위한 자료다. 자체 코드·문서의 MIT 고지는 해당 이미지에 대한 별도 상업 이용·재배포 허가를 부여하지 않는다. 개별 이미지의 출처와 권리를 확인한 범위에서만 재사용한다. 자동 시험에 쓰이는 예시도 같은 기준을 적용한다.

## 별도 검토 사항

- [전용 서버 패키지 목록](comfy-licenses.md)은 CUDA 환경에서 확인했다. 선택 설치하는 CPU·XPU 환경은 PyTorch 배포 파일과 추가 의존성이 다를 수 있다. 이 환경의 별도 패키지 목록과 라이선스 검토는 남아 있다.

- Python 표에서 라이선스 표기가 빠진 두 항목이 있다. comfy-aimdo 0.6.2는 설치본의 `comfy_aimdo-0.6.2.dist-info/licenses/LICENSE` 첫 문단에서 GNU GPL v3.0을 명시한다. [상위 저장소](https://github.com/Comfy-Org/comfy-aimdo)도 함께 확인한다. comfyui_frontend_package 1.61.21의 메타데이터에는 라이선스 필드가 없다. [프런트엔드 저장소의 라이선스](https://github.com/Comfy-Org/ComfyUI_frontend/blob/main/LICENSE)와 [외부 코드 고지](https://github.com/Comfy-Org/ComfyUI_frontend/blob/main/THIRD_PARTY_NOTICES.md)를 해당 배포본과 대조한다.
- [Python 3.12](https://docs.python.org/3.12/license.html), [PyTorch와 동봉 코드](https://github.com/pytorch/pytorch/blob/main/LICENSE), [NVIDIA CUDA](https://docs.nvidia.com/cuda/eula/index.html), [WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/) 등 런타임에 따라 별도 고지가 있을 수 있다. 선택적으로 사용하는 [LM Studio](https://lmstudio.ai/terms)와 내려받은 기획용 LLM의 조건도 별개로 확인한다.
- 배포 전 실제 설치 파일에 포함된 바이너리, 정적 링크 라이브러리, 글꼴과 자산을 대조한다. 해당 배포 방식에 맞는 저작권 고지와 라이선스 전문, 소스 제공 관련 사항을 검토한다. 아래 자동 목록은 패키지의 신고 내용을 추적하며 개별 계약과 최종 이미지의 상업 사용 승인 여부를 판정하지 않는다.

## 목록 다시 만들기

프로젝트 루트에서 Node.js와 Cargo로 실행한다. [생성 스크립트](../scripts/license-inventory.mjs)는 로컬 캐시와 패키지 메타데이터만 읽는다. Cargo 의존성을 아직 받지 않았다면 첫 명령으로 준비한다. 마지막 두 명령은 전용 ComfyUI 환경이 설치된 PC에서 실행한다.

~~~powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
node scripts/license-inventory.mjs
node scripts/license-inventory.mjs --check
node scripts/license-inventory.mjs --comfy
node scripts/license-inventory.mjs --comfy --check
~~~

`--check`는 목록을 덮어쓰지 않고 현재 의존성과 다르면 오류를 반환한다. 록 파일, 서버 버전 또는 배포 대상이 바뀌면 표와 원문 고지를 다시 확인한다.

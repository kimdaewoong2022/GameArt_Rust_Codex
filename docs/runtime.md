# 로컬 FLUX.2 Klein 4B 실행 환경

## Windows에서 준비하기

RTX 5070 Ti와 Windows 11에서 쓸 전용 ComfyUI를 저장소 아래 `.runtime`에 설치한다. 로컬 스크립트를 실행할 수 있는 PowerShell 7, Git, curl.exe, 64비트 Python 3.12, CUDA 13.0을 지원하는 NVIDIA 드라이버가 필요하다. Git 저장소와 본체 파일을 같은 NTFS 볼륨에 둔다. 가상 환경과 보조 파일, 패키지 다운로드 캐시, 작업 이미지가 사용할 여유 공간을 먼저 확인한다. 보조 가중치 두 개만 약 8.38 GB다.

1. `flux-2-klein-4b.safetensors` 원본을 그대로 둔다. 기본 검색 순서는 사용자 홈의 Downloads, 저장소 루트다. 다른 곳에 있다면 설치 명령에 `-Model 'D:\모델\flux-2-klein-4b.safetensors'`처럼 경로를 지정한다.
2. 저장소 루트의 PowerShell에서 설치 스크립트를 한 번 실행한다. 앱 실행과 진단은 자동 설치를 수행하지 않는다. Python이 PATH에 없다면 `-Python`에 Python 3.12 실행 파일의 전체 경로를 준다.

~~~powershell
.\scripts\Setup-Comfy.ps1 -Python python
~~~

설치 스크립트는 [ComfyUI v0.49.0](https://github.com/Comfy-Org/ComfyUI/releases/tag/v0.49.0)의 커밋 `81ede5430d11d1b4020e8bf0d84fbf990896696e`를 확인한다. `.runtime/venv`에 CUDA 13.0용 PyTorch 2.14.1과 torchvision 0.29.1, ComfyUI 의존성을 [버전 목록](../scripts/comfy-constraints.txt)에 맞춰 설치한다. 전역 Python과 드라이버는 변경하지 않는다. [ComfyUI 자체의 라이선스](https://github.com/Comfy-Org/ComfyUI/blob/v0.49.0/LICENSE)와 가중치의 사용 조건은 별도로 관리한다. 이 저장소에는 서버나 가중치를 포함하지 않는다.

본체는 SHA-256을 확인한 뒤 `.runtime/ComfyUI/models/diffusion_models/`에 NTFS 하드 링크로 등록한다. 두 경로가 같은 파일을 가리키므로 어느 쪽에서도 파일 내용을 수정하지 않는다. 보조 가중치는 `.part`에 받은 뒤 크기와 해시가 일치해야 실제 이름을 부여한다. 같은 이름의 파일이 이미 있으면 검증만 한다. 오류가 나면 해당 경로를 확인하고 설치를 다시 실행한다. 다른 파일로 덮어쓰지 않는다.

## 실행과 종료

설치가 끝나면 별도 PowerShell 창에서 다음 명령을 실행한다. 같은 포트를 쓰는 서버가 있다면 `-Port 8189`처럼 다른 포트를 선택하고 앱에서도 맞춘다.

~~~powershell
.\scripts\Start-Comfy.ps1
~~~

설치한 PC에서 Windows PowerShell 5.1의 실행 정책으로 스크립트를 실행할 수 없다면 전용 명령 프롬프트 창에서도 서버를 시작할 수 있다. 다음 명령은 해당 창에서만 환경 변수를 설정한다.

~~~bat
set HF_HUB_OFFLINE=1
.runtime\venv\Scripts\python.exe -u .runtime\ComfyUI\main.py --listen 127.0.0.1 --port 8188 --offline --disable-auto-launch --disable-all-custom-nodes --disable-metadata --disable-product-tips
~~~

기본 주소는 `http://127.0.0.1:8188`, 모델 루트는 `.runtime/ComfyUI/models`다. 새 창에서 아래 명령으로 버전, GPU와 세 파일이 서버에 등록됐는지 확인한다.

~~~powershell
$server = 'http://127.0.0.1:8188'
$stats = Invoke-RestMethod "$server/system_stats"
$stats.system.comfyui_version
$stats.devices
(Invoke-RestMethod "$server/object_info/UNETLoader").UNETLoader.input.required.unet_name[0]
(Invoke-RestMethod "$server/object_info/CLIPLoader").CLIPLoader.input.required.clip_name[0]
(Invoke-RestMethod "$server/object_info/VAELoader").VAELoader.input.required.vae_name[0]
~~~

서버는 루프백에만 연결한다. `--offline`, `HF_HUB_OFFLINE=1`, `--disable-all-custom-nodes`, `--disable-metadata`를 적용해 ComfyUI 외부 연동, 커스텀 노드와 PNG의 프롬프트 기록을 제한한다. 서버 이력과 `.runtime/ComfyUI/output`의 중간 결과, [참조 이미지 편집](reference-images.md)에 쓴 `.runtime/ComfyUI/input/gameart`의 사본은 남을 수 있다. 이 폴더를 고객에게 전달하지 않는다. 앱 종료 후에도 서버가 유지되며, 직접 실행한 터미널에서 Ctrl+C로 종료한다.

## 출처와 파일 무결성

아래 링크는 각 파일의 고정 리비전 포인터다. [Black Forest Labs 원본 카드](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B)와 [Comfy-Org의 Klein 4B 재패키징 카드](https://huggingface.co/Comfy-Org/Flux-2-Klein-4B/blob/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/README.md)는 Apache-2.0을 표시한다. 모델 카드 표시는 개별 납품의 권리 검토를 대신하지 않는다. 추가 모델, 참조 원화, 상표와 계약 조건은 별도로 확인한다.

| 구성 | 파일 | 바이트 | SHA-256 |
|---|---|---:|---|
| 본체 | [flux-2-klein-4b.safetensors](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B/raw/e7b7dc27f91deacad38e78976d1f2b499d76a294/flux-2-klein-4b.safetensors) | 7751105712 | `ec3d4e733a771f61c052fb4856c48b336c55eaf2c65487c2a1faeb9bbda7a343` |
| 인코더 | [qwen_3_4b.safetensors](https://huggingface.co/Comfy-Org/Flux-2-Klein-4B/raw/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/split_files/text_encoders/qwen_3_4b.safetensors) | 8044982048 | `6c671498573ac2f7a5501502ccce8d2b08ea6ca2f661c458e708f36b36edfc5a` |
| VAE | [flux2-vae.safetensors](https://huggingface.co/Comfy-Org/Flux-2-Klein-4B/raw/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/split_files/vae/flux2-vae.safetensors) | 336211292 | `868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3` |

[공식 텍스트 생성 템플릿](https://github.com/Comfy-Org/workflow_templates/blob/0805a5fd8701985515e2893b040d670e897ebdcd/templates/image_flux2_klein_text_to_image.json)의 VAE 링크는 Dev 저장소를 가리킨다. 같은 파일명의 다른 배포본과 혼동을 피하고 Klein 4B의 출처를 추적하기 위해 이 프로젝트는 Comfy-Org가 Klein 4B 저장소에 함께 올린 VAE를 사용한다. Dev 쪽의 동명 파일은 크기와 해시가 다르다.

## 설치 검증 기록

2026-12-21에 다음 항목을 확인했다. 생성 결과와 이미지 검수 상황은 [작업 진행표](progress.md)에서 관리한다.

| 검사 | 실측 결과 |
|---|---|
| 가중치 | 세 파일의 바이트 수와 SHA-256이 위 표와 일치했다. 기존 본체의 하드 링크를 확인했다. |
| 설치 스크립트 | 패키지 인덱스 접속을 끈 상태로 재실행했다. 기존 파일과 GPU를 확인한 후 정상 종료했다. 미완성 확장자와 한글·공백 경로의 길이가 다른 파일은 거부했다. |
| Python | 3.12.16, PyTorch 2.14.1+cu130, torchvision 0.29.1+cu130. `python -m pip check` 결과 의존성 오류 0건 |
| 서버 | PowerShell 7에서 실행 후 127.0.0.1:8188에만 바인딩됐다. `GET /system_stats`로 ComfyUI 0.49.0, 프런트엔드 1.61.21, 템플릿 0.11.135를 확인했다. |
| GPU | CUDA 장치 0, NVIDIA GeForce RTX 5070 Ti. PyTorch가 보고한 VRAM은 17,066,360,832바이트다. |
| 노드 | `GET /object_info`에서 [text_v1](../workflows/text_v1.manifest.json)의 16개 노드가 쓰는 15개 클래스와 세 가중치의 선택 가능 여부를 확인했다. 그래프와 manifest의 SHA-256이 일치했다. |

## 한국어 기획 모델 · 선택 사항

이미지 생성은 위의 FLUX 본체와 인코더, VAE를 쓴다. 한국어 기획을 영문으로 정리하는 기능은 별도 LM Studio 서버를 사용한다. 이 PC에서는 [Qwen3-4B-Instruct-2507 Q4_K_M 배포본](https://huggingface.co/lmstudio-community/Qwen3-4B-Instruct-2507-GGUF/tree/4edb920b6f14e3b9284d4502a6485103d72cde05)을 설치했다. 실제 파일은 2,497,280,448바이트다. 이미지 인코더 파일과 혼동하지 않는다.

다른 PC에서는 LM Studio와 `lms` CLI를 준비하고, 다음 명령으로 한 번만 내려받아 등록한다. 이미 등록된 이 PC에서는 바로 다음 블록의 서버와 모델 명령을 사용한다.

~~~powershell
$file = "$PWD\.runtime\Qwen3-4B-Instruct-2507-Q4_K_M.gguf"
$url = "https://huggingface.co/lmstudio-community/Qwen3-4B-Instruct-2507-GGUF/resolve/4edb920b6f14e3b9284d4502a6485103d72cde05/Qwen3-4B-Instruct-2507-Q4_K_M.gguf"
if (!(Test-Path -LiteralPath $file)) {
    curl.exe --proto '=https' --proto-redir '=https' -fLsS --retry 2 $url -o "$file.part"
    if ($LASTEXITCODE) { throw "기획 모델 다운로드 실패" }
    if ((Get-FileHash -LiteralPath "$file.part").Hash -ne "8cdb57cbb880d313736a9bc4e3d3d2485f145b5e19cf33783746e753e82641fc") { throw "다운로드 해시 불일치" }
    Move-Item -LiteralPath "$file.part" -Destination $file
}
if ((Get-FileHash -LiteralPath $file).Hash -ne "8cdb57cbb880d313736a9bc4e3d3d2485f145b5e19cf33783746e753e82641fc") { throw "기획 모델 해시 불일치" }
lms import $file --hard-link --user-repo lmstudio-community/Qwen3-4B-Instruct-2507-GGUF --yes
~~~

기획 모델에는 CPU를 사용해 이미지 생성용 GPU 공간을 확보했다. 서버가 이미 켜져 있으면 첫 명령을 생략한다. 한 시간 동안 사용하지 않아 모델이 내려가면 다시 로드한다.

~~~powershell
lms server start --bind 127.0.0.1 --port 1234
lms load qwen3-4b-instruct-2507 --gpu off -c 4096 --parallel 1 --identifier gameart-planner --ttl 3600 --yes
cargo run --release --locked -p gameart-engine --example plan -- gameart-planner
~~~

기획 화면에서 `gameart-planner`를 선택하고 잠금 조건, 변경 요청, 선택한 자료와 출력 문구를 대조한다. 시험에서는 은발 유지와 붉은 머리 변경 사이의 충돌을 표시했고 종이 질감과 미소를 반영했다. 이끼색이 녹갈색으로 번역된 사례가 있어 실제 제출 전 영문 색상과 장비 위치를 확인한다. 모델을 쓰지 않아도 수동 편집으로 진행할 수 있다.

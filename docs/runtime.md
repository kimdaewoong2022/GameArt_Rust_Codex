# 로컬 FLUX.2 Klein 4B 실행 환경

[소스 빌드와 시뮬레이션](../README.md#새-windows-pc에서-모델-없이-시작하기)에는 모델이 필요 없다. 실제 생성 시 아래 세 파일을 원 배포처에서 직접 받는다. 앱, 설치 스크립트와 GitHub CI는 가중치를 내려받지 않는다. 별도 기획 모델과 LM Studio는 선택 사항이다.

## 다운로드 전 확인

**공유 서버와 전용 서버 모두 ComfyUI 0.49.0만 지원한다.** 다른 패치 버전도 실제 생성이 차단된다. 약 16.13GB를 받기 전에 저장소 루트의 PowerShell 7에서 사용할 환경을 먼저 확인한다.

기존 ComfyUI를 쓸 때는 서버가 실행 중인 로컬 포트를 지정한다. 이 명령은 `127.0.0.1`의 `/system_stats`에서 버전만 확인한다. Python이 필요 없으며 서버를 시작하거나 설정을 변경하지 않는다.

~~~powershell
.\scripts\Start-Comfy.ps1 -CheckServer -Port 8188
~~~

버전이 다르면 기존 서버를 유지하고 [전용 환경](#전용-comfyui가-필요한-경우)을 별도 포트에 준비할 수 있다. 아래 **방법 B**로 먼저 설치하면 모델 없이 선택한 장치의 PyTorch 연산까지 확인할 수 있다.

## 필수 모델 3개

기존 서버는 [다운로드 전 확인](#다운로드-전-확인)을 먼저 진행한다. [Black Forest Labs 원본](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B)과 [Comfy-Org 배포본](https://huggingface.co/Comfy-Org/Flux-2-Klein-4B)에서 이용 조건을 확인한다. 아래 표가 현재 앱에서 사용하는 파일과 리비전의 기준이다. 과거 설계서나 템플릿의 동명 VAE는 해시가 다를 수 있다. 브라우저로 받아 이름을 그대로 유지한다. 앱의 **환경 점검 → 필수 모델 직접 받기**에서도 링크를 복사할 수 있다.

| models 하위 폴더 | 직접 다운로드 | 바이트 | SHA-256 |
|---|---|---:|---|
| `diffusion_models/` | [flux-2-klein-4b.safetensors](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B/resolve/e7b7dc27f91deacad38e78976d1f2b499d76a294/flux-2-klein-4b.safetensors) | 7751105712 | `ec3d4e733a771f61c052fb4856c48b336c55eaf2c65487c2a1faeb9bbda7a343` |
| `text_encoders/` | [qwen_3_4b.safetensors](https://huggingface.co/Comfy-Org/Flux-2-Klein-4B/resolve/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/split_files/text_encoders/qwen_3_4b.safetensors) | 8044982048 | `6c671498573ac2f7a5501502ccce8d2b08ea6ca2f661c458e708f36b36edfc5a` |
| `vae/` | [flux2-vae.safetensors](https://huggingface.co/Comfy-Org/Flux-2-Klein-4B/resolve/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/split_files/vae/flux2-vae.safetensors) | 336211292 | `868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3` |

총 16,132,299,052바이트(약 16.13GB)다. 이 PC의 Python 가상환경은 약 4.90GB였다. ComfyUI 코드, 빌드 산출물, 캐시와 이미지 저장 공간을 별도로 확보한다. [공통 모델 목록](../scripts/models.json)에 파일명, 등록 경로, 바이트 수, SHA-256 및 URL을 고정했다.

## 기존 ComfyUI가 있는 경우

1. [서버 버전](#다운로드-전-확인)을 확인한 뒤 서버가 실제 사용하는 `models` 아래에 표의 세 하위 폴더와 파일을 둔다. 정상적인 기존 파일은 재사용한다. 로컬 드라이브의 절대 경로를 사용한다. 네트워크 공유와 연결된 드라이브 문자, 심볼릭 링크, 정션 등 재분석 지점은 거부한다.
2. 아래 예시에서 실제 `models` 경로를 입력하면 하위 폴더별 파일 크기와 SHA-256을 검사한다. 전용 서버 설치나 모델 복사는 진행하지 않는다.

~~~powershell
$models = Read-Host '기존 ComfyUI의 models 폴더 절대 경로'
.\scripts\Setup-Comfy.ps1 -VerifyInstalled -ModelDir $models
~~~

3. 앱 **환경 점검**에서 같은 `models` 경로와 포트를 지정한다. **이 앱 전용 ComfyUI 서버**를 끄고 **저장하고 다시 점검**을 누른다. 서버의 모델 목록과 노드 호환성을 확인한다. 등록이 반영되지 않으면 서버 관리자와 다시 읽을 시점을 정한다. 다른 사용자의 작업 중에 재시작하지 않는다.
4. 앱은 지정 폴더의 해시와 서버가 나열한 파일명을 대조한다. 서버에서 실제로 읽은 파일의 경로와 해시는 확인할 수 없다. `extra_model_paths.yaml`이나 `models/unet`에서 동명 모델이 우선되지 않는지 확인한다. 공유 서버에 올린 참조 이미지와 결과, 실행 이력이 다른 사용자에게 공개될 수 있으므로 자료 사용 범위를 먼저 확인한다.

## 전용 ComfyUI가 필요한 경우

PowerShell 7, Git, **CPython 3.12 Windows x64**를 준비한다. 기본 설치는 CUDA 13.0을 지원하는 NVIDIA 드라이버를 사용하며 Windows 11 x64, RTX 5070 Ti 16GB에서 검증했다. [CPU와 Intel XPU](#장치-선택과-저메모리-모드)는 별도 환경으로 시험할 수 있다.

### 설치 전 Python 점검

저장소 루트에서 실행한다. 설치나 GPU 검사 없이 사용할 인터프리터의 경로를 표시한다. CPU 또는 XPU를 사용할 때는 검사와 설치 모두 `-Backend cpu` 또는 `-Backend xpu`를 붙인다.

~~~powershell
.\scripts\Setup-Comfy.ps1 -CheckPython
~~~

- 해당 장치의 가상환경이 있으면 그 환경을 먼저 검사한다. 없으면 PATH와 Python 등록 정보, 일반 설치 경로를 찾는다. Microsoft Store로 연결되는 WindowsApps 실행 별칭은 건너뛴다. x86, ARM64, 다른 Python 버전은 사용할 수 없다.
- `PYTHON_REQUIRED`가 나오면 `-Python`에 실제 `python.exe`의 절대 경로를 지정한다. 예를 들어 `.\scripts\Setup-Comfy.ps1 -CheckPython -Python 'C:\Python312\python.exe'`가 성공하면 아래 설치 명령에도 같은 `-Python` 옵션을 붙인다.
- `PYTHON_VENV`는 기존 가상환경이 유효하지 않다는 뜻이다. `-Python`을 바꿔도 기존 환경을 덮어쓰지 않는다. 해당 전용 서버의 작업을 마치고 직접 종료한 다음 [장치별 가상환경](#장치-선택과-저메모리-모드) 폴더만 다른 이름으로 보관하고 다시 설치한다. 공용 `.runtime/ComfyUI`와 모델 파일은 그대로 둔다.

### 방법 A · 파일을 한 폴더에 모아 등록

세 파일을 같은 폴더에 직접 받은 후 경로를 지정한다. 다음 예시는 홈의 Downloads 폴더를 사용한다. `-VerifyOnly`는 네트워크 연결과 폴더 생성 없이 **다운로드한 파일의 내용**을 검증한다. 세 파일이 한곳에 모여 있어도 통과한다.

~~~powershell
$files = Join-Path $HOME 'Downloads'
.\scripts\Setup-Comfy.ps1 -VerifyOnly -ModelDir $files
~~~

검사가 끝나면 같은 창에서 다음 명령으로 전용 서버와 의존성을 설치하고 모델을 등록한다. 마지막 명령은 **설치 위치와 파일 내용**을 확인한다.

~~~powershell
.\scripts\Setup-Comfy.ps1 -ModelDir $files
.\scripts\Setup-Comfy.ps1 -VerifyInstalled
~~~

- 원본과 저장소가 같은 NTFS 볼륨에 있으면 기본적으로 하드 링크를 만든다. 양쪽 경로에서 파일 내용 변경을 피한다. 다른 로컬 드라이브로 등록하거나 별도 복사본이 필요하면 설치 명령에 `-CopyModels`를 추가한다. 이 경우 대상에 최대 약 16.13GB가 추가로 필요하다. 임시 복사본 검증 후 최종 이름으로 등록한다.
- `-ModelDir`은 파일을 한곳에 모은 폴더와 위 하위 폴더 구조를 갖춘 `models` 폴더를 모두 지원한다. 생략하면 사용자 홈의 Downloads와 저장소 루트를 순서대로 찾는다. 기존의 `-Model`은 본체 파일 하나의 경로를 별도로 지정할 때 쓴다.
- 이미 등록된 파일은 그대로 검증한다. 잘못된 기존 파일은 덮어쓰지 않는다. `-VerifyOnly -ModelDir`은 지정한 폴더 자체를 점검한다. 전용 환경 준비 후 모델 등록만 필요하면 `.\scripts\Setup-Comfy.ps1 -RegisterOnly -ModelDir $files`를 사용한다. 이 명령은 Git과 pip를 실행하지 않는다.

### 방법 B · 서버부터 설치하고 직접 배치

~~~powershell
.\scripts\Setup-Comfy.ps1 -RuntimeOnly
~~~

설치가 끝나면 `.runtime/ComfyUI/models` 아래에 표의 하위 폴더와 이름대로 세 파일을 직접 둔다. 다음 명령은 `diffusion_models`, `text_encoders`, `vae`에서만 검사한다. `models` 바로 아래에만 파일을 놓으면 `MODEL_MISSING`과 필요한 경로가 표시된다.

~~~powershell
.\scripts\Setup-Comfy.ps1 -VerifyInstalled
~~~

위 검사는 서버를 시작하지 않는다. [서버를 시작](#실행과-종료)한 뒤 앱 **환경 점검**에서 **서버 모델과 노드 등록**도 확인한다. 실제 생성 시험은 별도로 선택한다.

설치 스크립트는 [ComfyUI v0.49.0](https://github.com/Comfy-Org/ComfyUI/releases/tag/v0.49.0)의 커밋 `81ede5430d11d1b4020e8bf0d84fbf990896696e`를 확인한다. `.runtime/venv`에 CUDA 13.0용 PyTorch 2.14.1과 torchvision 0.29.1, ComfyUI 의존성을 [버전 목록](../scripts/comfy-constraints.txt)에 맞춰 설치한다. 전역 Python과 드라이버는 변경하지 않는다. [ComfyUI 자체의 라이선스](https://github.com/Comfy-Org/ComfyUI/blob/v0.49.0/LICENSE)와 가중치의 사용 조건은 별도로 관리한다. 이 저장소에는 서버나 가중치를 포함하지 않는다.

### 장치 선택과 저메모리 모드

| 선택 | 전용 가상환경 | 확인 범위 |
|---|---|---|
| `-Backend cuda` (기본) | `.runtime/venv` | NVIDIA CUDA 13.0. 장치 번호는 `-CudaDevice`로 선택한다. |
| `-Backend xpu` | `.runtime/venv-xpu` | 실험용. [Intel XPU 지원 장치와 드라이버](https://docs.pytorch.org/docs/main/notes/get_start_xpu.html)가 필요하다. PyTorch에 보이는 첫 장치로 시험한다. |
| `-Backend cpu` | `.runtime/venv-cpu` | 실험용. `--cpu`로 시스템 RAM을 사용한다. 추론 시간이 길어질 수 있다. |

예를 들어 Intel XPU를 선택했다면 다음 명령을 순서대로 사용한다. 이미 준비한 세 모델과 ComfyUI 소스는 공용이다. CPU를 시험하려면 각 명령의 `xpu`를 `cpu`로 바꾸고 서버 시작 명령의 `-LowMemory`를 생략한다.

~~~powershell
.\scripts\Setup-Comfy.ps1 -RuntimeOnly -Backend xpu
.\scripts\Start-Comfy.ps1 -Backend xpu -ListDevices
.\scripts\Start-Comfy.ps1 -Backend xpu -CheckOnly
~~~

방법 B에 따라 모델을 배치하고 `-VerifyInstalled`가 성공하면 별도 창에서 XPU 서버를 시작한다.

~~~powershell
.\scripts\Start-Comfy.ps1 -Backend xpu -LowMemory
~~~

CUDA 환경이 이미 있으면 다음 한 줄로 저메모리 서버를 시작할 수 있다.

~~~powershell
.\scripts\Start-Comfy.ps1 -Backend cuda -CudaDevice 0 -LowMemory
~~~

- **앱 설정** · 작업실에서 저메모리를 선택하면 전신 624×912, 표정 768×768, 가로형 960×544가 제공된다. 소형은 512×512로 유지한다. 기본 크기와 일치하는 값은 짝이 되는 크기로 전환하고 나머지 사용자 지정 크기는 유지한다. 자동 제작은 전신과 표정 각각 3장에 해당 모드를 적용한다. [참조 편집](reference-images.md)은 참조 이미지를 약 0.5MP로 전처리한다. 대기열 등록 후에는 작업별 설정을 보존한다.
- **서버 설정** · `-LowMemory`는 전용 GPU 서버를 새로 시작할 때 `--disable-dynamic-vram --lowvram --cpu-vae`를 함께 사용한다. CPU로 옮긴 연산만큼 시스템 RAM과 처리 시간이 늘어날 수 있다. CPU 서버는 `--cpu`만 사용하며 GPU 메모리 옵션은 생략한다. 작업실에서 모드를 바꿔도 실행 중인 서버는 유지된다.
- **간편 실행기** · 환경 점검에서 **이 앱 전용 ComfyUI 서버**를 선택한 뒤 **전용 서버 시작 장치**와 **저메모리 모드를 기본으로 사용**을 저장한다. 새 서버를 시작할 때 적용된다. 설정 파일이 없는 첫 실행은 `GAMEART_BACKEND` 또는 기본 CUDA를 사용한다. CUDA가 없고 선택도 없으면 앱에서 장치를 먼저 지정한다. 설정 파일이 있으면 저장된 전용 장치가 우선한다. 수동 실행은 `-Backend`, `GAMEART_BACKEND`, CUDA 순으로 선택한다.
- **기존 서버** · 환경 점검에서 실제 주 장치와 메모리 옵션을 확인한다. 전용 설정과 서버 장치가 다르면 새 실제 요청을 차단한다. 공유 서버를 쓸 때는 전용 선택을 해제한다. AMD의 경우 기존 로컬 ComfyUI와 ROCm 조합을 직접 준비한다. PyTorch가 `cuda`로 보고해도 버전에 ROCm이 있거나 주 장치명에 Radeon이 있으면 ROCm으로 표시한다.

[실기 시험](compatibility-tests.md)에서 RTX 5070 Ti의 저메모리 서버 옵션을 적용해 생성과 편집을 확인했다. Ryzen 9 7950X3D는 기존 CUDA용 PyTorch를 CPU 모드로 실행하고 추가 옵션을 적용해 512×512 한 장을 확인했다. 전용 `venv-cpu`와 `venv-xpu` 설치 및 생성, AMD 서버 생성은 미검증이다. 지원하지 않는 장치에서는 시뮬레이션을 사용할 수 있다. 다른 장치로 자동 전환하거나 모델을 내려받지 않는다.

### 파일 검사 오류

| 표시 | 확인할 내용 |
|---|---|
| `MODEL_MISSING` · `PARTIAL_FILE` | 지정한 경로에 파일이 있는지, 브라우저 다운로드가 끝났는지 확인한다. |
| `MODEL_POINTER` · `HTML_RESPONSE` | 작은 포인터 파일이나 웹 페이지를 저장했다. 표의 직접 다운로드 링크를 사용한다. |
| `SIZE_MISMATCH` · `HASH_MISMATCH` | 파일 길이 또는 SHA-256이 다르다. 손상이나 동명 모델을 확인한다. 원본을 보존하고 올바른 파일로 다시 검사한다. |

[공식 텍스트 생성 템플릿](https://github.com/Comfy-Org/workflow_templates/blob/0805a5fd8701985515e2893b040d670e897ebdcd/templates/image_flux2_klein_text_to_image.json)의 VAE 링크는 Dev 저장소를 가리킨다. 같은 파일명의 다른 배포본과 혼동을 피하고 Klein 4B의 출처를 추적하기 위해 이 프로젝트는 Comfy-Org가 Klein 4B 저장소에 함께 올린 VAE를 사용한다. Dev 쪽의 동명 파일은 크기와 해시가 다르다.

## 실행과 종료

설치가 끝나면 PowerShell 7에서 전용 서버가 볼 수 있는 장치 목록을 확인한다. 다음은 CUDA 장치 목록에서 0번을 선택해 PyTorch 연산까지 시험하는 예다. 두 명령은 서버를 시작하지 않는다.

~~~powershell
.\scripts\Start-Comfy.ps1 -Backend cuda -ListDevices
.\scripts\Start-Comfy.ps1 -Backend cuda -CheckOnly -CudaDevice 0
~~~

전용 서버를 시작하려면 별도 창에서 다음 명령을 실행한다. 8188을 다른 프로그램이 사용 중이면 `-Port 8189`처럼 빈 포트를 지정한 뒤 앱에서도 맞춘다. LM Studio 포트와 서로 다른 값을 사용한다.

~~~powershell
.\scripts\Start-Comfy.ps1 -Backend cuda -CudaDevice 0 -Port 8188
~~~

- `-CudaDevice`는 PyTorch에서 보이는 장치 번호다. `CUDA_VISIBLE_DEVICES`가 설정된 PC에서는 `nvidia-smi`의 번호와 다를 수 있다. 명시한 번호를 우선하고, 생략하면 `GAMEART_CUDA_DEVICE` 환경 변수 또는 기본값 0을 쓴다. 설치 시에도 `Setup-Comfy.ps1 -CudaDevice 1`처럼 검사 장치를 선택할 수 있다.
- 새 전용 서버를 시작할 때는 해당 장치에서 PyTorch 연산을 한 뒤 서버의 시작 인자와 주 장치 이름·논리 번호를 대조한다. CUDA는 선택한 장치 하나만 보이도록 기동하므로 서버 쪽에서는 `cuda:0`으로 표시된다. 다른 모델 루트를 쓰려면 `-ModelDir`에 지정하고 앱의 모델 폴더도 맞춘다. `CARGO_TARGET_DIR`이 저장소 밖에 있거나 여러 `models` 폴더가 있으면 앱에도 서버가 사용할 절대 경로를 직접 지정한다.
- [간편 실행기](../Start-GameArt.cmd)는 릴리스 설정 파일이 없으면 8188 포트를 확인한다. 저장된 설정이 있으면 **이 앱 전용 ComfyUI 서버**가 켜진 경우에만 해당 포트와 모델 폴더로 시작을 시도한다. 공유 설정에서는 사용자가 기존 서버를 직접 관리한다. 어느 경우에도 이미 실행 중인 서버의 GPU 설정을 바꾸지 않는다. 환경 점검 화면의 전용 설정은 실행 취소 권한에도 영향을 주므로 공유 서버에서는 끈다.
- 릴리스 설정 `%LOCALAPPDATA%\studio.gameart.klein\settings.json`이 손상됐거나 알 수 없는 설정, 잘못된 포트 또는 장치가 있으면 실행기는 자동 시작을 중단하고 원본을 유지한다. 앱 **환경 점검**에서 서버 사용 방식, 모델 폴더, 포트와 장치를 확인한 뒤 직접 다시 저장한다. 다른 버전에서 만든 설정이라면 먼저 버전과 백업을 확인한다.

명령 프롬프트에서도 서버를 같은 방식으로 시작할 수 있다.

~~~bat
.runtime\venv\Scripts\python.exe -B -X utf8 scripts\comfy_runtime.py start --backend cuda --port 8188 --cuda-device 0
~~~

기본 주소는 `http://127.0.0.1:8188`, 모델 루트는 `.runtime/ComfyUI/models`다. 앱 **환경 점검**에서 주 장치, 표준 문구 생성, 일반·저메모리 참조 편집의 준비 상태를 각각 확인한다. `-CheckServer`로는 서버 버전만 확인할 수 있다.

서버는 루프백에만 연결한다. `--offline`, `HF_HUB_OFFLINE=1`, `--disable-all-custom-nodes`, `--disable-metadata`를 적용해 ComfyUI 외부 연동, 커스텀 노드와 PNG의 프롬프트 기록을 제한한다. 서버 이력과 `.runtime/ComfyUI/output`의 중간 결과, [참조 이미지 편집](reference-images.md)에 쓴 `.runtime/ComfyUI/input/gameart`의 사본은 남을 수 있다. 이 폴더를 고객에게 전달하지 않는다. 앱 종료 후에도 서버가 유지되며, 직접 실행한 터미널에서 Ctrl+C로 종료한다.

## 실제 생성 시험

**환경 점검 → 실제 생성 시험**에서 문구 생성이나 참조 편집을 선택한다. 기본값은 512×512 문구 생성이다. 목표 크기를 바꾸거나 참조 편집을 선택할 때마다 **실제 1장 시험하기**를 눌러 별도로 확인한다. 각 변은 512~1536 사이의 16 배수이며 면적은 1,572,864픽셀 이하다. 편집은 코드로 그린 호수 이미지를 사용한다. 사용자의 원화와 작업 문구를 가져오지 않는다.

서버가 처리 중이거나 환경이 바뀌면 시험을 시작하지 않는다. 시험 전후 환경을 확인하고, 임시 프로젝트에서 PNG를 저장한 뒤 다시 읽어 SHA-256·크기·디코딩을 확인한다. 서버 측 파일과 이력은 유지한다. 앱 데이터 루트의 `generation-trials.json`에는 최근 24건의 환경 식별값, 시간, 방식, 크기와 결과를 저장한다. 장치·드라이버·서버·설정·모델·그래프가 바뀐 경우 기존 시험은 과거 환경 기록으로 남는다. 여유 메모리 변화만으로는 기록을 무효화하지 않는다.

## 생성 오류 복구

| 증상 | 조치 |
|---|---|
| `SERVER_OFFLINE` · `PORT_CONFLICT` | 서버가 실행 중인지 확인한다. 다른 프로그램이 사용 중이면 임의로 종료하지 말고 서버와 앱의 포트를 함께 변경한다. |
| `VERSION_MISMATCH` · `NODE_MISSING` · `GRAPH_INCOMPATIBLE` | ComfyUI 버전, 필요한 노드와 등록 파일 이름을 확인한다. 문구 생성과 참조 편집의 준비 상태를 각각 확인한다. |
| `GPU_RUNTIME` · `CUDA_TEST_FAILED` · `CUDA_MISMATCH` · `XPU_UNAVAILABLE` | 전용 서버 설정, 장치 목록과 드라이버, PyTorch 버전을 확인하고 선택한 장치에서 `-CheckOnly`를 다시 실행한다. |
| `RAM_OOM` | 시스템 RAM이 부족하다. 기획 모델 등 다른 프로그램의 메모리 사용량을 줄인다. CPU 오프로딩도 RAM을 사용한다. 여유를 확보하고 해상도를 낮춰 한 장부터 시험한다. |
| `GPU_OOM` · `OOM_LOAD` | 모델 준비 중이다. 다른 GPU 작업이 끝난 뒤 재시도한다. 기획용 모델에 CPU를 사용해 메모리를 확보할 수도 있다. |
| `GPU_OOM` · `OOM_SAMPLE` · `OOM_DECODE` | 샘플링이나 디코딩 중이다. 작업 대기열에서 **해상도 축소안 검토**를 열고 크기를 승인한다. 단계 미확인일 때는 서버 상태와 가용량부터 확인한다. |
| `STORAGE_FULL` | 앱과 서버 저장소의 여유 공간을 확인한다. 이미 접수된 작업은 저장 공간 확보 후 기존 서버 이력으로 복구한다. |
| `SUBMIT_UNKNOWN` · 서버 확인 필요 | 서버의 대기열과 이력을 확인한다. **제출 여부 수동 판정**에서 판정자와 근거를 입력한다. 기존 작업 이력 재조회를 선택하면 저장된 작업 번호로 조회하며 새 생성 요청을 보내지 않는다. |

축소 승인 후 대기열을 재개하면 한 장을 먼저 시험한다. 저장에 성공하면 같은 원본 묶음·크기·참조의 미시도 작업 중 보호 영역과 호환되는 항목에만 적용을 제안한다. 적용 또는 기존 크기 유지를 선택한 뒤 재개한다. 전신 축소를 승인해도 다른 크기의 표정 작업은 유지된다. 재실패하면 대기열을 다시 멈춘다. v7에서 여러 요청으로 분리된 자동 제작 묶음은 정확히 연결할 수 있는 동일 요청 안에서만 적용한다.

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

LM Studio와 `lms` CLI를 준비하고 [기획용 GGUF 직접 다운로드](https://huggingface.co/lmstudio-community/Qwen3-4B-Instruct-2507-GGUF/resolve/4edb920b6f14e3b9284d4502a6485103d72cde05/Qwen3-4B-Instruct-2507-Q4_K_M.gguf) 링크로 파일을 받는다. 아래 예시는 Downloads에 있는 파일의 해시를 확인한 뒤 등록한다. 이미 등록했다면 건너뛴다.

~~~powershell
$file = Join-Path $HOME 'Downloads/Qwen3-4B-Instruct-2507-Q4_K_M.gguf'
if ((Get-FileHash -LiteralPath $file).Hash -ne "8cdb57cbb880d313736a9bc4e3d3d2485f145b5e19cf33783746e753e82641fc") { throw "기획 모델 해시 불일치" }
lms import $file --hard-link --user-repo lmstudio-community/Qwen3-4B-Instruct-2507-GGUF --yes
~~~

자동 편집기의 GPU 가속을 쓰려면 아래에서 서버만 시작하면 된다. 이미 켜져 있으면 이 단계도 생략한다. 두 번째와 세 번째 명령은 CPU 기획 모델을 별도로 사용할 때 실행한다. CPU 모델은 한 시간 동안 사용하지 않으면 내려간다.

~~~powershell
lms server start --bind 127.0.0.1 --port 1234
lms load qwen3-4b-instruct-2507 --gpu off -c 4096 --parallel 1 --identifier gameart-planner --ttl 3600 --yes
cargo run --release --locked -p gameart-engine --example plan -- gameart-planner
~~~

기획 화면에서 `gameart-planner`를 선택하고 잠금 조건, 변경 요청, 선택한 자료와 출력 문구를 대조한다. 시험에서는 은발 유지와 붉은 머리 변경 사이의 충돌을 표시했고 종이 질감과 미소를 반영했다. 이끼색이 녹갈색으로 번역된 사례가 있어 실제 제출 전 영문 색상과 장비 위치를 확인한다. 모델을 쓰지 않아도 수동 편집으로 진행할 수 있다.

### 자동 편집기에서 기획 모델 사용하기

**작업실 → 캐릭터 또는 배경 → 자동 편집기 → 로컬 LLM**을 연다. [입력 예시와 후보 선택 방법](prompt-editor.md)을 참고한다. [LM Studio의 JSON 스키마 출력](https://lmstudio.ai/docs/developer/openai-compat/structured-output)을 지원하는 대화 모델을 사용한다. 모델에 따라 형식이나 언어가 맞지 않을 수 있다. 응답 검증에 실패하면 한 번 더 요청한다. 오류가 계속되면 설명을 줄이거나 모델을 바꾼다. 이미지 생성 중에는 완료 후 다시 시도한다.

**Qwen3 4B · GPU 가속**은 Windows 기본 설치 경로의 LM Studio CLI와 위의 Q4_K_M 파일, 로컬 서버 1234 포트, `nvidia-smi`가 인식하는 NVIDIA GPU 한 장을 사용한다. 해당 조건이 맞지 않으면 LM Studio의 일반 모델을 선택할 수 있다. 새 기획에서는 GPU 옵션을 먼저 제안하며 기존 초안에 적용한 모델은 그대로 선택한다.

GPU 요청은 [LM Studio CLI의 GPU 적재와 유휴 시간 설정](https://lmstudio.ai/docs/cli/local-models/load)에 따라 전용 인스턴스를 `--gpu max -c 4096 --parallel 1 --ttl 60`으로 시작한다. 후보를 만든 뒤 [이번 인스턴스만 해제](https://lmstudio.ai/docs/developer/rest/unload)한다. 앱이 비정상 종료돼도 LM Studio에서 유휴 60초 후 정리할 수 있다. 이미지 생성과 기획 요청은 같은 잠금을 사용한다.

이 PC에서 `lms load qwen3-4b-instruct-2507 --gpu max -c 4096 --parallel 1 --estimate-only`의 예상치는 2.69 GiB였다. 앱은 실행 중 추가 사용량을 고려해 3.5 GiB 이상의 여유 공간을 확인한다. 부족할 때 사용자가 캐시 정리를 선택한 경우에만 ComfyUI의 실행·대기열이 모두 비어 있는지 확인하고 메모리에 남아 있는 모델을 해제한다. 디스크의 이미지와 가중치는 유지된다.

**후보 수**는 1~12개로 설정할 수 있다. 응답이 길어져 잘리는 것을 줄이기 위해 한 번에 최대 두 개씩 생성한다. 예를 들어 5개를 선택하면 두 개, 두 개, 한 개 순서로 요청한다. 요청 전체에 GPU 모델을 한 번만 불러온다. 중간 결과는 생성되는 대로 보여 주며, 앞서 받은 제목과 소재를 다음 요청에 포함한다.

아래 검사는 임시 프로젝트에서 유리 공예와 재즈를 결합한 추리 리듬 게임을 요청한다. 캐릭터와 배경에 같은 화풍, 조명과 팔레트를 고정했다. RTX 5070 Ti가 장착된 PC에서 CPU 한 번, GPU 두 번을 측정했다. GPU 시간에는 임시 모델 적재와 해제가 포함된다. GPU 두 번째 측정에서는 캐릭터 요청 시 유휴 ComfyUI 모델도 해제했다. 응답 길이와 재시도, PC 부하에 따라 달라질 수 있다.

| 후보 수 | CPU | GPU 1차 | GPU 2차 |
|---|---:|---:|---:|
| 캐릭터 2개 | 65.1초 | 14.9초 | 9.4초 |
| 배경 2개 | 34.5초 | 7.6초 | 6.9초 |

~~~powershell
cargo run --locked -p gameart-engine --example prompt_ideas -- gameart-planner
cargo run --locked -p gameart-engine --example prompt_ideas -- gameart-gpu-qwen3-4b
cargo run --locked -p gameart-engine --example prompt_ideas -- gameart-gpu-qwen3-4b background --count 4
cargo run --locked -p gameart-engine --example prompt_ideas -- gameart-gpu-qwen3-4b character --count 5
~~~

Windows 앱에서 후보 선택부터 작업실 적용까지 확인하려면 프런트엔드를 빌드한 후 아래 검사를 실행한다. 이미지 생성은 시뮬레이션으로 진행한다.

~~~powershell
npm --prefix apps/desktop run build
$env:GAMEART_IDEAS_SMOKE = '1'
try {
    cargo test --release --locked -p gameart --features custom-protocol standalone_webview -- --ignored --nocapture
} finally {
    Remove-Item Env:GAMEART_IDEAS_SMOKE
}
~~~

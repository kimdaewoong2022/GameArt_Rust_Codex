"""Preflight a dedicated inference runtime. Never manage an existing server."""
import argparse
import http.client
import json
import os
from pathlib import Path
import socket
import stat
import subprocess
import sys
import sysconfig
import time

COMFY = Path(__file__).resolve().parents[1] / ".runtime" / "ComfyUI"
VERSION = "0.49.0"
ENVIRONMENTS = {"cuda": "venv", "cpu": "venv-cpu", "xpu": "venv-xpu"}
MAX_SETTINGS_BYTES = 256 * 1024  # Match crates/engine/src/settings_store.rs.


def _drive_type(root):
    import ctypes
    return ctypes.windll.kernel32.GetDriveTypeW(root)


def check_local_path(path, allow_missing=False):
    drive = path.drive.removeprefix("\\\\?\\")
    if (not path.is_absolute() or ".." in path.parts
            or (os.name == "nt" and (len(drive) != 2 or not drive.endswith(":")
                                    or _drive_type(drive + "\\") not in (2, 3, 5, 6)))):
        raise ValueError("로컬 드라이브의 절대 경로를 지정하세요. 네트워크 드라이브는 사용할 수 없습니다.")
    for parent in (*reversed(path.parents), path):
        try:
            info = parent.lstat()
        except FileNotFoundError:
            if allow_missing:
                return
            raise
        if (stat.S_ISLNK(info.st_mode) or
                getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
            raise ValueError("설정과 모델 폴더에는 연결 경로를 사용할 수 없습니다.")


def _settings_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate setting")
    return obj


def auto_settings(file):
    # Match the engine's required fields, defaults and deny_unknown_fields.
    # A damaged file must never be treated as a first launch or be rewritten.
    check_local_path(file, allow_missing=True)
    try:
        with file.open("rb") as stream:
            raw = stream.read(MAX_SETTINGS_BYTES + 1)
    except FileNotFoundError:
        return 8188, COMFY / "models", "cuda", False
    error = "설정 파일 오류로 자동 시작을 중단했습니다. 앱의 환경 점검에서 설정을 확인하고 다시 저장하세요."
    if len(raw) > MAX_SETTINGS_BYTES:
        raise ValueError(error)
    try:
        config = json.loads(raw.decode("utf-8"), object_pairs_hook=_settings_object)
    except (ValueError, RecursionError):
        raise ValueError(error) from None
    known = {"modelDir", "comfyPort", "lmPort", "dedicatedComfy", "serverBackend", "lowMemory"}
    if not isinstance(config, dict) or config.keys() - known:
        raise ValueError(error)
    port, lm_port, models = config.get("comfyPort"), config.get("lmPort"), config.get("modelDir")
    backend, low_memory = config.get("serverBackend", "cuda"), config.get("lowMemory", False)
    dedicated = config.get("dedicatedComfy", False)
    if (not all(type(p) is int and 1 <= p <= 65535 for p in (port, lm_port)) or port == lm_port
            or not isinstance(models, str) or not isinstance(dedicated, bool)
            or not isinstance(backend, str) or backend not in ENVIRONMENTS
            or not isinstance(low_memory, bool)):
        raise ValueError(error)
    models.encode("utf-8")  # Reject unpaired surrogate escapes as serde_json does.
    if not dedicated:
        print("공유 서버 설정입니다. 전용 서버를 자동 시작하려면 환경 점검에서 "
              "‘이 앱 전용 ComfyUI 서버’를 선택하고 저장하세요.")
        return None
    root = Path(models.strip()) if models.strip() else COMFY / "models"
    check_local_path(root, allow_missing=True)
    return port, root, backend, low_memory


def check_model_directory(models):
    check_local_path(models)
    if not models.is_dir():
        raise ValueError("모델 폴더를 확인하세요.")
    # ComfyUI also searches unet before diffusion_models and can prepend extra paths.
    manifest = json.loads(Path(__file__).with_name("models.json").read_text(encoding="utf-8"))
    if ((COMFY / "extra_model_paths.yaml").is_file() or
            any((models / "unet" / item["filename"]).exists()
                for item in manifest if item["subdir"] == "diffusion_models")):
        print("주의 · extra_model_paths.yaml 또는 unet 폴더에서 동명 파일을 먼저 불러올 수 "
              "있습니다. 생성 전에 서버의 모델 검색 순서를 확인하세요.", file=sys.stderr)


def device_check(backend, index):
    import torch  # Only the dedicated venv needs PyTorch.
    label = backend.upper()
    if backend == "cpu":
        if index is None:
            print("CPU · 시스템 메모리 사용")
            return
        target = name = "cpu"
    else:
        api = getattr(torch, backend, None)
        count = api.device_count() if api and api.is_available() else 0
        if not count:
            raise RuntimeError(f"{label}_UNAVAILABLE · 드라이버와 {label} 지원 PyTorch를 확인하세요.")
        if index is None:
            for i in range(count):
                dev = api.get_device_properties(i)
                print(f"{i} · {dev.name} · {dev.total_memory / 2**30:.1f} GiB")
            if backend == "xpu":
                print("XPU 전용 서버는 보이는 첫 번째 장치(0)를 사용합니다.")
            return
        if not 0 <= index < count or (backend == "xpu" and index != 0):
            raise ValueError(f"{label}_DEVICE · -ListDevices로 장치 번호를 확인하세요.")
        api.set_device(index)
        target = f"{backend}:{index}"
        name = api.get_device_name(index)
    # .item() synchronizes the result. A name query alone misses unsupported kernels.
    result = (torch.ones(4, device=target) * 3).sum().item()
    if result != 12:
        raise RuntimeError(f"{label}_TEST_FAILED · 계산 결과가 예상과 다릅니다.")
    print(f"PyTorch {torch.__version__} · {target} 연산 성공", file=sys.stderr)
    print(name)


def check_interpreter():
    if (sys.implementation.name != "cpython" or sys.version_info[:2] != (3, 12)
            or sysconfig.get_platform() != "win-amd64" or sys.prefix == sys.base_prefix):
        raise RuntimeError("PYTHON_VENV · 전용 환경에 CPython 3.12 Windows x64가 필요합니다. "
                           "Setup-Comfy.ps1 -CheckPython 으로 선택한 환경을 점검하세요.")


def selected_token(index):
    # A CUDA ordinal is relative to the caller's visibility mask. ComfyUI overwrites
    # that mask via --cuda-device, so pass through the chosen token (possibly a UUID).
    mask = os.environ.get("CUDA_VISIBLE_DEVICES")
    if mask is None:
        return str(index)
    tokens = mask.split(",")
    token = tokens[index].strip() if 0 <= index < len(tokens) else ""
    if not (token.isdecimal() or token.startswith(("GPU-", "MIG-"))):
        raise ValueError("CUDA_VISIBLE_DEVICES와 -ListDevices 결과를 확인하세요.")
    return token


def port_available(port):
    # On Windows, connect() to an unused loopback port can time out rather
    # than fail immediately. Check availability without listening on the port.
    with socket.socket() as probe:
        try:
            probe.bind(("127.0.0.1", port))
        except OSError:
            return False
    return True


def server_stats(port):
    # Do not follow redirects, consult proxies or print server responses/argv.
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
    try:
        try:
            connection.connect()
        except (ConnectionRefusedError, TimeoutError):
            return None
        connection.request("GET", "/system_stats")
        response = connection.getresponse()
        if response.status != 200:
            raise ValueError()
        stats = json.loads(response.read(1024 * 1024))
        if stats["system"]["comfyui_version"] != VERSION:
            raise RuntimeError(f"COMFY_VERSION · {port} 포트의 서버 버전을 확인하세요. "
                               f"지원 버전은 {VERSION}입니다.")
        return stats
    except (OSError, http.client.HTTPException, KeyError, TypeError, ValueError) as exc:
        raise RuntimeError(f"PORT_BUSY · {port} 포트를 사용 중이거나 응답이 올바르지 않습니다. "
                           "포트를 확인하고 환경 점검을 다시 실행하세요.") from exc
    finally:
        connection.close()


def verify_startup(stats, arguments, device_name, backend="cuda"):
    # ComfyUI 0.49.0 returns sys.argv and lists the primary device first.
    devices = stats.get("devices")
    first = devices[0] if isinstance(devices, list) and devices else None
    index = None if backend == "cpu" else 0
    expected = "cpu" if backend == "cpu" else f"{backend}:0 {device_name}"
    if (stats["system"].get("argv") != arguments or not isinstance(first, dict)
            or first.get("type") != backend or first.get("index") != index
            or str(first.get("name")).split(" : ", 1)[0] != expected):
        raise RuntimeError(f"{backend.upper()}_MISMATCH · 실행한 서버 또는 주 장치가 선택과 다릅니다. "
                           "생성 전에 서버 콘솔과 환경 점검을 확인하세요.")


def start(port, models, index, automatic, backend="cuda", low_memory=False):
    if not port_available(port):
        if server_stats(port) is None:
            raise RuntimeError(f"PORT_BUSY · {port} 포트를 사용할 수 없습니다. "
                               "서버와 앱에서 다른 포트를 선택하세요.")
        print(f"ComfyUI {VERSION} · 이미 {port} 포트를 사용 중입니다. "
              "기존 서버의 장치와 메모리 설정을 유지합니다. 앱에서 실제 설정을 확인하세요.")
        return
    check_model_directory(models)
    # Auto mode may have been bootstrapped by another venv. Never fall back to
    # its torch installation when the selected backend hasn't been installed.
    python = COMFY.parent / ENVIRONMENTS[backend] / "Scripts" / "python.exe"
    check_local_path(python, allow_missing=True)
    if not python.is_file():
        raise RuntimeError(f"먼저 scripts/Setup-Comfy.ps1 -RuntimeOnly -Backend {backend} 를 실행하세요.")
    # Release the probe process and its allocations before ComfyUI starts.
    probe_args = ["--backend", backend]
    if backend == "cuda":
        probe_args.extend(["--cuda-device", str(index)])
    probe = subprocess.run(
        [str(python), "-B", "-X", "utf8", __file__, "check", *probe_args],
        stdout=subprocess.PIPE, encoding="utf-8", timeout=90,
    )
    name = probe.stdout.strip()
    if probe.returncode or not name:
        raise RuntimeError(f"{backend.upper()}_TEST_FAILED · PyTorch와 -ListDevices 결과를 확인하세요.")
    environment = dict(os.environ, HF_HUB_OFFLINE="1")
    arguments = [
        str(COMFY / "main.py"), "--listen", "127.0.0.1", "--port", str(port),
        "--models-directory", str(models),
        "--offline", "--disable-auto-launch", "--disable-all-custom-nodes",
        "--disable-metadata", "--disable-product-tips",
    ]
    if backend == "cuda":
        token = selected_token(index)
        environment["CUDA_VISIBLE_DEVICES"] = token
        arguments.extend(["--cuda-device", token])
    if backend == "cpu":
        arguments.append("--cpu")  # Mutually exclusive with --lowvram.
    elif low_memory:
        # ComfyUI 0.49.0 ignores --lowvram with dynamic VRAM enabled.
        arguments.extend(["--disable-dynamic-vram", "--lowvram", "--cpu-vae"])
    elif backend == "xpu":
        arguments.append("--disable-dynamic-vram")
    if "--lowvram" in arguments:
        print("저메모리 서버 · 텍스트 인코더와 VAE가 시스템 RAM을 사용합니다.")
    print(f"전용 ComfyUI 실행 중 · {port} · {backend.upper()} · {name}", flush=True)
    # The quick launcher gives the server its own console for Ctrl+C.
    process = subprocess.Popen(
        [str(python), "-u", *arguments], env=environment,
        creationflags=subprocess.CREATE_NEW_CONSOLE if automatic else 0,
    )
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"전용 서버 시작 실패 · 종료 코드 {process.returncode}")
        stats = server_stats(port)
        if stats is not None:
            verify_startup(stats, arguments, name, backend)
            print(f"전용 서버 확인 완료 · {name} · 서버 창에서 Ctrl+C로 종료")
            break
        time.sleep(0.5)
    else:
        raise RuntimeError("서버 시작 확인 시간 초과 · 서버 창을 확인하고 앱에서 다시 점검하세요.")
    if not automatic and process.wait():
        raise RuntimeError(f"서버 종료 코드 {process.returncode}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["list", "check", "start", "auto"])
    parser.add_argument("--backend", choices=ENVIRONMENTS)
    parser.add_argument("--low-memory", action="store_true")
    parser.add_argument("--cuda-device", type=int)
    parser.add_argument("--port", type=int, default=8188)
    parser.add_argument("--model-dir", type=Path, default=COMFY / "models")
    args = parser.parse_args()
    backend = args.backend or os.environ.get("GAMEART_BACKEND", "").lower() or "cuda"
    if args.action == "auto":
        local = Path(os.environ["LOCALAPPDATA"])
        path = local / "studio.gameart.klein" / "settings.json"
        config = auto_settings(path)
        if config is None:
            return
        args.port, args.model_dir, saved_backend, saved_low = config
        # The app enforces the saved backend on dedicated servers, including
        # the CUDA default used for older settings without a backend field.
        if path.exists():
            backend = saved_backend
        elif (not args.backend and not os.environ.get("GAMEART_BACKEND")
              and not (COMFY.parent / ENVIRONMENTS["cuda"] / "Scripts" / "python.exe").is_file()):
            print("환경 점검에서 설치한 전용 서버 시작 장치를 선택하고 저장하세요.")
            return
        args.low_memory = saved_low or args.low_memory
    if backend not in ENVIRONMENTS:
        parser.error("GAMEART_BACKEND는 cuda, cpu, xpu 중에서 선택하세요.")
    if args.cuda_device is not None and backend != "cuda":
        parser.error("--cuda-device는 CUDA 전용입니다.")
    index = args.cuda_device
    if index is None:
        index = int(os.environ.get("GAMEART_CUDA_DEVICE", "0")) if backend == "cuda" else 0
    if args.action in ("list", "check"):
        check_interpreter()
    if args.action == "list":
        device_check(backend, None)
    elif args.action == "check":
        device_check(backend, index)
    elif 1 <= args.port <= 65535:
        start(args.port, args.model_dir, index, args.action == "auto", backend, args.low_memory)
    else:
        parser.error("포트는 1~65535 범위여야 합니다.")


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
    except (RuntimeError, OSError, ValueError, ImportError, KeyError, subprocess.TimeoutExpired) as error:
        print(error, file=sys.stderr)
        sys.exit(1)

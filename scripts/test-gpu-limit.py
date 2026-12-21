"""Opt-in ComfyUI integration test. Cap only this process's CUDA allocator.

Run with .runtime/venv after building the gpu_limit Rust release example.
The ordinary server on 8188 handles the explicitly approved smaller job.
"""
import asyncio
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
COMFY = ROOT / ".runtime" / "ComfyUI"
EXAMPLE = ROOT / "target" / "release" / "examples" / "gpu_limit.exe"


async def exercise(server, work):
    from aiohttp import web
    await server.setup()
    runner = web.AppRunner(server.app, access_log=None)
    await runner.setup()
    publish = asyncio.create_task(server.publish_loop())
    try:
        await web.TCPSite(runner, "127.0.0.1", 0).start()
        server.address, server.port = runner.addresses[0]
        await asyncio.to_thread(
            subprocess.run, [str(EXAMPLE), str(work / "qa"), str(server.port)],
            cwd=ROOT, check=True, timeout=240,
        )
    finally:
        publish.cancel()
        await asyncio.gather(publish, return_exceptions=True)
        await runner.cleanup()
        await server.client_session.close()


def main():
    if not EXAMPLE.is_file() or not (COMFY / "main.py").is_file():
        raise RuntimeError("Prepare the runtime and build the gpu_limit example first")
    os.environ.update(HF_HUB_OFFLINE="1", HF_HUB_DISABLE_TELEMETRY="1", DO_NOT_TRACK="1")
    root = ROOT / ".local"
    root.mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(dir=root, prefix="gpu-limit-"))
    print("Test files:", work, flush=True)
    sys.path.insert(0, str(COMFY))
    sys.argv = [
        str(COMFY / "main.py"), "--listen", "127.0.0.1",
        "--offline", "--disable-all-custom-nodes", "--disable-auto-launch",
        "--disable-product-tips", "--disable-metadata", "--disable-dynamic-vram",
        "--disable-cuda-malloc", "--base-directory", str(work),
        "--models-directory", str(COMFY / "models"),
    ]
    import torch
    # Do not allocate filler tensors or change device-wide settings.
    torch.cuda.set_per_process_memory_fraction(0.01, 0)
    if torch.cuda.get_per_process_memory_fraction(0) > 0.011:
        raise RuntimeError("CUDA allocator limit not enforced")
    import main as comfy_main
    loop, server, _ = comfy_main.start_comfyui()
    try:
        loop.run_until_complete(exercise(server, work))
    finally:
        server.asset_manager.shutdown()
        loop.close()


if __name__ == "__main__":
    main()

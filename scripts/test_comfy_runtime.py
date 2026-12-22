"""Offline launcher regressions. No torch, installed server, GPU or models required."""
import io
import json
import os
from pathlib import Path
import runpy
import socket
import tempfile
import unittest
from unittest.mock import Mock, patch

import comfy_runtime as runtime


class RuntimeTests(unittest.TestCase):
    def test_gpu_limit_requires_an_explicit_destination_before_loading_torch(self):
        parse = runpy.run_path(str(Path(__file__).with_name("test-gpu-limit.py")))["destination"]
        with tempfile.TemporaryDirectory() as tmp, patch("sys.stderr", new_callable=io.StringIO):
            for args in ([], ["--server", "8188"], ["--models", tmp],
                         ["--server", "1234", "--models", tmp],
                         ["--server", "0", "--models", tmp]):
                with self.assertRaises(SystemExit):
                    parse(args)
            with self.assertRaises(ValueError):
                parse(["--server", "8188", "--models", "relative"])
            target = parse(["--server", "8189", "--models", tmp])
            self.assertEqual((target.server, target.models), (8189, Path(tmp)))

    def test_auto_uses_release_settings(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "settings.json"
            self.assertEqual(runtime.auto_settings(path), (8188, runtime.COMFY / "models", "cuda", False))
            path.write_text('{"comfyPort":8188,"lmPort":1234,"modelDir":""}', encoding="utf-8")
            self.assertIsNone(runtime.auto_settings(path))
            settings = dict(dedicatedComfy=True, comfyPort=8189, lmPort=1234,
                            modelDir=str(Path(tmp) / "모델 폴더"))
            path.write_text(json.dumps(settings), encoding="utf-8")
            self.assertEqual(runtime.auto_settings(path), (8189, Path(settings["modelDir"]), "cuda", False))
            for key, invalid in [("lowMemory", "false"), ("lowMemory", 1),
                                 ("serverBackend", "other"), ("serverBackend", [])]:
                path.write_text(json.dumps({**settings, key: invalid}), encoding="utf-8")
                with self.assertRaises(ValueError):
                    runtime.auto_settings(path)
            for invalid in [0, -1, 65536, True, 1234, "8188"]:
                settings["comfyPort"] = invalid
                path.write_text(json.dumps(settings), encoding="utf-8")
                with self.assertRaises(ValueError):
                    runtime.auto_settings(path)

    @patch("comfy_runtime.start")
    def test_first_run_without_cuda_does_not_guess_an_alternative(self, start):
        with (tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, LOCALAPPDATA=tmp,
              GAMEART_BACKEND=""), patch("comfy_runtime.COMFY", Path(tmp) / "ComfyUI"),
              patch("sys.argv", ["comfy_runtime.py", "auto"])):
            runtime.main()
            start.assert_not_called()

    @patch("comfy_runtime.start")
    def test_automatic_launch_honors_dedicated_settings_over_environment(self, start):
        with (tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, LOCALAPPDATA=tmp,
              GAMEART_BACKEND="CPU", GAMEART_CUDA_DEVICE="not-used-for-intel"),
              patch("sys.argv", ["comfy_runtime.py", "auto"])):
            path = Path(tmp) / "studio.gameart.klein" / "settings.json"
            runtime.main()
            start.assert_called_once_with(8188, runtime.COMFY / "models", 0, True, "cpu", False)
            start.reset_mock()
            path.parent.mkdir()
            config = dict(dedicatedComfy=True, comfyPort=8515, serverBackend="xpu", lowMemory=True,
                          lmPort=1234, modelDir="")
            path.write_text(json.dumps(config), encoding="utf-8")
            runtime.main()
            start.assert_called_once_with(8515, runtime.COMFY / "models", 0, True, "xpu", True)
            # An environment override does not allow automatic startup in shared mode.
            start.reset_mock()
            path.write_text(json.dumps({**config, "dedicatedComfy": False}), encoding="utf-8")
            runtime.main()
            start.assert_not_called()

    @patch("comfy_runtime.start")
    def test_malformed_settings_block_start_and_remain_intact(self, start):
        with (tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, LOCALAPPDATA=tmp,
              GAMEART_BACKEND="cpu"), patch("sys.argv", ["comfy_runtime.py", "auto"])):
            path = Path(tmp) / "studio.gameart.klein" / "settings.json"
            path.parent.mkdir()
            saved = dict(dedicatedComfy=True, comfyPort=8188, lmPort=1234, modelDir="")
            raw = json.dumps(saved).encode()
            broken = [b'\xff', b'{', b'null', b'[]', b'\xef\xbb\xbf' + raw,
                      raw[:-1] + b',"comfyPort":8190}']
            for field in ("modelDir", "comfyPort", "lmPort"):
                broken.append(json.dumps({k: v for k, v in saved.items() if k != field}).encode())
            for key, value in [("future", 1), ("serverBackend", "bad"), ("modelDir", None),
                               ("modelDir", "relative"), ("modelDir", str(Path(tmp) / ".." / "models")),
                               ("dedicatedComfy", 1), ("lowMemory", 0), ("lmPort", 8188),
                               ("lmPort", True), ("lmPort", 0), ("lmPort", 65536)]:
                broken.append(json.dumps({**saved, key: value}).encode())
            for data in broken:
                with self.subTest(data=data):
                    path.write_bytes(data)
                    with self.assertRaises(ValueError):
                        runtime.main()
                    start.assert_not_called()
                    self.assertEqual(path.read_bytes(), data)

    def test_settings_size_and_unicode_match_engine_limits(self):
        saved = dict(dedicatedComfy=True, comfyPort=8188, lmPort=1234, modelDir="")
        raw = json.dumps(saved).encode().ljust(runtime.MAX_SETTINGS_BYTES, b" ")
        invalid = json.dumps({**saved, "modelDir": "\ud800"}).encode()
        file = Mock()
        with patch("comfy_runtime.check_local_path"):
            file.open.side_effect = [io.BytesIO(raw), io.BytesIO(raw + b" "), io.BytesIO(invalid)]
            self.assertEqual(runtime.auto_settings(file)[0], 8188)
            with self.assertRaises(ValueError):
                runtime.auto_settings(file)
            with self.assertRaises(ValueError):
                runtime.auto_settings(file)

    @unittest.skipUnless(os.name == "nt", "Windows drive types")
    def test_network_drive_is_rejected_before_inspecting_files(self):
        path = Path("Z:/models")
        with patch("comfy_runtime._drive_type", return_value=4), patch.object(Path, "lstat") as inspect:
            with self.assertRaisesRegex(ValueError, "네트워크"):
                runtime.check_local_path(path)
            inspect.assert_not_called()

    def test_probe_requires_cpython_312_x64_venv(self):
        with (patch("comfy_runtime.sys") as system,
              patch("comfy_runtime.sysconfig.get_platform") as platform):
            system.implementation.name = "cpython"
            system.version_info = (3, 12, 16)
            system.prefix, system.base_prefix = "venv", "base"
            platform.return_value = "win-amd64"
            runtime.check_interpreter()
            for host in ["win32", "win-arm64"]:
                platform.return_value = host
                with self.assertRaisesRegex(RuntimeError, "PYTHON_VENV"):
                    runtime.check_interpreter()
            platform.return_value = "win-amd64"
            for key, value in [("version_info", (3, 13)), ("prefix", "base"),
                               ("implementation", Mock())]:
                with patch.object(system, key, value), self.assertRaisesRegex(RuntimeError, "PYTHON_VENV"):
                    runtime.check_interpreter()

    def test_cuda_probe_checks_operation_on_selected_gpu(self):
        torch = Mock(__version__="test")
        torch.cuda.device_count.return_value = 2
        result = Mock()
        result.sum.return_value.item.return_value = 12
        torch.ones.return_value.__mul__ = Mock(return_value=result)
        torch.cuda.get_device_name.return_value = "Example GPU"
        with patch.dict("sys.modules", torch=torch):
            runtime.device_check("cuda", 1)
            torch.cuda.set_device.assert_called_once_with(1)
            torch.ones.assert_called_once_with(4, device="cuda:1")
            with self.assertRaisesRegex(ValueError, "CUDA_DEVICE"):
                runtime.device_check("cuda", 2)
            result.sum.return_value.item.return_value = 0
            with self.assertRaisesRegex(RuntimeError, "CUDA_TEST_FAILED"):
                runtime.device_check("cuda", 1)
            torch.cuda.device_count.return_value = 0
            with self.assertRaisesRegex(RuntimeError, "CUDA_UNAVAILABLE"):
                runtime.device_check("cuda", 0)

    def test_cpu_and_xpu_probes_do_not_call_cuda_or_fall_back(self):
        torch = Mock(__version__="test")
        result = Mock()
        result.sum.return_value.item.return_value = 12
        torch.ones.return_value.__mul__ = Mock(return_value=result)
        with patch.dict("sys.modules", torch=torch):
            runtime.device_check("cpu", 0)
            torch.ones.assert_called_once_with(4, device="cpu")
            torch.ones.reset_mock()
            torch.xpu.is_available.return_value = False
            with self.assertRaisesRegex(RuntimeError, "XPU_UNAVAILABLE"):
                runtime.device_check("xpu", 0)
            torch.ones.assert_not_called()
            torch.xpu.is_available.return_value = True
            torch.xpu.device_count.return_value = 2
            torch.xpu.get_device_name.return_value = "Test Intel GPU"
            with self.assertRaisesRegex(ValueError, "XPU_DEVICE"):
                runtime.device_check("xpu", 1)
            runtime.device_check("xpu", 0)
            torch.xpu.set_device.assert_called_once_with(0)
            torch.ones.assert_called_once_with(4, device="xpu:0")
            self.assertEqual(torch.cuda.mock_calls, [])

    def test_check_port_availability_without_connecting(self):
        with socket.socket() as reserved:
            reserved.bind(("127.0.0.1", 0))
            port = reserved.getsockname()[1]
            self.assertFalse(runtime.port_available(port))
        self.assertTrue(runtime.port_available(port))

    @patch("comfy_runtime.port_available", lambda _: False)
    @patch("comfy_runtime.http.client.HTTPConnection")
    def test_port_busy_and_wrong_version_never_start_server(self, http):
        response = http.return_value.getresponse.return_value
        response.status = 200
        with patch("comfy_runtime.subprocess.run") as probe, patch("comfy_runtime.subprocess.Popen") as spawn:
            for body, error in [(b"not json", "PORT_BUSY"),
                                (b'{"system":{"comfyui_version":"0.2.0"}}', "COMFY_VERSION")]:
                response.read.return_value = body
                with self.assertRaisesRegex(RuntimeError, error):
                    runtime.start(8189, Path("."), 1, True)
            response.read.return_value = b'{"system":{"comfyui_version":"0.49.0"}}'
            runtime.start(8189, Path("."), 1, True)
            probe.assert_not_called()
            spawn.assert_not_called()
        http.return_value.request.assert_called_with("GET", "/system_stats")
        http.return_value.connect.side_effect = ConnectionRefusedError
        self.assertIsNone(runtime.server_stats(8189))
        http.return_value.connect.side_effect = TimeoutError
        with self.assertRaisesRegex(RuntimeError, "PORT_BUSY"):
            runtime.start(8189, Path("."), 1, True)

    @patch("comfy_runtime.port_available", lambda _: True)
    @patch("comfy_runtime.subprocess.CREATE_NEW_CONSOLE", 16, create=True)
    @patch("comfy_runtime.subprocess.Popen")
    @patch("comfy_runtime.subprocess.run")
    @patch("comfy_runtime.server_stats")
    def test_selected_device_remaps_and_verifies_server(self, stats, probe, spawn):
        with (tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, CUDA_VISIBLE_DEVICES="3,2"),
              patch.object(runtime, "COMFY", Path(tmp) / "ComfyUI")):
            python = Path(tmp) / "venv/Scripts/python.exe"
            python.parent.mkdir(parents=True)
            python.touch()
            models = Path(tmp) / "모델 폴더"
            models.mkdir()
            probe.return_value = Mock(returncode=0, stdout="Example GPU\n")
            spawn.return_value.poll.return_value = None

            def reply(port):
                if not spawn.called:
                    return None
                return {"system": {"argv": spawn.call_args.args[0][2:]},
                        "devices": [{"type": "cuda", "index": 0, "name": "cuda:0 Example GPU : backend"}]}

            stats.side_effect = reply
            runtime.start(8189, models, 1, True)
            self.assertEqual(probe.call_args.args[0][-2:], ["--cuda-device", "1"])
            self.assertEqual(spawn.call_args.kwargs["env"]["CUDA_VISIBLE_DEVICES"], "2")
            self.assertEqual(spawn.call_args.kwargs["env"]["HF_HUB_OFFLINE"], "1")
            self.assertEqual(os.environ["CUDA_VISIBLE_DEVICES"], "3,2")
            arguments = spawn.call_args.args[0][2:]
            for key, value in [("--cuda-device", "2"), ("--models-directory", str(models)),
                               ("--port", "8189"), ("--listen", "127.0.0.1")]:
                self.assertEqual(arguments[arguments.index(key) + 1], value)
            for field, value in [("index", 1), ("type", "cpu"), ("name", "cuda:0 Different GPU")]:
                mismatch = reply(8189)
                mismatch["devices"][0][field] = value
                with self.assertRaisesRegex(RuntimeError, "CUDA_MISMATCH"):
                    runtime.verify_startup(mismatch, arguments, "Example GPU")
            with self.assertRaisesRegex(RuntimeError, "CUDA_MISMATCH"):
                runtime.verify_startup(reply(8189), ["wrong-server"], "Example GPU")

    @patch("comfy_runtime.port_available", lambda _: True)
    @patch("comfy_runtime.subprocess.CREATE_NEW_CONSOLE", 16, create=True)
    @patch("comfy_runtime.subprocess.Popen")
    @patch("comfy_runtime.subprocess.run")
    @patch("comfy_runtime.server_stats")
    def test_low_vram_and_isolated_environments(self, stats, probe, spawn):
        with (tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, CUDA_VISIBLE_DEVICES="2"),
              patch.object(runtime, "COMFY", Path(tmp) / "ComfyUI")):
            models = Path(tmp) / "models"
            models.mkdir()
            spawn.return_value.poll.return_value = None
            for backend, folder in [("cuda", "venv"), ("cpu", "venv-cpu"), ("xpu", "venv-xpu")]:
                with self.subTest(backend=backend):
                    spawn.reset_mock()
                    probe.reset_mock()
                    with self.assertRaisesRegex(RuntimeError, "Setup-Comfy"):
                        runtime.start(8189, models, 0, True, backend, True)
                    probe.assert_not_called()
                    spawn.assert_not_called()
                    python = Path(tmp) / folder / "Scripts/python.exe"
                    python.parent.mkdir(parents=True)
                    python.touch()
                    cpu = backend == "cpu"
                    name = "cpu" if cpu else "Test GPU"
                    probe.return_value = Mock(returncode=0, stdout=name + "\n")
                    device = dict(type=backend, index=None if cpu else 0,
                                  name="cpu" if cpu else f"{backend}:0 {name}")
                    stats.side_effect = lambda _: {
                        "system": {"argv": spawn.call_args.args[0][2:]}, "devices": [device],
                    }
                    runtime.start(8189, models, 0, True, backend, True)
                    self.assertEqual(probe.call_args.args[0][0], str(python))
                    self.assertEqual(spawn.call_args.args[0][0], str(python))
                    args = spawn.call_args.args[0][2:]
                    for flag in ["--disable-dynamic-vram", "--lowvram", "--cpu-vae"]:
                        self.assertEqual(flag in args, not cpu)
                    self.assertEqual("--cpu" in args, cpu)
                    self.assertEqual("--cuda-device" in args, backend == "cuda")
                    mismatch = {"system": {"argv": args}, "devices": [{**device, "type": "other"}]}
                    with self.assertRaisesRegex(RuntimeError, backend.upper() + "_MISMATCH"):
                        runtime.verify_startup(mismatch, args, name, backend)
                    runtime.start(8189, models, 0, True, backend, False)
                    standard = spawn.call_args.args[0][2:]
                    self.assertNotIn("--lowvram", standard)
                    self.assertNotIn("--cpu-vae", standard)
                    self.assertEqual("--disable-dynamic-vram" in standard, backend == "xpu")

    def test_model_directory_rules(self):
        with self.assertRaises(ValueError):
            runtime.check_model_directory(Path("relative"))
        with (tempfile.TemporaryDirectory() as tmp, patch.object(runtime, "COMFY", Path(tmp)),
              patch("sys.stderr", new_callable=io.StringIO) as warnings):
            (Path(tmp) / "extra_model_paths.yaml").touch()
            runtime.check_model_directory(Path(tmp))
            self.assertIn("extra_model_paths.yaml", warnings.getvalue())


if __name__ == "__main__":
    unittest.main()

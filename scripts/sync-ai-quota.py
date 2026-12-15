"""Refresh LCD quota fields using the signed-in providers' local clients."""
import argparse
from concurrent.futures import ThreadPoolExecutor, wait
from datetime import datetime
import http.client
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

DEFAULT_QUOTA_FILE = Path(os.environ["APPDATA"]) / "com.thermalright.lcd.controller/ai_quota.json"
QUOTA_FILE = Path(os.environ.get("THERMALRIGHT_QUOTA_FILE", DEFAULT_QUOTA_FILE))


def hidden_subprocess_kwargs():
    kwargs = {"creationflags": subprocess.CREATE_NO_WINDOW}
    startupinfo = subprocess.STARTUPINFO()
    startupinfo.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startupinfo.wShowWindow = subprocess.SW_HIDE
    kwargs["startupinfo"] = startupinfo
    return kwargs


def codex_executable():
    if executable := shutil.which("codex"):
        return executable
    powershell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    result = subprocess.run(
        [str(powershell), "-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command",
         'Get-AppxPackage -Name OpenAI.Codex | Select-Object -ExpandProperty InstallLocation'],
        stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=10,
        **hidden_subprocess_kwargs(),
    )
    for location in result.stdout.splitlines():
        candidate = Path(location) / "app/resources/codex.exe"
        if candidate.is_file():
            return str(candidate)
    raise ValueError("Codex executable not found")


class CodexSession:
    def __init__(self):
        self.process = None
        self.request_id = 0

    def close(self):
        process, self.process = self.process, None
        if process is not None:
            if process.poll() is None:
                process.kill()
            process.wait()
            try:
                process.stdin.close()
            except BrokenPipeError:
                pass
            finally:
                process.stdout.close()

    def read(self):
        requests = []
        if self.process is None or self.process.poll() is not None:
            self.close()
            self.process = subprocess.Popen(
                [codex_executable(), "app-server"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL, text=True, encoding="utf-8",
                **hidden_subprocess_kwargs(),
            )
            requests.extend([
                {"id": 0, "method": "initialize", "params": {
                    "clientInfo": {"name": "thermalright_lcd", "version": "0.1.0"}
                }},
                {"method": "initialized"},
            ])
        self.request_id += 1
        requests.append({"id": self.request_id, "method": "account/rateLimits/read"})
        with ThreadPoolExecutor(max_workers=1) as reader:
            try:
                self.process.stdin.write("".join(json.dumps(request) + "\n" for request in requests))
                self.process.stdin.flush()
                return reader.submit(read_limits, self.process.stdout, self.request_id).result(timeout=10)
            except Exception:
                self.process.kill()
                raise


codex = CodexSession()


def chatgpt():
    limits = codex.read()
    windows = {}
    for key in ("primary", "secondary"):
        window = limits.get(key)
        if window:
            duration = window["windowDurationMins"]
            period = {300: "short", 1440: "short", 10080: "weekly"}.get(duration)
            if duration in (40320, 41760, 43200, 44640):
                period = "monthly"
            if period:
                windows[period] = (
                    100 - window["usedPercent"], window.get("resetsAt")
                )
    return windows


def read_limits(stdout, request_id):
    for line in stdout:
        message = json.loads(line)
        if message.get("id") == request_id:
            if "result" not in message:
                raise ValueError("Codex did not return account limits")
            return message["result"]["rateLimits"]
    raise ValueError("Codex closed the connection")


_cached_antigravity_hub = None


def _query_antigravity_hub(port, csrf_token):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=4)
    try:
        connection.request(
            "POST",
            "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary",
            b"{}",
            {
                "Content-Type": "application/json",
                "Connect-Protocol-Version": "1",
                "X-Codeium-Csrf-Token": csrf_token,
            },
        )
        response = connection.getresponse()
        if response.status == 200:
            return parse_groups(json.loads(response.read(1024 * 1024))["response"]["groups"])
    finally:
        connection.close()
    return {}


def desktop_quotas():
    """Read the active desktop session's model groups over its loopback connection."""
    global _cached_antigravity_hub
    if _cached_antigravity_hub is not None:
        port, csrf_token = _cached_antigravity_hub
        try:
            windows = _query_antigravity_hub(port, csrf_token)
            if windows:
                return windows
        except (OSError, KeyError, TypeError, ValueError, http.client.HTTPException):
            pass
        _cached_antigravity_hub = None

    folder = Path.home() / ".gemini/antigravity/daemon"
    system = Path(os.environ["SystemRoot"]) / "System32"
    sockets = subprocess.run(
        [str(system / "netstat.exe"), "-ano", "-p", "tcp"],
        stdin=subprocess.DEVNULL, capture_output=True, timeout=3,
        **hidden_subprocess_kwargs(),
    )
    listeners = set()
    for line in sockets.stdout.decode("ascii", errors="ignore").splitlines():
        fields = line.split()
        if len(fields) == 5 and fields[2] == "0.0.0.0:0" and fields[4].isdigit():
            listeners.add((fields[1], int(fields[4])))
    # Older hub files survive application restarts. Match both the current PID and port.
    hubs = []
    for path in folder.glob("hub_*.json"):
        try:
            hubs.append((path.stat().st_mtime, path))
        except OSError:
            continue
    for _, path in sorted(hubs, reverse=True):
        try:
            hub = json.loads(path.read_text(encoding="utf-8-sig"))
            port = int(hub["httpPort"])
            if (f"127.0.0.1:{port}", int(hub["pid"])) not in listeners:
                continue
            csrf_token = hub["csrfToken"]
            windows = _query_antigravity_hub(port, csrf_token)
            if windows:
                _cached_antigravity_hub = (port, csrf_token)
                return windows
        except (OSError, KeyError, TypeError, ValueError, http.client.HTTPException):
            continue
    return {}


def antigravity():
    try:
        desktop = desktop_quotas()
        if desktop:
            return desktop
    except (OSError, subprocess.SubprocessError):
        pass
    return antigravity_cli()


def antigravity_cli():
    agy = shutil.which("agy") or str(Path(os.environ["LOCALAPPDATA"]) / "agy/bin/agy.exe")
    response = subprocess.run(
        [agy, "usage", "--json"], stdin=subprocess.DEVNULL, capture_output=True, text=True,
        encoding="utf-8", timeout=10, **hidden_subprocess_kwargs(),
    )
    if response.returncode:
        diagnostic = response.stdout + response.stderr
        if "not currently available in your location" in diagnostic:
            raise ValueError("Antigravity is unavailable in this account location")
        if "Bad Gateway" in diagnostic:
            raise ValueError("Antigravity returned Bad Gateway")
        raise ValueError("Antigravity CLI could not read account quota")
    return antigravity_windows(json.loads(response.stdout))


def antigravity_windows(response):
    return parse_groups(response["command"]["data"]["groups"])


def parse_groups(groups):
    periods = {"gemini-5h": "short", "gemini-weekly": "weekly", "gemini-monthly": "monthly",
               "3p-5h": "claude_gpt_short", "3p-weekly": "claude_gpt_weekly"}
    windows = {}
    for group in groups:
        for bucket in group.get("buckets", []):
            period = periods.get(bucket.get("bucketId", bucket.get("id")))
            fraction = bucket.get("remainingFraction", bucket.get("remaining_fraction"))
            if not period or not isinstance(fraction, (int, float)) or not 0 <= fraction <= 1:
                continue
            reset = bucket.get("resetTime", bucket.get("reset_time"))
            if reset:
                reset = int(datetime.fromisoformat(reset.replace("Z", "+00:00")).timestamp())
            windows[period] = (100 * fraction, reset or None)
    return windows


def fetch(provider):
    try:
        windows = provider()
        for value, reset in windows.values():
            if not 0 <= value <= 100 or (reset is not None and (type(reset) is not int or reset < 0)):
                raise ValueError("Provider returned invalid quota data")
        return windows, None if windows else "Provider returned no supported quota windows"
    except (OSError, ValueError, KeyError, TypeError, AttributeError, OverflowError,
            http.client.HTTPException, subprocess.SubprocessError) as error:
        return {}, str(error) if type(error) is ValueError and not isinstance(error, json.JSONDecodeError) else type(error).__name__


def claude():
    config = Path(os.environ["CLAUDE_CONFIG_DIR"]) / ".claude.json" if os.environ.get("CLAUDE_CONFIG_DIR") else Path.home() / ".claude.json"
    data = json.loads(config.read_text(encoding="utf-8-sig"))
    cache = data.get("cachedUsageUtilization") or {}
    if not 0 <= time.time() - cache.get("fetchedAtMs", 0) / 1000 <= 3600:
        raise ValueError("Claude Code usage cache is missing or stale")
    if cache.get("accountUuid") and cache["accountUuid"] != (data.get("oauthAccount") or {}).get("accountUuid"):
        raise ValueError("Claude account changed")
    windows = {}
    for key, period in (("five_hour", "short"), ("seven_day", "weekly")):
        bucket = cache["utilization"].get(key)
        if bucket and bucket.get("utilization") is not None:
            reset = bucket.get("resets_at")
            if reset:
                reset = int(datetime.fromisoformat(reset.replace("Z", "+00:00")).timestamp())
                if reset <= time.time():
                    continue
            windows[period] = (100 - bucket["utilization"], reset)
    return windows


def update_file(watch=False):
    providers = {"chatgpt": chatgpt, "antigravity": antigravity, "claude": claude}
    selected = os.environ.get("THERMALRIGHT_PROVIDERS", "").split(",")
    providers = {name: fn for name, fn in providers.items() if name in selected}
    if not providers:
        return False
    pending = {}
    with ThreadPoolExecutor(max_workers=len(providers)) as workers:
        while True:
            tick = time.monotonic()
            for name, fn in providers.items():
                if name not in pending:
                    pending[name] = workers.submit(fetch, fn)
            # Never overlap requests to a slow provider or delay the others.
            wait(pending.values(), timeout=max(0, tick + 1 - time.monotonic()) if watch else None)
            ready = {name: job.result() for name, job in pending.items() if job.done()}
            for name in ready:
                del pending[name]
            if ready:
                save_results(ready)
            if not watch:
                return any(windows for windows, _ in ready.values())
            time.sleep(max(0, tick + 1 - time.monotonic()))


def save_results(results):
    file = QUOTA_FILE
    file.parent.mkdir(parents=True, exist_ok=True)
    try:
        data = json.loads(file.read_text(encoding="utf-8-sig"))
    except (FileNotFoundError, UnicodeDecodeError, json.JSONDecodeError):
        data = {}
    if not isinstance(data, dict):
        data = {}
    metadata = data.get("_sync")
    if not isinstance(metadata, dict):
        metadata = {}
    now = int(time.time())
    for name, (windows, error) in results.items():
        status = metadata.get(name)
        if error is None:
            status = {"checked_at": now}
        elif not isinstance(status, dict):
            status = {"checked_at": 0}
        if error == "Claude account changed":
            status = {"checked_at": 0}
        status.update(last_attempt_at=now, error=error)
        metadata[name] = status
        for period, (percent, reset) in windows.items():
            value_key = "remaining_pct" if period == "short" else f"{period}_pct"
            timer_key = "reset_at_unix" if period == "short" else f"{period}_reset_at_unix"
            data[f"{name}_{value_key}"] = round(percent, 3)
            data[f"{name}_{timer_key}"] = reset or 0
            status[period] = True
            status[f"{period}_timer"] = bool(reset)
        print(f"{name}: {error or windows}", flush=True)
    data["_sync"] = metadata
    descriptor, temporary = tempfile.mkstemp(dir=file.parent, prefix="ai_quota-", suffix=".tmp")
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as output:
            json.dump(data, output, ensure_ascii=False, indent=2)
            output.write("\n")
        # A concurrent LCD read may briefly hold the file open on Windows.
        for attempt in range(5):
            try:
                os.replace(temporary, file)
                break
            except PermissionError:
                if attempt == 4:
                    raise
                time.sleep(0.1)
    finally:
        Path(temporary).unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--watch", action="store_true")
    try:
        raise SystemExit(0 if update_file(parser.parse_args().watch) else 1)
    finally:
        codex.close()

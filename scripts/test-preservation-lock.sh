#!/usr/bin/env bash
# Exercise the same shared/exclusive lock used by real wiki requests and backup capture.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PHP="$ROOT/resources/php"
if [[ ! -x "$PHP" ]]; then
  PHP="$(command -v php)"
fi

python3 - "$PHP" "$ROOT/src/router.php" <<'PY'
import fcntl
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

php, router = sys.argv[1:]
with tempfile.TemporaryDirectory(prefix="archivewiki-preservation-lock-") as directory:
    root = Path(directory)
    wiki = root / "wiki"
    wiki.mkdir()
    lock = root / "preservation.lock"
    lock.touch(mode=0o600)
    (wiki / 'probe.php').write_text('<?php echo "request-ok";')
    (wiki / 'hold.php').write_text("""<?php
file_put_contents(__DIR__ . '/entered', 'yes');
for ($i = 0; $i < 150 && !file_exists(__DIR__ . '/release'); $i++) {
    usleep(100000);
    clearstatcache();
}
echo 'request-complete';
""")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    token = "backup-lock-test"
    env = os.environ.copy()
    env.pop("PHP_CLI_SERVER_WORKERS", None)
    env.update(ARCHIVEWIKI_TOKEN=token, ARCHIVEWIKI_BACKUP_LOCK=str(lock))

    def request(path, authorized=True):
        headers = {"Cookie": f"aw_session={token}"} if authorized else {}
        try:
            with urlopen(Request(base + path, headers=headers), timeout=20) as response:
                return response.status, response.read().decode()
        except HTTPError as error:
            return error.code, error.read().decode()

    with open(root / "server.log", "wb") as log:
        server = subprocess.Popen([php, "-n", "-S", f"127.0.0.1:{port}", "-t", str(wiki), router],
                                  env=env, stdout=log, stderr=log)
        try:
            for _ in range(100):
                try:
                    assert request("/probe.php", False)[0] == 403
                    break
                except (URLError, ConnectionError):
                    time.sleep(0.05)
            else:
                raise AssertionError("fixture server did not start")
            with open(lock, "r+b") as backup, ThreadPoolExecutor(max_workers=1) as workers:
                # The stock PHP script executed after the router returns false
                # must retain its shared lock for its entire request, not just the router.
                active = workers.submit(request, "/hold.php")
                try:
                    for _ in range(100):
                        if (wiki / "entered").exists():
                            break
                        time.sleep(0.05)
                    else:
                        raise AssertionError("fixture request never entered PHP")
                    try:
                        fcntl.flock(backup, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    except BlockingIOError:
                        pass
                    else:
                        fcntl.flock(backup, fcntl.LOCK_UN)
                        raise AssertionError("backup took exclusive lock while PHP request was running")
                finally:
                    (wiki / "release").touch()
                assert active.result(timeout=20) == (200, "request-complete")
                # While a backup is staging, the unauthorized path is denied
                # before locking, and the next authorized request waits.
                fcntl.flock(backup, fcntl.LOCK_EX)
                pending = None
                try:
                    assert request("/probe.php", False)[0] == 403
                    pending = workers.submit(request, "/probe.php")
                    time.sleep(0.25)
                    assert not pending.done(), "request ran while backup held the exclusive lock"
                finally:
                    fcntl.flock(backup, fcntl.LOCK_UN)
                assert pending is not None and pending.result(timeout=20) == (200, "request-ok")
        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
print("ArchiveWiki preservation lock checks passed.")
PY

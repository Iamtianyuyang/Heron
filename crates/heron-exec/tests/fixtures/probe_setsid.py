import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    child = '''import os,sys,time
from pathlib import Path
p=Path(sys.argv[1]); os.setsid(); (p/'ready').write_text(str(os.getpid()))
while not (p/'go').exists(): time.sleep(0.01)
(p/'escaped').write_text('alive')
time.sleep(10)
'''
    parent = '''import subprocess,sys,time
from pathlib import Path
p=Path(sys.argv[1]); subprocess.Popen([sys.executable,'-c',sys.argv[2],str(p)])
while not (p/'ready').exists(): time.sleep(0.01)
time.sleep(30)
'''
    leader = subprocess.Popen([sys.executable, '-c', parent, str(root), child], process_group=0)
    deadline = time.monotonic() + 5
    while not (root/'ready').exists() and time.monotonic() < deadline: time.sleep(.01)
    if not (root/'ready').exists():
        leader.kill(); leader.wait(); raise RuntimeError('no handshake')
    escaped_pid = int((root/'ready').read_text())
    try:
        os.killpg(leader.pid, signal.SIGKILL)
        leader.wait()
        (root/'go').touch()
        deadline = time.monotonic() + 5
        while not (root/'escaped').exists() and time.monotonic() < deadline: time.sleep(.01)
        assert (root/'escaped').exists(), 'setsid child did not survive group kill'
        print('confirmed: setsid descendant survives killpg and writes after leader exits')
    finally:
        try: os.kill(escaped_pid, signal.SIGKILL)
        except ProcessLookupError: pass

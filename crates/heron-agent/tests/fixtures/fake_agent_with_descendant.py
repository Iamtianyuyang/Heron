import pathlib
import subprocess
import sys
import time

pid_file = pathlib.Path(sys.argv[1])
child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
pid_file.write_text(str(child.pid), encoding="utf-8")
time.sleep(60)

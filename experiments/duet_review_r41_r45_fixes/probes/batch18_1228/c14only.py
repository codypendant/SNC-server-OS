# Runs only c14 of tests/test_server_cli.py against BUILD (argv[1]); argv[2] = tests dir.
import sys, tempfile, shutil, traceback
sys.path.insert(0, sys.argv[2])
sys.argv = [sys.argv[0], sys.argv[1]]
import test_server_cli as t
work = tempfile.mkdtemp(prefix="duet820-c14-", dir="/tmp/duet820")
auth = t.witness_state.Authority(t.BUILD, work)
rc = 0
try:
    t.c14(work, auth.args)
    print("C14 PASS")
except BaseException as e:
    traceback.print_exc(); print("C14 FAIL", repr(e)[:300]); rc = 1
finally:
    auth.stop(); shutil.rmtree(work, ignore_errors=True)
sys.exit(rc)

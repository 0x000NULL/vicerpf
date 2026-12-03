# Runs one Python hook for vicerpf (core/src/plugin.rs). argv: hook file, then info, convert or back.
# convert and back read the entry or file on stdin, write the result on stdout; what the hook prints is
# sent to stderr so it cannot end up in the result. A failure is one line on stderr and exit status 1.
import sys
# The plugins folder is the cwd and first on sys.path: keep it from shadowing what the runner imports.
_cwd = sys.path.pop(0) if sys.path and sys.path[0] == "" else None
import os, json, importlib.util
if _cwd is not None:
    sys.path.insert(0, _cwd)

# The result goes out on a copy of fd 1; fd 1 itself (os.write, child processes) is pointed at stderr.
out = os.fdopen(os.dup(1), "wb")
os.dup2(2, 1)
sys.stdout = sys.stderr
try:
    path, mode = sys.argv[1], sys.argv[2]
    spec = importlib.util.spec_from_file_location("vicerpf_hook", path)
    hook = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(hook)
    if mode == "info":
        magic = getattr(hook, "MAGIC", b"")
        magic = magic.hex() if isinstance(magic, (bytes, bytearray)) else str(magic).encode().hex()
        match, ext = getattr(hook, "MATCH", ""), getattr(hook, "EXT", "")
        # a hook needs convert and something to match on; any other .py is a helper
        res = json.dumps({"hook": callable(getattr(hook, "convert", None)) and bool(match or magic), "back": callable(getattr(hook, "back", None)),
                          "match": match, "ext": ext, "magic": magic}).encode()
    else:
        name, data = os.environ.get("VICERPF_ENTRY", ""), sys.stdin.buffer.read()
        if mode == "convert":
            res = hook.convert(name, data)
        else:
            with open(os.environ["VICERPF_ORIGINAL"], "rb") as f:
                res = hook.back(name, f.read(), data)
        if not isinstance(res, (bytes, bytearray)):
            raise TypeError(mode + " must return bytes, not " + type(res).__name__)
    out.write(res)
    out.flush()
except BaseException as e:
    print(type(e).__name__ + ": " + str(e), file=sys.stderr)
    sys.exit(1)

"""Execute ordinary Python source in one namespace for a guide and package."""

import contextlib
import importlib
import json
import os
import pathlib
import platform
import sys
import time
import warnings

from python_environment import verify_module

staging = pathlib.Path(sys.argv[1])
request = json.loads((staging / "request.json").read_text(encoding="utf-8"))
if "working_directory" in request:
    os.chdir(request["working_directory"])
root = pathlib.Path(request["root"]).resolve(strict=True)
if "targets" in request:
    # The runner can generate extraction targets before it starts this helper.
    modules = []
    import_roots = []
    for declared in request["targets"]:
        target = pathlib.Path(declared).resolve(strict=True)
        if not target.is_relative_to(root):
            raise ValueError(f"Python target is outside the release package: {target}")
        if target.is_dir():
            names = [target.name]
            parent = target.parent
        else:
            parent = target.parent
            names = [] if target.stem == "__init__" else [target.stem]
            while parent != root and any(
                (parent / init).is_file() for init in ("__init__.py", "__init__.pyi")
            ):
                names.insert(0, parent.name)
                parent = parent.parent
            if not names:
                names = [target.parent.name]
                parent = target.parent.parent
        modules.append(".".join(names))
        if str(parent) not in import_roots:
            import_roots.append(str(parent))
    if str(root) not in import_roots:
        import_roots.append(str(root))
else:
    import_roots = request["import_roots"]
    modules = request["modules"]
sys.path[:0] = import_roots


def verify_checkout():
    for name in modules:
        verify_module(importlib.import_module(name), root)


verify_checkout()
namespace = {"__name__": "__main__"}
results = []
(staging / "ready").touch()
for index, code in enumerate(request["blocks"]):
    while not (staging / f"run-{index}").exists():
        time.sleep(0.01)
    output = staging / f"text-{index}"
    with output.open("w", encoding="utf-8") as stream:
        with contextlib.redirect_stdout(stream), contextlib.redirect_stderr(stream):
            compiled_name = f"<guide block {index + 1}>"
            if request["warnings"][index]:
                exec(compile(code, compiled_name, "exec"), namespace)
            else:
                # Preserve warning filters that promote warnings to exceptions.
                with warnings.catch_warnings():
                    warnings.showwarning = lambda *args, **kwargs: None
                    exec(compile(code, compiled_name, "exec"), namespace)
    results.append([{"type": "text-file", "file": output.name}])
    (staging / f"done-{index}").touch()

verify_checkout()
(staging / "results.json").write_text(
    json.dumps({"version": platform.python_version(), "blocks": results}),
    encoding="utf-8",
)

import time
from vyron import Workspace

def bench(path: str) -> float:
    """Time a global search."""
    ws = Workspace.open(path)
    start = time.perf_counter()
@@    hits = ws.search(r"fn \w+_test")
@@    print(f"{len(hits)} matches")
    return time.perf_counter() - start

print(bench("~/code/huge-repo"))

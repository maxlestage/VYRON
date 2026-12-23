import re
import time
from pathlib import Path

def bench(folder: str, wanted: str) -> float:
    """Time a search that reads every file again."""
    start = time.perf_counter()
    files = [f for f in Path(folder).rglob("*.rs")]
@@    hits = sum(len(re.findall(wanted, f.read_text())) for f in files)
@@    print(f"{hits} matches in {len(files)} files")
    return time.perf_counter() - start

print(bench("crates", r"fn \w+_test"))

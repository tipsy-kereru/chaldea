"""Allow invoking the runtime via `python3 -m chaldea_runtime`."""

import sys

from .cli import main

if __name__ == "__main__":
    sys.exit(main())

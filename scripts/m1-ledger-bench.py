#!/usr/bin/env python3
"""M1-A isolated series-date-ledger measurement dispatcher.

This entry point never reads the operational ledger and never starts the core
server.  Subcommands require an explicitly created /tmp/m1-measure.* root.
"""

import sys
from pathlib import Path

SUPPORT = Path(__file__).with_suffix("")
sys.path.insert(0, str(SUPPORT))

from m1bench import main

if __name__ == "__main__":
    main()

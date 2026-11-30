"""Pinned versions for the shared VPS agent harness.

The harness is written against basemind 0.33.0 and Orca 1.4.263.  Both are
minimums: the repository policy is to run the latest basemind npm release (a
stale binary silently loses features), so newer stable releases are accepted.
"""

__version__ = "0.1.0"

BASEMIND_MIN = (0, 33, 0)
ORCA_MIN = (1, 4, 263)

BASEMIND_MIN_STR = "0.33.0"
ORCA_MIN_STR = "1.4.263"

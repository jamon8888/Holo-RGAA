"""Pinned versions for the shared VPS agent harness.

The harness is written against basemind 0.34.0 and Orca 1.4.263.  Both are
minimums: the repository policy is to run the latest basemind npm release (a
stale binary silently loses features), so newer stable releases are accepted.
"""

__version__ = "0.2.0"

BASEMIND_MIN = (0, 34, 0)
ORCA_MIN = (1, 4, 263)

BASEMIND_MIN_STR = "0.34.0"
ORCA_MIN_STR = "1.4.263"

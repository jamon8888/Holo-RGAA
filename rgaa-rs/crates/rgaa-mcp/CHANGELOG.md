# Changelog

## 0.2.0 - 2026-12-06

### Breaking changes

- `IgtStatus` adds `NotExecutable` and is now `#[non_exhaustive]`. Downstream Rust matches must handle future variants with a wildcard arm. The JSON response remains additive.

### Added

- `IgtResultDto::try_from_result` and `IgtResultsDto::try_from_results` reject unknown IGT statuses; the existing infallible conversions retain their legacy fallback.
- Keyboard IGT can report `not_executable` when Obscura cannot move focus with Tab, instead of reporting that no interactive elements exist. See [#623](https://github.com/jamon8888/Holo-RGAA/issues/623) and its focus-moving harness follow-up [#29](https://github.com/jamon8888/Holo-RGAA/issues/29).

# Browser workflows

The native photo workspace lives in [kehpt-native](../kehpt-native). The classic review tools run locally in a browser. Both the Rust engine and Python reference use the same [templates](../kehpt/ui/templates), [theme](../kehpt/ui/theme.css) and [favicon](../kehpt/ui/favicon.svg).

| Area | View | Rust host |
| --- | --- | --- |
| Review and editing | [Contact sheet](../kehpt/ui/templates/review.html) · [Editor](../kehpt/ui/templates/edit.html) | [Review server](../crates/desktop/kehpt/src/web.rs) |
| Library | [Browse](../kehpt/ui/templates/library.html) · [Duplicates](../kehpt/ui/templates/duplicates.html) · [People](../kehpt/ui/templates/people.html) | [Library server](../crates/desktop/kehpt/src/browse.rs) |
| Client delivery | [Offline proof gallery](../kehpt/ui/templates/proof.html) | [Export](../crates/desktop/kehpt/src/edit.rs) |

Rebuild the Rust engine after changing embedded files. No JavaScript bundler is required. The [browser suite](browser/smoke.cjs) uses generated photos and video, a temporary catalog and a local Chromium process. It rejects requests outside the loopback host.

Follow the [local check instructions](../CONTRIBUTING.md#local-checks) or see the [CI workflow](../.github/workflows/tests.yml) for the release build.

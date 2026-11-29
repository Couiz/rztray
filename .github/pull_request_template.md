## What and why

<!-- What this changes and why. Link the issue if there is one. -->

## Tested

<!-- On which device (name, product id, firmware), with the demo, or with tests only. -->

## Checklist

- [ ] Local checks pass: `wsl -- bash tools/ci.sh` (see CONTRIBUTING.md, "Building and testing")
- [ ] Behaviour changes come with tests
- [ ] No generated file edited by hand (`crates/rzproto/src/catalog/gen/*.rs`, `crates/rztray/src/kbdpics/gen.rs`)
- [ ] Strings changed in both English and Polish (or the PR says which Polish text is missing)
- [ ] A line under `## [Unreleased]` in CHANGELOG.md if users will notice the change

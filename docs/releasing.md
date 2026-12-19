# Versioning and releases

## Automatic version pull request

Pushes to `main` run Release Please. It reads Conventional Commit messages and
opens or updates one release pull request:

- `fix:` proposes a patch bump.
- `feat:` proposes a minor bump.
- A breaking change proposes the next breaking-version bump.

Release Please keeps the monorepo version, `nestjx`, `@nestjx/native`, all seven
platform dependencies, and the workspace crates on the same version. The release
workflow synchronizes and verifies `bun.lock` and `Cargo.lock`.
Commits such as `chore:` do not request a release.

Review and merge the release pull request to record the new versions and tag.
The repository must allow GitHub Actions to create pull requests
(**Settings → Actions → General → Workflow permissions**).

The one-time stable `v0.5.0` preparation uses `release-as` to select that exact
version while leaving the manifest's published prerelease history intact. Remove
the `release-as` override after the stable release so later pull requests use
normal SemVer bumps.

## Build, verify and publish

After merging a version pull request, run **Release npm packages** from the
Actions tab with `publish=false` first. The workflow builds and verifies all
platform tarballs. After reviewing the verified artifact, run it with
`publish=true`; the `npm-release` environment gates publication through npm
Trusted Publishing. Prereleases use the `rc` dist-tag; stable versions use
`latest`.

Do not republish a version already accepted by npm. Check its registry state
with `npm view <package>@<version> version`.

# Versioning and releases

## Automatic version pull request

Pushes to `main` run Release Please. It reads Conventional Commit messages and
opens or updates one release pull request:

- `fix:` proposes a patch bump.
- `feat:` proposes a minor bump.
- A breaking change proposes the next breaking-version bump.

NestJX is currently in the `rc` prerelease channel. Release Please advances the
`rc` number and keeps the monorepo version, `nestjx`, `@nestjx/native`, and all
seven platform dependencies on the same version. It also updates `bun.lock` and
the changelog.
Commits such as `chore:` do not request a release.

Review and merge the release pull request to record the new versions and tag.
The repository must allow GitHub Actions to create pull requests
(**Settings → Actions → General → Workflow permissions**).

When the RC is ready to become stable, change the Release Please configuration
from prerelease mode to the default versioning strategy. Subsequent release
pull requests then propose stable SemVer versions.

## Build, verify and publish

After merging a version pull request, run **Release npm packages** from the
Actions tab with `publish=false` first. The workflow builds and verifies all
platform tarballs. After reviewing the verified artifact, run it with
`publish=true`; the `npm-release` environment gates publication through npm
Trusted Publishing. Prereleases use the `rc` dist-tag; stable versions use
`latest`.

Do not republish a version already accepted by npm. Check its registry state
with `npm view <package>@<version> version`.

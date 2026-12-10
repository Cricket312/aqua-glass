#!/usr/bin/env bash
# Prepare (and, only when asked, publish) an official Aqua Glass release.
#
#   scripts/release.sh prepare <X.Y.Z|major|minor|patch> [--title "Short name"]
#       Sets the version in Cargo.toml, turns "## Unreleased" in CHANGELOG.md into
#       "## X.Y.Z — <date>", refreshes Cargo.lock, runs the tests, commits
#       "Release vX.Y.Z" and creates the annotated tag vX.Y.Z — locally only.
#   scripts/release.sh push vX.Y.Z
#       Pushes the branch and the tag. The tag starts .github/workflows/release.yml,
#       which builds, signs and publishes the GitHub Release. Run this ONLY when the
#       owner has explicitly asked for this release.
#   scripts/release.sh status vX.Y.Z
#       Shows the release workflow run and the published assets.
#
# Nothing here runs on its own: commits and branch pushes never create a release.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO=Cricket312/aqua-glass
BRANCH_REMOTE=${RELEASE_BRANCH:-main}
die() { echo "release: $*" >&2; exit 1; }

cmd=${1:-}; shift || true
case "$cmd" in
prepare)
  want=${1:?"usage: release.sh prepare <X.Y.Z|major|minor|patch> [--title T]"}; shift
  title=""
  [ "${1:-}" = "--title" ] && { title=${2:?title}; shift 2; }
  [ -z "$(git status --porcelain)" ] || die "the working tree has uncommitted changes"
  cur=$(scripts/version.sh)
  IFS=. read -r ma mi pa <<<"$cur"
  case "$want" in
    major) new="$((ma+1)).0.0" ;;
    minor) new="$ma.$((mi+1)).0" ;;
    patch) new="$ma.$mi.$((pa+1))" ;;
    *) new=$want ;;
  esac
  [[ $new =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "not a stable semantic version: $new"
  [ "$(printf '%s\n%s\n' "$cur" "$new" | sort -V | tail -1)" = "$new" ] && [ "$cur" != "$new" ] \
    || die "$new is not newer than $cur"
  git rev-parse -q --verify "refs/tags/v$new" >/dev/null && die "tag v$new already exists"
  grep -q '^## Unreleased' CHANGELOG.md || die 'CHANGELOG.md has no "## Unreleased" section to release'
  [ -n "$(awk '/^## Unreleased/{f=1;next} /^## /{f=0} f && NF' CHANGELOG.md)" ] \
    || die '"## Unreleased" in CHANGELOG.md is empty — describe the changes first'
  echo "release: $cur → $new"
  # The one authoritative version: [workspace.package] in the root Cargo.toml.
  awk -v v="$new" '
    /^\[/ { sec = $0 }
    sec == "[workspace.package]" && /^version *=/ && !done { print "version = \"" v "\""; done = 1; next }
    { print }' Cargo.toml > Cargo.toml.new && mv Cargo.toml.new Cargo.toml
  [ "$(scripts/version.sh)" = "$new" ] || die "could not update Cargo.toml"
  heading="## $new — $(date -u +%Y-%m-%d)"
  [ -n "$title" ] && heading="$heading ($title)"
  awk -v h="$heading" '/^## Unreleased/ && !d { print h; d = 1; next } { print }' CHANGELOG.md > CHANGELOG.md.new
  mv CHANGELOG.md.new CHANGELOG.md
  cargo update -w --offline >/dev/null 2>&1 || cargo update -w >/dev/null
  CARGO_INCREMENTAL=0 cargo test --workspace --locked
  git add Cargo.toml Cargo.lock CHANGELOG.md
  git commit -q -m "Release v$new"
  scripts/changelog-section.sh "$new" | git tag -a --cleanup=verbatim "v$new" -F -
  echo "release: committed and tagged v$new locally. Nothing has been pushed."
  echo "release: publish (only with the owner's go-ahead) with: scripts/release.sh push v$new"
  ;;
push)
  tag=${1:?"usage: release.sh push vX.Y.Z"}
  [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "not a release tag: $tag"
  [ "${tag#v}" = "$(git show "$tag:Cargo.toml" | awk '/^\[workspace.package\]/{f=1} f&&/^version/{gsub(/[" ]/,"");split($0,a,"=");print a[2];exit}')" ] \
    || die "$tag does not match the version in its Cargo.toml"
  sha=$(git rev-list -n1 "$tag")
  git push origin "HEAD:$BRANCH_REMOTE"
  if ! git push origin "refs/tags/$tag"; then
    # Some environments refuse tag pushes over git; create the same tag through the API.
    echo "release: git refused the tag push; creating $tag via the GitHub API"
    obj=$(gh api "repos/$REPO/git/tags" -f tag="$tag" -f message="$(git tag -l --format='%(contents)' "$tag")" \
          -f object="$sha" -f type=commit --jq .sha)
    gh api "repos/$REPO/git/refs" -f ref="refs/tags/$tag" -f sha="$obj" >/dev/null
  fi
  echo "release: pushed $tag ($sha). Follow it with: scripts/release.sh status $tag"
  ;;
status)
  tag=${1:?"usage: release.sh status vX.Y.Z"}
  gh api "repos/$REPO/actions/workflows/release.yml/runs?per_page=5" \
     --jq '.workflow_runs[] | "\(.head_branch)\t\(.status)\t\(.conclusion // "-")\t\(.html_url)"'
  gh api "repos/$REPO/releases/tags/$tag" \
     --jq '"\(.tag_name) draft=\(.draft) prerelease=\(.prerelease) \(.html_url)", (.assets[] | "  \(.name)\t\(.size)")' \
     2>/dev/null || echo "release: no release for $tag yet"
  ;;
*) sed -n '2,15p' "$0"; exit 1 ;;
esac

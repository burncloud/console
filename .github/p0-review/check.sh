set -euo pipefail
review="$GITHUB_WORKSPACE/.github/p0-review"
report="$GITHUB_WORKSPACE/report"
builder="$RUNNER_TEMP/builder/debug/burncloud-console-build"
result=0
prepare() {
  local ref="$1"
  git -C "$RUNNER_TEMP/site" checkout --detach "$ref"
  touch "$RUNNER_TEMP/site/web/dioxus/src/main.rs"
}
build() {
  local name="$1" stage="$2" site="$3"
  echo "::group::$name $stage Web"
  if ! (cd "$site"; "$builder" --web .) >"$report/$name-build.log" 2>&1; then
    tail -c 5000 "$report/$name-build.log"
    result=1
    echo "::endgroup::"
    return 1
  fi
  mv "$site/web/dioxus/dist" "$RUNNER_TEMP/view-$name"
  echo "::endgroup::"
}
capture() {
  local name="$1" stage="$2"
  shift 2
  if [ "$stage" != before ]; then
    node "$review/seo.cjs" "$RUNNER_TEMP/view-base" "$RUNNER_TEMP/view-$name" | tee "$report/$name-seo.log" || result=1
  fi
  node "$review/screens.mjs" "$RUNNER_TEMP/view-$name" "$stage" "$@" || result=1
}
checks() {
  local name="$1" site="$2"
  echo "::group::Test $name"
  if ! (cd "$site/web/dioxus" && cargo fmt --all --check && cargo clippy --locked --all-targets --all-features -- -D warnings -D clippy::pedantic && cargo clippy --locked --target wasm32-unknown-unknown -- -D warnings -D clippy::pedantic) >"$report/$name-lint.log" 2>&1; then
    tail -c 3500 "$report/$name-lint.log"; result=1
  fi
  if ! (cd "$site/web/dioxus" && cargo test --locked && cargo test --locked --features preview && node --test preferences.test.cjs) >"$report/$name-test.log" 2>&1; then
    tail -c 3500 "$report/$name-test.log"; result=1
  fi
  echo "Tests for $name"
  grep -E '^test result:|^# (pass|fail)' "$report/$name-test.log" || true
  echo "::endgroup::"
}
build base before "$RUNNER_TEMP/site"
capture base before home node models pricing
prepare 8a4485c1f0fef801f0f71869d7f9274103b8a75f
if build home after "$RUNNER_TEMP/site"; then capture home after home; fi
checks home "$RUNNER_TEMP/site"
prepare e1c214b83821ab3fc638809312b5fac6100582f3
if build node after "$RUNNER_TEMP/site"; then capture node after node; fi
checks node "$RUNNER_TEMP/site"
prepare 1936c522417d52293d52d2f4ecd211888392a5df
if build models after "$RUNNER_TEMP/site"; then capture models after models; fi
checks models "$RUNNER_TEMP/site"
prepare 170f9b56c408f22439b1809ec5e745a8b7a227be
if build pricing after "$RUNNER_TEMP/site"; then capture pricing after pricing; fi
checks pricing "$RUNNER_TEMP/site"
touch "$RUNNER_TEMP/all/web/dioxus/src/main.rs"
if build combined integrated "$RUNNER_TEMP/all"; then
  capture combined integrated home node models pricing
fi
checks combined "$RUNNER_TEMP/all"
(cd "$RUNNER_TEMP/all"; "$builder" --preview .) || result=1
exit "$result"

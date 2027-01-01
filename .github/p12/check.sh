set -euo pipefail
review="$GITHUB_WORKSPACE/.github/p12"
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
  if ! (cd "$site"; "$builder" --web .) >"$report/$GROUP-$name-build.log" 2>&1; then
    tail -c 5000 "$report/$GROUP-$name-build.log"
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
    node "$review/seo.cjs" "$RUNNER_TEMP/view-base" "$RUNNER_TEMP/view-$name" | tee "$report/$GROUP-$name-seo.log" || result=1
  fi
  node "$review/runner.mjs" "$RUNNER_TEMP/view-$name" "$stage" "$@" || result=1
}
checks() {
  local name="$1" site="$2"
  echo "::group::Test $name"
  if ! (cd "$site/web/dioxus" && cargo fmt --all --check && cargo clippy --locked --all-targets --all-features -- -D warnings -D clippy::pedantic && cargo clippy --locked --target wasm32-unknown-unknown -- -D warnings -D clippy::pedantic) >"$report/$GROUP-$name-lint.log" 2>&1; then
    tail -c 3500 "$report/$GROUP-$name-lint.log"; result=1
  fi
  if ! (cd "$site/web/dioxus" && cargo test --locked && cargo test --locked --features preview && node --test preferences.test.cjs) >"$report/$GROUP-$name-test.log" 2>&1; then
    tail -c 3500 "$report/$GROUP-$name-test.log"; result=1
  fi
  echo "Tests for $name"
  grep -E '^test result:|^# (pass|fail)' "$report/$GROUP-$name-test.log" || true
  echo "::endgroup::"
}
mkdir -p "$report"
cd "$GITHUB_WORKSPACE"
build base before "$RUNNER_TEMP/site"
if [ "$GROUP" = integrated ]; then
  site="$RUNNER_TEMP/site"
  for head in 84cd50bc83010cfd7db518e5aa125f935028e161 bcda3da7709937d865f334427388ef3d5a164ff6 84bd8afb7a30616fd6896a8875876dddbc7ff5b9 fd2684e8e6705da5e1d4dcfcdf2b1f84aef165db 9d8bd1383e45dd4b486bd13a7b4c6dcb2f502934 840fea007f81da113560126a7b2b96972b74f928 6699f84adb34116829c5e0494709b7caac500973 ae2474095450c51c041869dfda096f2908e061c7; do
    git diff --binary e1630bd873684ebff96e2acde12f6c744330ecef "$head" | git -C "$site" apply --3way
  done
  git -C "$site" diff --cached --check
  touch "$site/web/dioxus/src/main.rs"
  build all integrated "$site"
  node "$review/runner.mjs" "$RUNNER_TEMP/view-all" flows > "$report/flows.log" 2>&1 &
  flows=$!
  capture all integrated overview keys play usage nodes docs chat auth models errors login register profile contact terms privacy missing
  checks all "$site"
  (cd "$site"; "$builder" --preview .) || result=1
  wait "$flows" || result=1
  grep -E '^FAIL|^Assertions' "$report/flows.log" || true
else
  case "$GROUP" in
    console)
      capture base before overview keys play
      prepare 84cd50bc83010cfd7db518e5aa125f935028e161
      if build 05 after "$RUNNER_TEMP/site"; then capture 05 after overview; fi
      checks 05 "$RUNNER_TEMP/site"
      prepare bcda3da7709937d865f334427388ef3d5a164ff6
      if build 06 after "$RUNNER_TEMP/site"; then capture 06 after keys; fi
      checks 06 "$RUNNER_TEMP/site"
      prepare 84bd8afb7a30616fd6896a8875876dddbc7ff5b9
      if build 07 after "$RUNNER_TEMP/site"; then capture 07 after play; fi
      checks 07 "$RUNNER_TEMP/site"
      ;;
    usage)
      capture base before usage nodes docs chat auth models errors
      prepare fd2684e8e6705da5e1d4dcfcdf2b1f84aef165db
      if build 08 after "$RUNNER_TEMP/site"; then capture 08 after usage; fi
      checks 08 "$RUNNER_TEMP/site"
      prepare 9d8bd1383e45dd4b486bd13a7b4c6dcb2f502934
      if build 09 after "$RUNNER_TEMP/site"; then capture 09 after nodes; fi
      checks 09 "$RUNNER_TEMP/site"
      prepare 840fea007f81da113560126a7b2b96972b74f928
      if build 10 after "$RUNNER_TEMP/site"; then capture 10 after docs chat auth models errors; fi
      checks 10 "$RUNNER_TEMP/site"
      ;;
    account)
      capture base before login register profile contact terms privacy missing
      prepare 6699f84adb34116829c5e0494709b7caac500973
      if build 11 after "$RUNNER_TEMP/site"; then capture 11 after login register profile; fi
      checks 11 "$RUNNER_TEMP/site"
      prepare ae2474095450c51c041869dfda096f2908e061c7
      if build 12 after "$RUNNER_TEMP/site"; then capture 12 after contact terms privacy missing; fi
      checks 12 "$RUNNER_TEMP/site"
      ;;
    *) exit 2 ;;
  esac
fi
exit "$result"

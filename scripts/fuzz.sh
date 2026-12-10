#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

duration="${TAMIZ_FUZZ_SECONDS:-1800}"
if [[ ! "$duration" =~ ^[1-9][0-9]*$ ]]; then
  echo "TAMIZ_FUZZ_SECONDS must be a positive integer" >&2
  exit 2
fi

if (($#)); then
  targets=("$@")
else
  targets=(pdf docx pptx sheet epub html data text)
fi

for target in "${targets[@]}"; do
  case "$target" in
    pdf|docx|pptx|sheet|epub|html|data|text) ;;
    *) echo "unknown fuzz target: $target" >&2; exit 2 ;;
  esac
done

mkdir -p target/fuzz/runs
run=$(mktemp -d target/fuzz/runs/run.XXXXXXXX)
report="$run/results.tsv"
revision=$(git rev-parse HEAD)
dirty=false
if [[ -n $(git status --porcelain --untracked-files=normal) ]]; then dirty=true; fi
printf 'revision\tdirty\ttarget\tstarted_utc\tbudget_s\telapsed_s\tstate\texit\n' > "$report"
echo "campaign report: $report" >&2

for target in "${targets[@]}"; do

  corpus="target/fuzz/corpus/$target"
  if [[ ! -d "$corpus" ]]; then
    mkdir -p "$corpus"
    cp -R tests/fixtures/. "$corpus/"
  fi
  # This deliberate 3,000-page memory stress seed already has a CLI limit test;
  # direct parser fuzzing bypasses the CLI heap guard and exceeds 10 s under ASan.
  rm -f "$corpus/pdf_memory_pressure.pdf"

  echo "[$target] corpus=$corpus duration=${duration}s"
  started=$(date -u +%FT%TZ)
  start=$SECONDS
  prefix="$revision\t$dirty\t$target\t$started\t$duration"
  printf '%b\t0\tstarted\t-\n' "$prefix" >> "$report"
  rc=0
  ASAN_OPTIONS="${ASAN_OPTIONS:+$ASAN_OPTIONS:}detect_leaks=0" \
    cargo +nightly fuzz run "$target" "$corpus" -- \
    "-dict=tests/fixtures/fuzz/$target.dict" \
    -timeout=10 -rss_limit_mb=2048 -max_len=2097152 \
    "-max_total_time=$duration" 2>&1 | tee -a "$run/$target.log" || rc=$?
  state=finished
  if ((rc)); then state=failed; fi
  printf '%b\t%d\t%s\t%d\n' "$prefix" "$((SECONDS-start))" "$state" "$rc" >> "$report"
  if ((rc)); then exit "$rc"; fi
done

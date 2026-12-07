#!/usr/bin/env bash
# PreToolUse hook for Bash. Exit 2 blocks the command; stderr goes back to Claude.
#  - blocks writing files with `cat > file <<EOF` heredocs (use the Write tool)
#  - on `git commit`: blocks staged build output, and requires `cargo test --no-run`
#    to pass when the repo has a Cargo workspace (repo root or client/)
input=$(cat)
cmd=$(jq -r '.tool_input.command // ""' <<<"$input")
dir=$(jq -r '.cwd // empty' <<<"$input")

# cat used to write a file from a heredoc, either order: `cat > f <<EOF` or `cat <<EOF > f`.
# `$(cat <<'EOF' ... )` for commit messages is fine: it writes to no file.
if grep -qE 'cat[[:space:]]*>>?[[:space:]]*[^[:space:]&|;]+[^|;&]*<<|cat[[:space:]]*<<-?[[:space:]]*[^[:space:]]+[[:space:]]*>>?[[:space:]]*[^&[:space:]]' <<<"$cmd"; then
  echo 'Use the Write tool instead of cat heredocs to write files' >&2
  exit 2
fi

grep -qE 'git([[:space:]]+-C[[:space:]]+[^[:space:]]+)?[[:space:]]+commit' <<<"$cmd" || exit 0

# Which repo the commit runs in: `git -C X`, else a leading `cd X &&`, else the hook cwd.
target=$(grep -oE 'git[[:space:]]+-C[[:space:]]+[^[:space:]]+' <<<"$cmd" | head -1 | awk '{print $3}')
[ -z "$target" ] && target=$(grep -oE '^[[:space:]]*cd[[:space:]]+[^[:space:];&]+' <<<"$cmd" | awk '{print $2}')
target=${target//\"/}; target=${target//\'/}; target=${target/#\~/$HOME}
[ -n "$target" ] && case $target in /*) dir=$target ;; *) dir=$dir/$target ;; esac
top=$(git -C "${dir:-.}" rev-parse --show-toplevel 2>/dev/null) || exit 0

staged=$(git -C "$top" diff --cached --name-only | grep -E '(^|/)(target[^/]*|build)/')
if [ -n "$staged" ]; then
  echo "Build output is staged; unstage it before committing:" >&2
  head -5 <<<"$staged" >&2
  exit 2
fi

for ws in "$top" "$top/client"; do
  if [ -f "$ws/Cargo.toml" ]; then
    if ! out=$(cd "$ws" && cargo test --no-run -q 2>&1); then
      echo "cargo test --no-run failed in $ws; fix it before committing:" >&2
      tail -30 <<<"$out" >&2
      exit 2
    fi
    break
  fi
done
exit 0

#!/usr/bin/env bash
# Move a GitHub Project (classic v2) item to "In Progress".
#
# Prerequisites:
#   - gh CLI: https://cli.github.com
#   - Scopes: gh auth refresh -s read:project -s project
#
# Usage:
#   ./examples/scripts/mark-project-in-progress.sh quickstart
#   ./examples/scripts/mark-project-in-progress.sh PVTI_lAH...
#
# Optional env:
#   GH_PROJECT_OWNER (default: sweeden-ttu)
#   GH_PROJECT_NUMBER (default: 11)
#   GH_PROJECT_STATUS_FIELD (default: Status)
#   GH_PROJECT_STATUS_OPTION (default: In Progress)
#
# Map example slugs to project item node ids in:
#   examples/project-board/item-ids.json
# Copy from item-ids.example.json and fill in ids from:
#   gh project item-list 11 --owner sweeden-ttu --format json

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OWNER="${GH_PROJECT_OWNER:-sweeden-ttu}"
PROJECT_NUM="${GH_PROJECT_NUMBER:-11}"
STATUS_FIELD="${GH_PROJECT_STATUS_FIELD:-Status}"
STATUS_OPTION="${GH_PROJECT_STATUS_OPTION:-In Progress}"

usage() {
  echo "Usage: $0 <example_slug | PVTI_item_node_id>" >&2
  echo "See examples/project-board/item-ids.example.json" >&2
}

if [[ $# -lt 1 ]] || [[ "${1:-}" == "-h" ]] || [[ "${1:-}" == "--help" ]]; then
  usage
  exit 1
fi

ITEM_RAW="$1"

resolve_item_id() {
  local raw="$1"
  if [[ "$raw" == PVTI_* ]]; then
    echo "$raw"
    return 0
  fi
  local map="$REPO_ROOT/examples/project-board/item-ids.json"
  if [[ ! -f "$map" ]]; then
    map="$REPO_ROOT/examples/project-board/item-ids.example.json"
  fi
  local id
  id="$(jq -r --arg s "$raw" '.items[$s] // empty' "$map")"
  if [[ -z "$id" || "$id" == "null" ]]; then
    echo "error: no project item id for slug '$raw' in $map (fill items.$raw or pass PVTI_...)" >&2
    exit 1
  fi
  if [[ "$id" != PVTI_* ]]; then
    echo "error: items.$raw must be a Project item node id (PVTI_...), got: '$id'" >&2
    exit 1
  fi
  echo "$id"
}

command -v gh >/dev/null 2>&1 || {
  echo "error: gh not found" >&2
  exit 1
}
command -v jq >/dev/null 2>&1 || {
  echo "error: jq not found" >&2
  exit 1
}

ITEM_ID="$(resolve_item_id "$ITEM_RAW")"

PROJECT_JSON="$(gh project view "$PROJECT_NUM" --owner "$OWNER" --format json)"
PROJECT_ID="$(echo "$PROJECT_JSON" | jq -r '.id')"

FIELD_LIST="$(gh project field-list "$PROJECT_NUM" --owner "$OWNER" --format json)"
FIELD_ID="$(echo "$FIELD_LIST" | jq -r --arg n "$STATUS_FIELD" '.fields[]? | select(.name == $n) | .id' | head -1)"
OPTION_ID="$(echo "$FIELD_LIST" | jq -r --arg n "$STATUS_FIELD" --arg o "$STATUS_OPTION" '.fields[]? | select(.name == $n) | .options[]? | select(.name == $o) | .id' | head -1)"

if [[ -z "$FIELD_ID" || "$FIELD_ID" == "null" ]]; then
  echo "error: could not find field '$STATUS_FIELD'. Try GH_PROJECT_STATUS_FIELD. Raw field list keys:" >&2
  echo "$FIELD_LIST" | jq -r '.fields[]?.name' >&2 || true
  exit 1
fi
if [[ -z "$OPTION_ID" || "$OPTION_ID" == "null" ]]; then
  echo "error: could not find option '$STATUS_OPTION' on '$STATUS_FIELD'. Try GH_PROJECT_STATUS_OPTION." >&2
  echo "$FIELD_LIST" | jq --arg n "$STATUS_FIELD" '.fields[]? | select(.name == $n)' >&2 || true
  exit 1
fi

gh project item-edit \
  --project-id "$PROJECT_ID" \
  --id "$ITEM_ID" \
  --field-id "$FIELD_ID" \
  --single-select-option-id "$OPTION_ID"

echo "OK: item $ITEM_ID -> $STATUS_FIELD = \"$STATUS_OPTION\""

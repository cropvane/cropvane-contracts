#!/usr/bin/env bash
# Builds the three contracts and deploys them to testnet in the order given
# in SPEC.md ("Deployment order"), then writes every id to
# deployments/testnet.json.
#
# Needs the Stellar CLI (stellar 28+) and network access. Identities are kept
# in the Stellar CLI's own key store, never in this repo; missing ones are
# generated and funded by Friendbot.
#
# Testnet only. The pool asset is a test USDC issued by the admin identity
# and wrapped in its Stellar Asset Contract (see docs/DECISIONS.md).
#
# Environment (all optional):
#   STELLAR_NETWORK   network name from the CLI config      (default: testnet)
#   ADMIN             identity that deploys and administers (default: cropvane-admin)
#   ORACLES           space-separated oracle identities     (default: cropvane-oracle-1 cropvane-oracle-2)
#   QUORUM            readings needed to finalize           (default: 2)
#   MAX_AGE_SECS      oldest reading the index accepts      (default: 604800, 7 days)
set -euo pipefail

cd "$(dirname "$0")/.."

NETWORK="${STELLAR_NETWORK:-testnet}"
ADMIN="${ADMIN:-cropvane-admin}"
read -r -a ORACLE_NAMES <<< "${ORACLES:-cropvane-oracle-1 cropvane-oracle-2}"
QUORUM="${QUORUM:-2}"
MAX_AGE_SECS="${MAX_AGE_SECS:-604800}"
WASM_DIR="target/wasm32v1-none/release"
OUT="deployments/${NETWORK}.json"

if [ "$NETWORK" = "mainnet" ] || [ "$NETWORK" = "pubnet" ]; then
  echo "error: this script is for test networks only" >&2
  exit 1
fi

log() { printf '\n==> %s\n' "$*" >&2; }

# Prints the address of identity $1, generating and funding it if missing.
identity() {
  if ! stellar keys address "$1" >/dev/null 2>&1; then
    log "generating and funding identity $1"
    stellar keys generate "$1" --network "$NETWORK" --fund >/dev/null
  fi
  stellar keys address "$1"
}

deploy() {
  local name="$1"
  shift
  log "deploying $name"
  stellar contract deploy \
    --wasm "$WASM_DIR/cropvane_${name}.wasm" \
    --source-account "$ADMIN" \
    --network "$NETWORK" \
    -- "$@"
}

invoke() {
  local id="$1"
  shift
  stellar contract invoke --id "$id" --source-account "$ADMIN" --network "$NETWORK" -- "$@"
}

log "building contracts"
stellar contract build

ADMIN_ADDRESS="$(identity "$ADMIN")"
ORACLE_ADDRESSES=()
for oracle in "${ORACLE_NAMES[@]}"; do
  ORACLE_ADDRESSES+=("$(identity "$oracle")")
done
if [ "${#ORACLE_ADDRESSES[@]}" -lt "$QUORUM" ]; then
  echo "error: QUORUM=$QUORUM but only ${#ORACLE_ADDRESSES[@]} oracles given" >&2
  exit 1
fi

USDC_ASSET="USDC:${ADMIN_ADDRESS}"
log "deploying the Stellar Asset Contract for $USDC_ASSET"
if ! USDC_ID="$(stellar contract asset deploy --asset "$USDC_ASSET" \
  --source-account "$ADMIN" --network "$NETWORK" 2>/dev/null)"; then
  # Already deployed by an earlier run: the id is derived from the asset.
  USDC_ID="$(stellar contract id asset --asset "$USDC_ASSET" --network "$NETWORK")"
fi

INDEX_ID="$(deploy index --admin "$ADMIN_ADDRESS" --quorum "$QUORUM" --max_age_secs "$MAX_AGE_SECS")"
POOL_ID="$(deploy pool --admin "$ADMIN_ADDRESS" --asset "$USDC_ID")"
POLICY_ID="$(deploy policy --admin "$ADMIN_ADDRESS" --index "$INDEX_ID" --pool "$POOL_ID")"

log "linking the pool to the policy contract"
invoke "$POOL_ID" set_policy_contract --policy "$POLICY_ID" >/dev/null

for address in "${ORACLE_ADDRESSES[@]}"; do
  log "adding oracle $address"
  invoke "$INDEX_ID" add_oracle --oracle "$address" >/dev/null
done

mkdir -p deployments
oracles_json="$(printf '"%s",' "${ORACLE_ADDRESSES[@]}")"
cat > "$OUT" <<EOF
{
  "network": "$NETWORK",
  "deployed_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "admin": "$ADMIN_ADDRESS",
  "usdc": { "asset": "$USDC_ASSET", "contract": "$USDC_ID" },
  "index": "$INDEX_ID",
  "pool": "$POOL_ID",
  "policy": "$POLICY_ID",
  "oracles": [${oracles_json%,}],
  "quorum": $QUORUM,
  "max_age_secs": $MAX_AGE_SECS
}
EOF
log "wrote $OUT"
cat "$OUT"

#!/usr/bin/env bash
# Runs one short insurance season end to end against the contracts in
# deployments/testnet.json (run scripts/deploy-testnet.sh first):
#
#   1. a liquidity provider deposits test USDC into the pool;
#   2. the admin lists a product whose season starts in START_IN seconds and
#      lasts SEASON_SECS seconds;
#   3. a farmer buys cover before the season starts;
#   4. after the season ends, every oracle reports RAINFALL_MM_X10;
#   5. anyone settles the policy, and the script checks that the farmer
#      received exactly the payout the product promises.
#
# Exits non-zero if any step fails or the payout is wrong. Testnet only.
#
# Environment (all optional):
#   STELLAR_NETWORK   (default: testnet)
#   ADMIN             (default: cropvane-admin, as in deploy-testnet.sh)
#   ORACLES           (default: cropvane-oracle-1 cropvane-oracle-2)
#   LP, FARMER        identities, generated and funded if missing
#                     (default: cropvane-lp, cropvane-farmer)
#   START_IN          seconds until the season starts (default: 60)
#   SEASON_SECS       season length in seconds        (default: 60)
#   RAINFALL_MM_X10   rainfall the oracles report     (default: 2000, a drought)
set -euo pipefail

cd "$(dirname "$0")/.."

NETWORK="${STELLAR_NETWORK:-testnet}"
ADMIN="${ADMIN:-cropvane-admin}"
read -r -a ORACLE_NAMES <<< "${ORACLES:-cropvane-oracle-1 cropvane-oracle-2}"
LP="${LP:-cropvane-lp}"
FARMER="${FARMER:-cropvane-farmer}"
START_IN="${START_IN:-60}"
SEASON_SECS="${SEASON_SECS:-60}"
RAINFALL_MM_X10="${RAINFALL_MM_X10:-2000}"
DEPLOYMENTS="deployments/${NETWORK}.json"

USDC=10000000 # 1 USDC in the asset's smallest unit (7 decimals)
DEPOSIT=$((1000 * USDC))
FARMER_FUNDS=$((100 * USDC))
SUM_INSURED=$((100 * USDC))
DROUGHT_TRIGGER=3000
DROUGHT_BPS=5000
FLOOD_TRIGGER=9000
FLOOD_BPS=3000
PREMIUM_BPS=500

if [ "$NETWORK" = "mainnet" ] || [ "$NETWORK" = "pubnet" ]; then
  echo "error: this script is for test networks only" >&2
  exit 1
fi
if [ ! -f "$DEPLOYMENTS" ]; then
  echo "error: $DEPLOYMENTS not found; run scripts/deploy-testnet.sh first" >&2
  exit 1
fi

log() { printf '\n==> %s\n' "$*" >&2; }

field() {
  python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$DEPLOYMENTS" "$1"
}
USDC_ID="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["usdc"]["contract"])' "$DEPLOYMENTS")"
USDC_ASSET="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["usdc"]["asset"])' "$DEPLOYMENTS")"
INDEX_ID="$(field index)"
POOL_ID="$(field pool)"
POLICY_ID="$(field policy)"

identity() {
  if ! stellar keys address "$1" >/dev/null 2>&1; then
    log "generating and funding identity $1"
    stellar keys generate "$1" --network "$NETWORK" --fund >/dev/null
  fi
  stellar keys address "$1"
}

# invoke <source identity> <contract id> <function> [args...]
invoke() {
  local source="$1" id="$2"
  shift 2
  stellar contract invoke --id "$id" --source-account "$source" --network "$NETWORK" -- "$@"
}

# Reads without submitting a transaction.
view() {
  local id="$1"
  shift
  stellar contract invoke --id "$id" --source-account "$ADMIN" --network "$NETWORK" --send=no -- "$@"
}

unquote() { tr -d '"'; }

# Sleeps until the wall clock passes Unix time $1 (plus a margin for the
# next ledger to close after it).
wait_until() {
  local target=$(($1 + 10)) now
  now="$(date +%s)"
  if [ "$now" -lt "$target" ]; then
    log "waiting $((target - now)) s until $(date -u -d "@$1" +%H:%M:%S 2>/dev/null || echo "$1") UTC"
    sleep $((target - now))
  fi
}

LP_ADDRESS="$(identity "$LP")"
FARMER_ADDRESS="$(identity "$FARMER")"

for name in "$LP" "$FARMER"; do
  log "trustline to $USDC_ASSET for $name"
  stellar tx new change-trust --source-account "$name" --line "$USDC_ASSET" \
    --network "$NETWORK" >/dev/null
done

log "minting test USDC"
invoke "$ADMIN" "$USDC_ID" mint --to "$LP_ADDRESS" --amount "$DEPOSIT" >/dev/null
invoke "$ADMIN" "$USDC_ID" mint --to "$FARMER_ADDRESS" --amount "$FARMER_FUNDS" >/dev/null

log "1. the liquidity provider deposits $((DEPOSIT / USDC)) USDC"
invoke "$LP" "$POOL_ID" deposit --provider "$LP_ADDRESS" --amount "$DEPOSIT" >/dev/null

NOW="$(date +%s)"
SEASON_START=$((NOW + START_IN))
SEASON_END=$((SEASON_START + SEASON_SECS))
PRODUCT="DEMO_${NOW}"
PERIOD=$((NOW % 4000000000))
REGION="KE_DEMO"
log "2. the admin lists $PRODUCT for $REGION, season $SEASON_START to $SEASON_END"
invoke "$ADMIN" "$POLICY_ID" create_product --product "{
  \"id\": \"$PRODUCT\", \"region\": \"$REGION\", \"period\": $PERIOD,
  \"season_start\": $SEASON_START, \"season_end\": $SEASON_END,
  \"drought_trigger_mm_x10\": $DROUGHT_TRIGGER, \"drought_payout_bps\": $DROUGHT_BPS,
  \"flood_trigger_mm_x10\": $FLOOD_TRIGGER, \"flood_payout_bps\": $FLOOD_BPS,
  \"premium_bps\": $PREMIUM_BPS
}" >/dev/null

log "3. the farmer buys $((SUM_INSURED / USDC)) USDC of cover"
BEFORE="$(view "$USDC_ID" balance --id "$FARMER_ADDRESS" | unquote)"
POLICY="$(invoke "$FARMER" "$POLICY_ID" buy_policy --farmer "$FARMER_ADDRESS" \
  --product "$PRODUCT" --sum_insured "$SUM_INSURED" | unquote)"
log "policy $POLICY bought"

wait_until "$SEASON_END"

log "4. each oracle reports $RAINFALL_MM_X10 (tenths of a mm)"
for oracle in "${ORACLE_NAMES[@]}"; do
  invoke "$oracle" "$INDEX_ID" submit_reading --oracle "$(stellar keys address "$oracle")" \
    --region "$REGION" --period "$PERIOD" --rainfall_mm_x10 "$RAINFALL_MM_X10" \
    --observed_at "$SEASON_END" >/dev/null
done
FINAL="$(view "$INDEX_ID" finalized --region "$REGION" --period "$PERIOD")"
log "index finalized at $FINAL"

log "5. anyone settles policy $POLICY"
invoke "$LP" "$POLICY_ID" settle --policy_id "$POLICY" >/dev/null
AFTER="$(view "$USDC_ID" balance --id "$FARMER_ADDRESS" | unquote)"

PREMIUM=$((SUM_INSURED * PREMIUM_BPS / 10000))
if [ "$RAINFALL_MM_X10" -lt "$DROUGHT_TRIGGER" ]; then
  PAYOUT=$((SUM_INSURED * DROUGHT_BPS / 10000))
elif [ "$RAINFALL_MM_X10" -gt "$FLOOD_TRIGGER" ]; then
  PAYOUT=$((SUM_INSURED * FLOOD_BPS / 10000))
else
  PAYOUT=0
fi
EXPECTED=$((BEFORE - PREMIUM + PAYOUT))

echo
echo "farmer balance before: $BEFORE"
echo "premium paid:          $PREMIUM"
echo "payout received:       $((AFTER - BEFORE + PREMIUM))"
echo "farmer balance after:  $AFTER (expected $EXPECTED)"
if [ "$AFTER" -ne "$EXPECTED" ]; then
  echo "error: the farmer's balance does not match the product's payout" >&2
  exit 1
fi
echo "season complete: policy $POLICY settled as the product promises"

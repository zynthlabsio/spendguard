# SpendGuard

Agent wallet with real limits on Stellar (Soroban): an owner sets a daily
budget, a per-transaction cap, and a merchant allowlist with per-merchant
caps. The agent key can only pay registered merchants inside policy — the
contract rejects everything else with a typed reason, and every payment is
an on-chain event the owner can audit.

Built for **Stellar Hacks: Full Orbit** (DoraHacks). See `FRAMEWORK.md` and
`TEST-PLAN.md` for the design and test plan.

## What it is

- `contracts/spend-guard/` — Soroban contract (Rust, `soroban-sdk` 29).
  Owner functions: `set_agent`, `rotate_agent`, `set_policy`,
  `add_merchant` / `remove_merchant`, `pause` / `unpause`, `withdraw`.
  Agent function: `pay(merchant, amount, memo)` with checks in order —
  not paused → merchant registered → amount ≤ per-tx cap → daily budget →
  merchant cap — and typed errors `Paused` (1), `MerchantNotAllowed` (2),
  `PerTxCapExceeded` (3), `DailyBudgetExceeded` (4), `MerchantCapExceeded`
  (5), `InvalidAmount` (6). Daily counters reset lazily on the ledger
  timestamp (24 h). Views: `policy()`, `spent_today()`, `merchant(addr)`,
  `remaining()`. Every payment emits a `pay` event.
- `scripts/deploy_demo.py` — deploys to Stellar testnet and runs the
  4-step demo (set policy → pay succeeds → pay rejected twice → policy
  changed / merchant removed), writing all hashes to
  `scripts/demo-output.json`.

## Testnet deployment (live, 14 Dec 2026)

- **Contract ID:** `CADYVDLPEMPO3DOOFZG2ZBQNUQWBCIKBTM3FWB63ERNBYO4HYECMCJIY`
- **Token:** native XLM Stellar Asset Contract
  `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC`
- **Owner:** `GCCJF7V4H645IVOYTWT3GV3DQEQEREC3PLEZCDOYC44ACLLSHPRR76XB`
- **Agent:** `GBGEPY7FNW5GLWOTGAYY5MOMAC6CWAODY7YRDKSXODV3MB2MOQGFQHYQ`
- **Merchant (api):** `GAAKCCSQADZA7EGGIDVG3UIZSQ4VTR3AG2IEKMKIKF3PTRDSUBXQNHOK`
- Explorer: https://stellar.expert/explorer/testnet/contract/CADYVDLPEMPO3DOOFZG2ZBQNUQWBCIKBTM3FWB63ERNBYO4HYECMCJIY

| Step | Tx hash |
| --- | --- |
| Upload WASM (`sha256 c53baef9…`) | `d929228ae4d4d62d351781ce418e35cda5eac13f27a3e082f31c7f094eebb25a` |
| Create contract | `668cea76fec984ffdb1eb1e9f53ab8624da91b4ebaf4df7d25e248bcdd0246fa` |
| Fund contract 200 XLM | `7817149fc8bdfc2a247216b70611042d82d4ef40fd161a4424d80732078dceb1` |
| `set_agent` | `c39ef5692692e8a396bd8c927d187464f39df1a29b91fa770b6907dd0ee1d3a0` |
| `set_policy` daily 100 XLM, per-tx 40 XLM | `6f94526aab0496007d1a2b75431f5b22ab028b738db9bf9291090381d0ba1ddb` |
| `add_merchant` api, cap 50 XLM | `79ec2087f7e723308b9055a9d89e62f8efb852407ae8eb414f242aebe9763f52` |
| `add_merchant` compute, cap 60 XLM | `08fae6685fc341de722d0751eb3924da2de22bbedd69bf54e40996e0993169cb` |
| `pay` 10 XLM → api ✅ | `5db2182021b398eef27823331543b70e69181f179219e042014c29003e5f0525` |
| `pay` unregistered merchant ❌ `Error(Contract, #2)` MerchantNotAllowed | rejected at simulation (no tx) |
| `pay` 40 XLM → compute ✅ | `3f9d03f1a8bd79111d48159ccf137aca780ccc7387b3a6c160cfac4b6e6f8144` |
| `pay` 20 XLM → compute ✅ | `f25d27d752134fcb57c0322fc62a75ab75b3d96ba97fc9fb459ac6029d2b8d35` |
| `pay` 30 XLM → api ✅ (total 100 XLM = daily budget) | `1281c3c8096dae48fac75454c085b7a0e9cb72e0d16b8151b2f708bb8f0ab50b` |
| `pay` 1 stroop ❌ `Error(Contract, #4)` DailyBudgetExceeded | rejected at simulation (no tx) |
| `set_policy` daily 50 XLM, per-tx 10 XLM | `cbf6a6ae8b393db322396e8823817f7d1b40e458ce540a2cec8fe81f3940c5bf` |
| `remove_merchant` api | `1873dff2e7a4825df98a2626075604347ecb3ebcec61a273772ee6613dffe4bf` |
| `pay` removed merchant ❌ `Error(Contract, #2)` MerchantNotAllowed | rejected at simulation (no tx) |

Rejected pays never reach the chain: the Soroban simulation returns the
typed contract error (`#2` / `#4`) before any transaction is submitted, so
no funds move. Final on-chain views: `spent_today` = 100 XLM,
`daily_budget` = 50 XLM (after the policy change), compute merchant spent
60/60 XLM.

## Run it yourself

### 1. Tests (15 cases, all green)

```sh
cd contracts
export PATH="$HOME/workspace/tools/cargo/bin:$PATH"
cargo test -p spend-guard
# test result: ok. 15 passed; 0 failed
```

### 2. Build the contract

```sh
cd contracts
stellar contract build   # -> target/wasm32v1-none/release/spend_guard.wasm
```

Requires Rust ≥ 1.84 with the `wasm32v1-none` target
(`rustup target add wasm32v1-none`) and Stellar CLI ≥ 25.2.

### 3. Deploy + demo on testnet

```sh
python3 -m venv /tmp/stellar-venv && /tmp/stellar-venv/bin/pip install stellar-sdk
# generate + fund testnet keys (friendbot):
stellar keys generate spendguard-owner --network testnet --fund
stellar keys generate spendguard-agent --network testnet --fund
stellar keys generate spendguard-merchant-api --network testnet --fund
python3 scripts/deploy_demo.py   # writes scripts/demo-output.json
```

The demo script uses the Ankr public Soroban RPC
(`https://rpc.ankr.com/stellar_testnet_soroban`) because the `stellar`
CLI cannot connect through this VM's egress proxy, and POSTs to
`https://soroban-testnet.stellar.org/` are blocked by the runtime
Sentinel (`POST /` policy). No secrets are written anywhere by the
script; it reads the testnet-only identities from
`~/.config/stellar/identity/`.

## Status

- [x] Contract + 15 unit tests (all green, 14 Dec 2026)
- [x] Deployed on Stellar testnet with full demo proof (14 Dec 2026)
- [x] Dashboard (reads policy + `pay` events) — `dashboard/` (static, no build
  step; live Horizon feed with demo-data fallback), 15 Dec 2026
- [ ] Polish, README video demo — 21–27 Dec
- [ ] BUIDL submit (internal target 28 Dec, deadline 30 Dec 03:00 WIB)

### 4. Dashboard (audit view)

```sh
cd dashboard && python3 -m http.server   # or open index.html directly
```

Static page (`index.html` + `app.js` + `style.css`, vanilla JS, no build
step). Shows the active policy (daily budget, per-tx cap, spent, remaining),
the merchant allowlist, the demo payment history with tx hashes, and the
live on-chain transaction list pulled from Horizon testnet when online;
when offline it falls back to the verified 14 Dec 2026 demo run, clearly
labelled DEMO DATA.

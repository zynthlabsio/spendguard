# SpendGuard

Agent wallet with real limits on Stellar (Soroban): an owner sets a daily
budget, a per-transaction cap, and a merchant allowlist with per-merchant
caps. The agent key can only pay registered merchants inside policy — the
contract rejects everything else with a typed reason, and every payment is
an on-chain event the owner can audit.

Built for Stellar Hacks: Full Orbit. Implementation starts 14 Dec 2026
(submission period); see FRAMEWORK.md and TEST-PLAN.md.

Status: design phase. Contract, testnet deployment, and dashboard land
during the submission period.

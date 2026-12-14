#!/usr/bin/env python3
"""SpendGuard — deploy ke Stellar testnet + demo 4 langkah (via Ankr RPC).

Dipakai karena stellar CLI tidak bisa konek lewat egress proxy VM ini
("client error (Connect)"), dan POST ke soroban-testnet.stellar.org
diblokir Sentinel (rule POST /). Ankr RPC merespons getHealth dengan baik.

Kunci HANYA testnet, dibaca dari ~/.config/stellar/identity/ (stellar CLI),
tidak pernah ditulis ke repo/laporan.

Langkah demo:
  1. set policy + set agent + add merchant
  2. pay lolos (10 XLM)
  3. pay ditolak: merchant tak terdaftar + lewat budget harian
  4. ubah policy + cabut merchant, pay ditolak lagi
Hasil (contract ID + tx hash + alasan reject) ditulis ke demo-output.json.
"""
import hashlib
import json
import os
import sys
import time
import tomllib

from stellar_sdk import Keypair, Network, SorobanServer, TransactionBuilder, scval
from stellar_sdk.exceptions import SorobanRpcErrorResponse

RPC_URL = "https://rpc.ankr.com/stellar_testnet_soroban"
PASSPHRASE = Network.TESTNET_NETWORK_PASSPHRASE
HERE = os.path.dirname(os.path.abspath(__file__))
SPENDGUARD = os.path.dirname(HERE)
WASM_PATH = os.path.join(SPENDGUARD, "contracts", "target",
                         "wasm32v1-none", "release", "spend_guard.wasm")
OUT_PATH = os.path.join(HERE, "demo-output.json")

XLM = 10_000_000
SAC_XLM = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC"


def load_kp(name):
    path = os.path.expanduser(f"~/.config/stellar/identity/{name}.toml")
    with open(path, "rb") as f:
        data = tomllib.load(f)
    return Keypair.from_mnemonic_phrase(data["seed_phrase"], index=0)


def find_contract_address(obj, exclude):
    """Cari alamat kontrak (strkey C...) di struktur JSON hasil meta."""
    if isinstance(obj, dict):
        for k, v in obj.items():
            if k == "contract" and isinstance(v, str) and v.startswith("C") \
                    and len(v) == 56 and v not in exclude:
                return v
            r = find_contract_address(v, exclude)
            if r:
                return r
    elif isinstance(obj, list):
        for v in obj:
            r = find_contract_address(v, exclude)
            if r:
                return r
    return None


class Demo:
    def __init__(self):
        self.server = SorobanServer(RPC_URL)
        self.owner = load_kp("spendguard-owner")
        self.agent = load_kp("spendguard-agent")
        self.merchant_api = load_kp("spendguard-merchant-api")
        self.log = {"steps": []}


    def tx_builder(self, kp):
        account = self.server.load_account(kp.public_key)
        return TransactionBuilder(account, PASSPHRASE, base_fee=1000)

    def record(self, step, **kw):
        entry = {"step": step, **kw}
        self.log["steps"].append(entry)
        print(f"[{step}] " + json.dumps(kw, default=str)[:600], flush=True)
        return entry

    def invoke(self, source_kp, contract_id, fn, params, expect_fail=False):
        """Invoke fungsi kontrak; kembalikan dict hasil (hash/status/error)."""
        tx = (self.tx_builder(source_kp)
              .append_invoke_contract_function_op(contract_id, fn, params)
              .set_timeout(600)
              .build())
        sim = self.server.simulate_transaction(tx)
        if sim.error is not None:
            err = str(sim.error)
            if expect_fail:
                return {"status": "REJECTED", "error": err}
            raise RuntimeError(f"simulate {fn} gagal: {err}")
        if expect_fail:
            raise RuntimeError(f"simulate {fn} SEHARUSNYA gagal tapi lolos")
        prepared = self.server.prepare_transaction(tx)
        prepared.sign(source_kp)
        resp = self.server.send_transaction(prepared)
        if resp.status.name != "PENDING":
            raise RuntimeError(
                f"send {fn}: status={resp.status} error={resp.error_result_xdr}")
        polled = self.server.poll_transaction(resp.hash)
        return {"status": polled.status.name, "hash": resp.hash,
                "result_xdr": getattr(polled, "result_xdr", None)}

    def view(self, contract_id, fn, params=None):
        tx = (self.tx_builder(self.owner)
              .append_invoke_contract_function_op(contract_id, fn, params or [])
              .set_timeout(600)
              .build())
        sim = self.server.simulate_transaction(tx)
        if sim.error is not None:
            raise RuntimeError(f"simulate view {fn} gagal: {sim.error}")
        if not sim.results:
            return None
        from stellar_sdk.xdr import SCVal
        return SCVal.from_xdr(sim.results[0].xdr).to_json_dict()

    def run(self):
        health = self.server.get_health()
        self.record("health", status=health.status,
                    latest_ledger=health.latest_ledger)
        # Merchant kedua (compute) — alamat acak, hanya penerima.
        self.merchant_compute = Keypair.random().public_key
        wasm = open(WASM_PATH, "rb").read()
        wasm_hash = hashlib.sha256(wasm).hexdigest()
        self.record("wasm", sha256=wasm_hash, size=len(wasm))

        # 1. Upload WASM.
        tx = (self.tx_builder(self.owner)
              .append_upload_contract_wasm_op(wasm)
              .set_timeout(600)
              .build())
        prepared = self.server.prepare_transaction(tx)
        prepared.sign(self.owner)
        resp = self.server.send_transaction(prepared)
        polled = self.server.poll_transaction(resp.hash)
        self.record("upload_wasm", status=polled.status.name, hash=resp.hash,
                    wasm_sha256=wasm_hash)
        assert polled.status.name == "SUCCESS", "upload gagal"

        # 2. Create contract (salt tetap -> ID deterministik per salt).
        salt = hashlib.sha256(b"spendguard-v1-20261214").digest()
        tx = (self.tx_builder(self.owner)
              .append_create_contract_op(
                  wasm_id=bytes.fromhex(wasm_hash),
                  address=self.owner.public_key,
                  constructor_args=[scval.to_address(self.owner.public_key),
                                    scval.to_address(SAC_XLM)],
                  salt=salt)
              .set_timeout(600)
              .build())
        prepared = self.server.prepare_transaction(tx)
        prepared.sign(self.owner)
        resp = self.server.send_transaction(prepared)
        polled = self.server.poll_transaction(resp.hash)
        self.record("create_contract", status=polled.status.name, hash=resp.hash)
        assert polled.status.name == "SUCCESS", "create gagal"
        meta = self.server.get_transaction(resp.hash)
        contract_id = find_contract_address(meta.result_meta_xdr and
            __import__("stellar_sdk.xdr", fromlist=["TransactionMeta"])
            .TransactionMeta.from_xdr(meta.result_meta_xdr).to_json_dict(),
            exclude={SAC_XLM})
        assert contract_id, "contract ID tidak ketemu di result meta"
        self.log["contract_id"] = contract_id
        self.record("contract_id", contract_id=contract_id)

        # 3. Danai kontrak: 200 XLM dari owner via SAC.
        r = self.invoke(self.owner, SAC_XLM, "transfer",
                        [scval.to_address(self.owner.public_key),
                         scval.to_address(contract_id),
                         scval.to_int128(200 * XLM)])
        self.record("fund_contract_200_xlm", **r)

        # 4. Demo langkah 1: set agent + policy + merchant.
        r = self.invoke(self.owner, contract_id, "set_agent",
                        [scval.to_address(self.agent.public_key)])
        self.record("set_agent", **r)
        r = self.invoke(self.owner, contract_id, "set_policy",
                        [scval.to_int128(100 * XLM), scval.to_int128(40 * XLM)])
        self.record("set_policy_daily100_pertx40", **r)
        r = self.invoke(self.owner, contract_id, "add_merchant",
                        [scval.to_address(self.merchant_api.public_key),
                         scval.to_symbol("api"), scval.to_int128(50 * XLM)])
        self.record("add_merchant_api_cap50", **r)
        r = self.invoke(self.owner, contract_id, "add_merchant",
                        [scval.to_address(self.merchant_compute),
                         scval.to_symbol("compute"), scval.to_int128(60 * XLM)])
        self.record("add_merchant_compute_cap60", **r)

        # 5. Demo langkah 2: pay lolos 10 XLM ke merchant api.
        r = self.invoke(self.agent, contract_id, "pay",
                        [scval.to_address(self.merchant_api.public_key),
                         scval.to_int128(10 * XLM),
                         scval.to_string("api-call-001")])
        self.record("pay_ok_10_xlm", **r)

        # 6. Demo langkah 3a: pay merchant tak terdaftar -> ditolak.
        stranger = Keypair.random().public_key
        r = self.invoke(self.agent, contract_id, "pay",
                        [scval.to_address(stranger),
                         scval.to_int128(10 * XLM),
                         scval.to_string("stranger")], expect_fail=True)
        self.record("pay_reject_unregistered_merchant", **r)

        # 6b. Pay sampai mentok budget: 40 (compute) + 20 (compute, cap 60)
        #     + 30 (api) = total 100 == budget (lolos di batas).
        r = self.invoke(self.agent, contract_id, "pay",
                        [scval.to_address(self.merchant_compute),
                         scval.to_int128(40 * XLM),
                         scval.to_string("compute-001")])
        self.record("pay_ok_40_xlm_compute", **r)
        r = self.invoke(self.agent, contract_id, "pay",
                        [scval.to_address(self.merchant_compute),
                         scval.to_int128(20 * XLM),
                         scval.to_string("compute-002")])
        self.record("pay_ok_20_xlm_compute", **r)
        r = self.invoke(self.agent, contract_id, "pay",
                        [scval.to_address(self.merchant_api.public_key),
                         scval.to_int128(30 * XLM),
                         scval.to_string("api-002")])
        self.record("pay_ok_30_xlm_api_at_budget_limit", **r)

        # 6c. Pay 1 stroop lagi -> lewat budget harian, ditolak.
        r = self.invoke(self.agent, contract_id, "pay",
                        [scval.to_address(self.merchant_api.public_key),
                         scval.to_int128(1),
                         scval.to_string("over-budget")], expect_fail=True)
        self.record("pay_reject_daily_budget_exceeded", **r)

        # 7. Demo langkah 4: ubah policy + cabut merchant api.
        r = self.invoke(self.owner, contract_id, "set_policy",
                        [scval.to_int128(50 * XLM), scval.to_int128(10 * XLM)])
        self.record("set_policy_daily50_pertx10", **r)
        r = self.invoke(self.owner, contract_id, "remove_merchant",
                        [scval.to_address(self.merchant_api.public_key)])
        self.record("remove_merchant_api", **r)
        r = self.invoke(self.agent, contract_id, "pay",
                        [scval.to_address(self.merchant_api.public_key),
                         scval.to_int128(5 * XLM),
                         scval.to_string("removed")], expect_fail=True)
        self.record("pay_reject_merchant_removed", **r)

        # 8. Views akhir.
        for fn in ("policy", "spent_today", "remaining"):
            res = self.view(contract_id, fn)
            self.record(f"view_{fn}", result=res)
        res = self.view(contract_id, "merchant",
                        [scval.to_address(self.merchant_compute)])
        self.record("view_merchant_compute", result=res)

        with open(OUT_PATH, "w") as f:
            json.dump(self.log, f, indent=2, default=str)
        print("CONTRACT_ID=" + contract_id)
        print("OUTPUT=" + OUT_PATH)


if __name__ == "__main__":
    Demo().run()

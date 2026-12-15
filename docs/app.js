// SpendGuard audit dashboard — vanilla JS, no build step, no dependencies.
// Data: embedded DEMO seed = the verified 14 Dec 2026 testnet demo run
// (scripts/demo-output.json). On load it tries the live Horizon testnet API;
// when that answers, the source badge flips to LIVE and the on-chain
// transaction list is filled in. Works from file:// and from http.server.

"use strict";

var CONTRACT_ID = "CADYVDLPEMPO3DOOFZG2ZBQNUQWBCIKBTM3FWB63ERNBYO4HYECMCJIY";
var HORIZON = "https://horizon-testnet.stellar.org";
var EXPLORER = "https://stellar.expert/explorer/testnet/contract/" + CONTRACT_ID;

// ---- Demo seed (verified 14 Dec 2026; see README.md + scripts/demo-output.json) ----
var DEMO = {
  owner: "GCCJF7V4H645IVOYTWT3GV3DQEQEREC3PLEZCDOYC44ACLLSHPRR76XB",
  agent: "GBGEPY7FNW5GLWOTGAYY5MOMAC6CWAODY7YRDKSXODV3MB2MOQGFQHYQ",
  token: "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC",
  // Final policy after the demo's policy change (daily 100 -> 50, per-tx 40 -> 10).
  policy: { dailyBudgetXlm: 50, perTxCapXlm: 10, spentTodayXlm: 100, paused: false },
  createTx: "668cea76fec984ffdb1eb1e9f53ab8624da91b4ebaf4df7d25e248bcdd0246fa",
  createLedger: 6249341,
  merchants: [
    { name: "api", address: "GAAKCCSQADZA7EGGIDVG3UIZSQ4VTR3AG2IEKMKIKF3PTRDSUBXQNHOK",
      category: "api", capXlm: 50, spentXlm: 30, status: "removed" },
    // "compute" was a random throwaway keypair in the demo script; its address
    // was not recorded in demo-output.json, only its cap and spend.
    { name: "compute", address: null, category: "compute",
      capXlm: 60, spentXlm: 60, status: "active" }
  ],
  payments: [
    { n: 1, merchant: "api", amountXlm: 10, result: "ok",
      tx: "5db2182021b398eef27823331543b70e69181f179219e042014c29003e5f0525" },
    { n: 2, merchant: "compute", amountXlm: 40, result: "ok",
      tx: "3f9d03f1a8bd79111d48159ccf137aca780ccc7387b3a6c160cfac4b6e6f8144" },
    { n: 3, merchant: "compute", amountXlm: 20, result: "ok",
      tx: "f25d27d752134fcb57c0322fc62a75ab75b3d96ba97fc9fb459ac6029d2b8d35" },
    { n: 4, merchant: "api", amountXlm: 30, result: "ok",
      tx: "1281c3c8096dae48fac75454c085b7a0e9cb72e0d16b8151b2f708bb8f0ab50b" },
    { n: 5, merchant: "(unregistered)", amountXlm: null, result: "rejected #2",
      tx: null, note: "MerchantNotAllowed — rejected at simulation, no tx" },
    { n: 6, merchant: "api", amountXlm: 1, unit: "stroop", result: "rejected #4",
      tx: null, note: "DailyBudgetExceeded — rejected at simulation, no tx" },
    { n: 7, merchant: "api (removed)", amountXlm: null, result: "rejected #2",
      tx: null, note: "MerchantNotAllowed — rejected at simulation, no tx" }
  ],
  // Hash -> human label for enriching live Horizon transactions.
  knownCalls: {
    "668cea76fec984ffdb1eb1e9f53ab8624da91b4ebaf4df7d25e248bcdd0246fa": "create contract",
    "7817149fc8bdfc2a247216b70611042d82d4ef40fd161a4424d80732078dceb1": "fund contract 200 XLM",
    "c39ef5692692e8a396bd8c927d187464f39df1a29b91fa770b6907dd0ee1d3a0": "set_agent",
    "6f94526aab0496007d1a2b75431f5b22ab028b738db9bf9291090381d0ba1ddb": "set_policy (100 / 40 XLM)",
    "79ec2087f7e723308b9055a9d89e62f8efb852407ae8eb414f242aebe9763f52": "add_merchant api (cap 50)",
    "08fae6685fc341de722d0751eb3924da2de22bbedd69bf54e40996e0993169cb": "add_merchant compute (cap 60)",
    "5db2182021b398eef27823331543b70e69181f179219e042014c29003e5f0525": "pay 10 XLM → api",
    "3f9d03f1a8bd79111d48159ccf137aca780ccc7387b3a6c160cfac4b6e6f8144": "pay 40 XLM → compute",
    "f25d27d752134fcb57c0322fc62a75ab75b3d96ba97fc9fb459ac6029d2b8d35": "pay 20 XLM → compute",
    "1281c3c8096dae48fac75454c085b7a0e9cb72e0d16b8151b2f708bb8f0ab50b": "pay 30 XLM → api",
    "cbf6a6ae8b393db322396e8823817f7d1b40e458ce540a2cec8fe81f3940c5bf": "set_policy (50 / 10 XLM)",
    "1873dff2e7a4825df98a2626075604347ecb3ebcec61a273772ee6613dffe4bf": "remove_merchant api"
  }
};

function shortAddr(a) { return a ? a.slice(0, 8) + "…" + a.slice(-6) : "—"; }
function shortHash(h) { return h ? h.slice(0, 8) + "…" + h.slice(-6) : "—"; }
function txLink(h) {
  return h ? '<a href="https://stellar.expert/explorer/testnet/tx/' + h +
    '" target="_blank" rel="noopener"><code>' + shortHash(h) + "</code></a>" : "—";
}
function $(id) { return document.getElementById(id); }

function renderDemo() {
  var p = DEMO.policy;
  $("dailyBudget").textContent = p.dailyBudgetXlm + " XLM";
  $("perTxCap").textContent = p.perTxCapXlm + " XLM";
  $("spentToday").textContent = p.spentTodayXlm + " XLM";
  // Dashboard clamps remaining at 0 (same rule as the fixed contract source).
  var remaining = Math.max(0, p.dailyBudgetXlm - p.spentTodayXlm);
  $("remaining").textContent = remaining + " XLM";
  var pct = Math.min(100, Math.round(100 * p.spentTodayXlm / p.dailyBudgetXlm));
  var bar = $("spentBar");
  bar.style.width = pct + "%";
  bar.className = "bar-fill" + (p.spentTodayXlm > p.dailyBudgetXlm ? " over" : "");
  $("paused").textContent = p.paused ? "Yes" : "No";

  $("merchantRows").innerHTML = DEMO.merchants.map(function (m) {
    var addr = m.address
      ? "<code>" + shortAddr(m.address) + "</code>"
      : "<span title=\"Random keypair in the demo script; address not recorded\">not recorded</span>";
    var pill = m.status === "active"
      ? '<span class="pill ok">active</span>'
      : '<span class="pill no">removed</span>';
    return "<tr><td>" + m.name + "<br>" + addr + "</td><td>" + m.category +
      "</td><td>" + m.capXlm + " XLM</td><td>" + m.spentXlm + " XLM</td><td>" + pill + "</td></tr>";
  }).join("");

  $("payRows").innerHTML = DEMO.payments.map(function (pay) {
    var amount = pay.amountXlm == null ? "—"
      : pay.amountXlm + " " + (pay.unit || "XLM");
    var pill = pay.result === "ok"
      ? '<span class="pill ok">paid</span>'
      : '<span class="pill rej">' + pay.result + "</span>";
    var note = pay.note ? "<br><span class=\"note\">" + pay.note + "</span>" : "";
    return "<tr><td>" + pay.n + "</td><td>" + pay.merchant + "</td><td>" + amount +
      "</td><td>" + pill + note + "</td><td>" + txLink(pay.tx) + "</td></tr>";
  }).join("");

  $("explorerLink").href = EXPLORER;
  $("verifyExplorer").href = EXPLORER;
  $("createTxLink").href = "https://stellar.expert/explorer/testnet/tx/" + DEMO.createTx;
}

function setSource(live, note) {
  var badge = $("sourceBadge");
  if (live) {
    badge.textContent = "LIVE";
    badge.className = "badge live";
  } else {
    badge.textContent = "DEMO DATA";
    badge.className = "badge demo";
  }
  $("sourceNote").textContent = note;
}

async function fetchLive() {
  var btn = $("refreshBtn");
  btn.disabled = true;
  btn.textContent = "Refreshing…";
  try {
    var ctrl = new AbortController();
    var timer = setTimeout(function () { ctrl.abort(); }, 15000);
    var acctRes = await fetch(HORIZON + "/accounts/" + CONTRACT_ID, { signal: ctrl.signal });
    if (!acctRes.ok) throw new Error("Horizon account HTTP " + acctRes.status);
    var acct = await acctRes.json();
    var native = (acct.balances || []).find(function (b) { return b.asset_type === "native"; });
    $("contractBalance").textContent = native
      ? Number(native.balance).toFixed(7) + " XLM (sequence " + acct.sequence + ")"
      : "—";

    var txRes = await fetch(
      HORIZON + "/accounts/" + CONTRACT_ID + "/transactions?order=desc&limit=20",
      { signal: ctrl.signal });
    if (!txRes.ok) throw new Error("Horizon txs HTTP " + txRes.status);
    var txs = await txRes.json();
    clearTimeout(timer);

    var rows = (txs._embedded && txs._embedded.records) || [];
    $("liveTxNote").textContent = rows.length + " most recent on-chain transactions " +
      "involving this contract (Horizon testnet, live).";
    $("liveTxTable").hidden = rows.length === 0;
    $("liveTxRows").innerHTML = rows.map(function (r) {
      var label = DEMO.knownCalls[r.hash] || "contract call";
      return "<tr><td>" + r.ledger + "</td><td>" + r.created_at.replace("T", " ").replace("Z", "") +
        "</td><td>" + txLink(r.hash) + "</td><td>" + label + "</td></tr>";
    }).join("");

    setSource(true, "Live from Horizon testnet — fetched just now. " +
      "Policy and payment tables below are still the verified demo run.");
    $("liveMeta").textContent = "Horizon OK · " + rows.length + " txs · " +
      new Date().toISOString().replace("T", " ").slice(0, 19) + " UTC";
  } catch (e) {
    setSource(false, "Live Horizon feed unreachable (" + e.message + ") — showing the " +
      "verified 14 Dec 2026 demo run. Press Refresh when online.");
    $("liveMeta").textContent = "";
  }
  btn.disabled = false;
  btn.textContent = "Refresh live data";
}

renderDemo();
$("refreshBtn").addEventListener("click", fetchLive);
fetchLive();

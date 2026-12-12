# SpendGuard — kerangka (persiapan, BUKAN build)

Status: perencanaan 12 Des 2026. Rules Stellar Hacks: Full Orbit: hanya kerja
selama periode submission yang dinilai (buka 14 Des 23:00 WIB, deadline
30 Des 03:00 WIB). Implementasi contract dimulai 14 Des 23:00 WIB; file ini
hanya desain + test plan supaya hari-1 langsung eksekusi.

## Diferensiasi (penting)
OpenZeppelin Stellar library sudah punya contoh "Agent Wallet" (context rule
satu token + expiry + spending-limit policy). SpendGuard TIDAK boleh jadi
klon itu. Pembeda yang dinilai (Innovation 25 + Market fit 25):
1. **Merchant allowlist per kategori** (api/data/compute) dengan cap per
   merchant, bukan satu spending limit global.
2. **Budget harian bergulir + cap per transaksi** ditegakkan kontrak,
   reset berbasis ledger timestamp.
3. **Audit trail**: setiap pembayaran/reject tercatat event on-chain;
   dashboard membaca event jadi laporan pengeluaran agen yang bisa diaudit
   owner (siapa dibayar, kategori, sisa budget).
4. **Kill switch + rotasi kunci agen** oleh owner tanpa memindah dana.

## Arsitektur contract (Soroban, Rust)
- `__constructor(owner, token)` — token = SAC XLM testnet (atau token test).
- Storage: Owner, Agent, Token, DailyBudget, PerTxCap, DayStart,
  SpentToday, Merchant(Address)->MerchantPolicy{category, cap_per_day,
  spent_today}, Paused.
- Fungsi owner (require_auth owner): `set_agent`, `set_policy(daily, per_tx)`,
  `add_merchant(addr, category, cap)`, `remove_merchant`, `pause/unpause`,
  `withdraw(amount)` (owner tarik dana), `rotate_agent(new)`.
- Fungsi agen (require_auth agent): `pay(merchant, amount, memo_hash)` —
  cek berurutan: tidak paused → merchant terdaftar → amount <= per_tx_cap →
  spent_today+amount <= daily_budget → merchant spent+amount <= merchant cap
  → transfer token kontrak→merchant → update spent → event `pay`.
  Reject = error typed per alasan (MerchantNotAllowed, PerTxCapExceeded,
  DailyBudgetExceeded, MerchantCapExceeded, Paused) supaya demo/dashboard
  bisa menampilkan alasan persis.
- View: `policy()`, `spent_today()`, `merchant(addr)`, `remaining()`.
- Reset harian: bila ledger timestamp >= DayStart+86400, SpentToday=0,
  merchant spent reset lazily (simpan day epoch per merchant).

## Dashboard (ringan)
Satu halaman statis: baca policy + event `pay` via Soroban RPC testnet,
tampilkan sisa budget, tabel pembayaran, dan log reject dari hasil invoke
demo. Live link via GitHub Pages.

## Toolchain (cek 12 Des)
- Belum ada Stellar CLI di VM; cargo ada di ~/workspace/tools/cargo tapi
  rustup belum ada default toolchain.
- Hari-1: `rustup default stable` (hindari 1.81-1.83, 1.91.0),
  `rustup target add wasm32v1-none`, install Stellar CLI >=25.2
  (`cargo install --locked stellar-cli` atau install script resmi),
  pin soroban-sdk versi yang scaffold hasilkan (jangan campur versi).
- `[profile.release] overflow-checks = true` wajib untuk `stellar contract build`.
- Akun testnet: `stellar keys generate owner/agent --network testnet --fund`
  (friendbot). Kunci testnet saja, tidak ada dana asli.

## Jadwal
- 14 Des 23:00 WIB: scaffold + contract + unit test.
- 15-16 Des: deploy testnet, script demo 4 langkah (set policy → bayar lolos
  → bayar ditolak 2 alasan → cabut/ubah policy), catat contract ID + tx hash.
- 17-20 Des: dashboard + live link.
- 21-27 Des: polish, README run instructions, video demo opsional.
- Target submit BUIDL internal 28 Des (deadline 30 Des 03:00 WIB).

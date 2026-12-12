# SpendGuard — test plan

Unit test Soroban (`soroban-sdk` testutils, mock auth) ditulis bersamaan
contract mulai 14 Des 23:00 WIB. Semua harus hijau sebelum deploy testnet.

## Happy path
1. Constructor: owner/token tersimpan, policy default 0, paused=false.
2. Owner set agent + policy + add merchant → view mengembalikan nilai persis.
3. Agent pay merchant terdaftar di dalam semua cap → saldo merchant naik,
   SpentToday naik, event `pay` terbit dengan amount+merchant benar.
4. Reset harian: majukan ledger timestamp >24 jam → SpentToday kembali 0,
   pembayaran yang tadinya mentok budget kini lolos.

## Reject path (error typed, dana tidak bergerak)
5. Pay merchant tidak terdaftar → MerchantNotAllowed.
6. Amount > per_tx_cap → PerTxCapExceeded.
7. Kumulatif > daily_budget → DailyBudgetExceeded (termasuk tepat di batas:
   == budget lolos, budget+1 ditolak).
8. Kumulatif merchant > cap merchant → MerchantCapExceeded, walau budget
   global masih cukup.
9. Paused → pay ditolak Paused; unpause → lolos lagi.
10. Amount 0 / negatif → ditolak.

## Auth
11. Non-owner set_policy/add_merchant/pause/withdraw → gagal auth.
12. Non-agent pay → gagal auth.
13. Owner rotate_agent: agen lama tidak bisa pay, agen baru bisa.
14. Owner withdraw: dana kembali ke owner; agen tidak bisa withdraw.

## Invariant / fuzz ringan
15. Urutan pay acak (proptest/manual loop): SpentToday tidak pernah >
    daily_budget; total keluar kontrak == total event pay; saldo kontrak
    tidak pernah negatif.

## Demo testnet (bukti BUIDL)
Script satu perintah menghasilkan: contract ID, tx set policy, tx pay lolos,
2 tx pay ditolak (merchant tak terdaftar + lewat budget) dengan alasan,
tx ubah policy. Semua hash dicatat di README repo.
